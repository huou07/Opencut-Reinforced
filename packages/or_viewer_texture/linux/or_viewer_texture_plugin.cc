#include <flutter_linux/flutter_linux.h>

#include <dlfcn.h>
#include <link.h>

#include <algorithm>
#include <cstdint>
#include <cstring>
#include <mutex>
#include <string>
#include <utility>
#include <vector>

#include "../native/viewer_texture_ffi.h"

namespace {
// Bound the shared pixel leases held for Flutter's raster thread. Flutter
// promises to copy the buffer before its next render tick; keeping two covers
// that tick and the one in flight, without copying or swapping a full 1080p
// frame on the Linux render thread.
constexpr size_t kMaxRetainedFrames = 2;
constexpr size_t kMaxFrameBytes = 256 * 1024 * 1024;

typedef struct _OrViewerTexture OrViewerTexture;
typedef struct _OrViewerTextureClass OrViewerTextureClass;

struct _OrViewerTexture {
  FlPixelBufferTexture parent_instance;
  std::mutex* mutex;
  std::vector<OrViewerPixelBuffer>* retained;
  OrViewerFfiApi api{};
  bool api_loaded = false;
};

struct _OrViewerTextureClass {
  FlPixelBufferTextureClass parent_class;
};

G_DEFINE_TYPE(OrViewerTexture, or_viewer_texture, fl_pixel_buffer_texture_get_type())

struct LibrarySearch {
  void* handle = nullptr;
};

int find_bridge(struct dl_phdr_info* info, size_t, void* data) {
  if (info->dlpi_name == nullptr || std::string(info->dlpi_name).find("or_app_bridge") == std::string::npos) {
    return 0;
  }
  auto* search = static_cast<LibrarySearch*>(data);
  search->handle = dlopen(info->dlpi_name, RTLD_NOW | RTLD_NOLOAD);
  return search->handle == nullptr ? 0 : 1;
}

bool load_ffi(OrViewerFfiApi* api) {
  LibrarySearch search;
  dl_iterate_phdr(find_bridge, &search);
  if (search.handle == nullptr) return false;
  api->acquire_latest = reinterpret_cast<OrViewerAcquireLatest>(dlsym(search.handle, "or_viewer_acquire_latest"));
  api->release_frame = reinterpret_cast<OrViewerReleaseFrame>(dlsym(search.handle, "or_viewer_release_frame"));
  const bool found = api->acquire_latest != nullptr && api->release_frame != nullptr;
  dlclose(search.handle);
  return found;
}

void set_copy_error(GError** error, const char* message) {
  if (error != nullptr && *error == nullptr) {
    *error = g_error_new_literal(
        g_quark_from_static_string("or-viewer-texture"), 1, message);
  }
}

void release_retained(OrViewerFfiApi* api, OrViewerPixelBuffer* frame) {
  if (frame->release_context != nullptr) {
    api->release_frame(frame->release_context);
    frame->release_context = nullptr;
  }
}

gboolean copy_pixels(FlPixelBufferTexture* texture,
                     const uint8_t** pixels,
                     uint32_t* width,
                     uint32_t* height,
                     GError** error) {
  auto* self = reinterpret_cast<_OrViewerTexture*>(texture);
  std::lock_guard<std::mutex> guard(*self->mutex);
  if (!self->api_loaded) {
    if (!load_ffi(&self->api)) {
      set_copy_error(error, "the OR viewer texture bridge is unavailable");
      return FALSE;
    }
    self->api_loaded = true;
  }
  while (self->retained->size() >= kMaxRetainedFrames) {
    release_retained(&self->api, &self->retained->front());
    self->retained->erase(self->retained->begin());
  }
  OrViewerPixelBuffer lease{};
  if (self->api.acquire_latest(&lease)) {
    if (lease.pixels == nullptr || lease.width == 0 || lease.height == 0 ||
        lease.width > UINT32_MAX || lease.height > UINT32_MAX ||
        lease.width > SIZE_MAX / lease.height / 4 ||
        lease.width * lease.height * 4 > kMaxFrameBytes) {
      self->api.release_frame(lease.release_context);
      set_copy_error(error, "the preview frame has invalid dimensions");
      return FALSE;
    }
    *pixels = lease.pixels;
    *width = static_cast<uint32_t>(lease.width);
    *height = static_cast<uint32_t>(lease.height);
    self->retained->push_back(lease);
    return TRUE;
  }
  if (!self->retained->empty()) {
    // A preview update can be marked before the host publishes the frame.
    // Re-serving the last retained lease avoids a warning on every raster tick;
    // only a request before any frame has ever been drawn fails.
    const OrViewerPixelBuffer& last = self->retained->back();
    *pixels = last.pixels;
    *width = static_cast<uint32_t>(last.width);
    *height = static_cast<uint32_t>(last.height);
    return TRUE;
  }
  set_copy_error(error, "no preview frame is ready yet");
  return FALSE;
}

void finalize(GObject* object) {
  auto* self = reinterpret_cast<_OrViewerTexture*>(object);
  if (self->api_loaded && self->retained != nullptr) {
    for (OrViewerPixelBuffer& frame : *self->retained) {
      release_retained(&self->api, &frame);
    }
  }
  delete self->retained;
  delete self->mutex;
  G_OBJECT_CLASS(or_viewer_texture_parent_class)->finalize(object);
}

void or_viewer_texture_class_init(_OrViewerTextureClass* klass) {
  FL_PIXEL_BUFFER_TEXTURE_CLASS(klass)->copy_pixels = copy_pixels;
  G_OBJECT_CLASS(klass)->finalize = finalize;
}

void or_viewer_texture_init(_OrViewerTexture* self) {
  self->mutex = new std::mutex();
  self->retained = new std::vector<OrViewerPixelBuffer>();
}

struct PluginState {
  FlTextureRegistrar* registrar;
  _OrViewerTexture* texture;
  FlMethodChannel* channel;
};

void method_call(FlMethodChannel*, FlMethodCall* call, gpointer data) {
  auto* state = static_cast<PluginState*>(data);
  g_autoptr(FlValue) value = nullptr;
  const char* name = fl_method_call_get_name(call);
  if (std::strcmp(name, "textureId") == 0) {
    value = fl_value_new_int(fl_texture_get_id(FL_TEXTURE(state->texture)));
  } else if (std::strcmp(name, "frameAvailable") == 0) {
    const gboolean marked = fl_texture_registrar_mark_texture_frame_available(
        state->registrar, FL_TEXTURE(state->texture));
    value = fl_value_new_bool(marked);
  } else {
    g_autoptr(GError) error = nullptr;
    if (!fl_method_call_respond_not_implemented(call, &error) && error != nullptr) {
      g_warning("Failed to reply to viewer texture call: %s", error->message);
    }
    return;
  }
  g_autoptr(FlMethodResponse) response =
      FL_METHOD_RESPONSE(fl_method_success_response_new(value));
  g_autoptr(GError) error = nullptr;
  if (!fl_method_call_respond(call, response, &error) && error != nullptr) {
    g_warning("Failed to reply to viewer texture call: %s", error->message);
  }
}

void destroy_plugin(gpointer data) {
  auto* state = static_cast<PluginState*>(data);
  fl_method_channel_set_method_call_handler(state->channel, nullptr, nullptr,
                                            nullptr);
  fl_texture_registrar_unregister_texture(state->registrar, FL_TEXTURE(state->texture));
  g_object_unref(state->channel);
  g_object_unref(state->texture);
  g_object_unref(state->registrar);
  delete state;
}
}  // namespace

extern "C" G_MODULE_EXPORT void or_viewer_texture_plugin_register_with_registrar(
    FlPluginRegistrar* registrar) {
  // The registrar itself must not anchor this plugin's state: the generated
  // registrant holds it in a g_autoptr and drops it as soon as
  // fl_register_plugins returns, which would tear the texture down before the
  // first frame is ever asked for. The messenger is owned by the engine and
  // lives as long as any Dart code can call this channel.
  auto* messenger = fl_plugin_registrar_get_messenger(registrar);
  auto* texture_registrar = fl_plugin_registrar_get_texture_registrar(registrar);
  auto* texture = reinterpret_cast<_OrViewerTexture*>(
      g_object_new(or_viewer_texture_get_type(), nullptr));
  if (!fl_texture_registrar_register_texture(texture_registrar, FL_TEXTURE(texture))) {
    g_object_unref(texture);
    return;
  }
  g_autoptr(FlStandardMethodCodec) codec = fl_standard_method_codec_new();
  auto* channel =
      fl_method_channel_new(messenger, "or_viewer_texture", FL_METHOD_CODEC(codec));
  auto* state = new PluginState{
      FL_TEXTURE_REGISTRAR(g_object_ref(texture_registrar)), texture, channel};
  fl_method_channel_set_method_call_handler(channel, method_call, state, nullptr);
  g_object_set_data_full(G_OBJECT(messenger), "or-viewer-texture-state", state,
                         destroy_plugin);
}
