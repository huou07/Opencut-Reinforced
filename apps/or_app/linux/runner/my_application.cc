#include "my_application.h"

#include <flutter_linux/flutter_linux.h>
#ifdef GDK_WINDOWING_X11
#include <gdk/gdkx.h>
#endif

#include "flutter/generated_plugin_registrant.h"

struct _MyApplication {
  GtkApplication parent_instance;
  char** dart_entrypoint_arguments;
  gboolean headless;
  // TRUE when the GApplication could not be registered (no session bus, or the
  // address cannot connect): a plain GtkWindow is used instead of a
  // GtkApplicationWindow, the same shape `--headless-web` uses.
  gboolean bypass_registration;
};

G_DEFINE_TYPE(MyApplication, my_application, GTK_TYPE_APPLICATION)

// Called when first Flutter frame received.
static void first_frame_cb(MyApplication* self, FlView* view) {
  // `--headless-web` never presents a window: the view still realizes (Flutter
  // needs an X drawable) but is left unmapped.
  if (self->headless) {
    return;
  }
  gtk_widget_show(gtk_widget_get_toplevel(GTK_WIDGET(view)));
}

// Implements GApplication::activate.
static void my_application_activate(GApplication* application) {
  MyApplication* self = MY_APPLICATION(application);
  // `--headless-web` runs the Dart entrypoint only to start the Web Remote
  // surface and never shows a window. A plain GtkWindow avoids the
  // GtkApplication startup signal, whose GTK settings handler opens a
  // synchronous org.freedesktop.portal proxy (25 s stall on a host with no
  // session bus, plus 10 s when a portal then tries to start — measured
  // 2026-12-28: 42–50 s before /api/health answered). The desktop window
  // keeps the normal GtkApplicationWindow.
  GtkWindow* window =
      self->headless || self->bypass_registration
          ? GTK_WINDOW(gtk_window_new(GTK_WINDOW_TOPLEVEL))
          : GTK_WINDOW(gtk_application_window_new(GTK_APPLICATION(application)));

  // Use a header bar when running in GNOME as this is the common style used
  // by applications and is the setup most users will be using (e.g. Ubuntu
  // desktop).
  // If running on X and not using GNOME then just use a traditional title bar
  // in case the window manager does more exotic layout, e.g. tiling.
  // If running on Wayland assume the header bar will work (may need changing
  // if future cases occur).
  gboolean use_header_bar = TRUE;
#ifdef GDK_WINDOWING_X11
  GdkScreen* screen = gtk_window_get_screen(window);
  if (GDK_IS_X11_SCREEN(screen)) {
    const gchar* wm_name = gdk_x11_screen_get_window_manager_name(screen);
    if (g_strcmp0(wm_name, "GNOME Shell") != 0) {
      use_header_bar = FALSE;
    }
  }
#endif
  if (use_header_bar) {
    GtkHeaderBar* header_bar = GTK_HEADER_BAR(gtk_header_bar_new());
    gtk_widget_show(GTK_WIDGET(header_bar));
    gtk_header_bar_set_title(header_bar, "Opencut Reinforced");
    gtk_header_bar_set_show_close_button(header_bar, TRUE);
    gtk_window_set_titlebar(window, GTK_WIDGET(header_bar));
  } else {
    gtk_window_set_title(window, "Opencut Reinforced");
  }

  gtk_window_set_default_size(window, 1280, 720);

  g_autoptr(FlDartProject) project = fl_dart_project_new();
  fl_dart_project_set_dart_entrypoint_arguments(
      project, self->dart_entrypoint_arguments);

  FlView* view = fl_view_new(project);
  GdkRGBA background_color;
  // Background defaults to black, override it here if necessary, e.g. #00000000
  // for transparent.
  gdk_rgba_parse(&background_color, "#000000");
  fl_view_set_background_color(view, &background_color);
  gtk_widget_show(GTK_WIDGET(view));
  gtk_container_add(GTK_CONTAINER(window), GTK_WIDGET(view));

  // Show the window when Flutter renders.
  // Requires the view to be realized so we can start rendering.
  g_signal_connect_swapped(view, "first-frame", G_CALLBACK(first_frame_cb),
                           self);
  gtk_widget_realize(GTK_WIDGET(view));

  fl_register_plugins(FL_PLUGIN_REGISTRY(view));

  gtk_widget_grab_focus(GTK_WIDGET(view));
}

// Whether the session D-Bus named by DBUS_SESSION_BUS_ADDRESS is usable.
//
// Two facts only: the variable is set, and connecting to the bus it names
// succeeds (`g_bus_get_sync` fails at once for a missing socket, a non-socket
// path such as `/dev/null`, or a refused/stale socket). A reachable bus always
// answers TRUE, however late its portal services may start — the long stall on
// a real desktop with a slow portal must not silently drop GtkApplication.
static gboolean session_bus_usable(void) {
  const gchar* address = g_getenv("DBUS_SESSION_BUS_ADDRESS");
  if (address == nullptr || *address == '\0') {
    return FALSE;
  }
  g_autoptr(GError) error = nullptr;
  g_autoptr(GDBusConnection) connection =
      g_bus_get_sync(G_BUS_TYPE_SESSION, nullptr, &error);
  if (connection == nullptr) {
    g_message("could not connect to the session D-Bus: %s",
              error != nullptr ? error->message : "unknown error");
    return FALSE;
  }
  return TRUE;
}

// Implements GApplication::local_command_line.
static gboolean my_application_local_command_line(GApplication* application,
                                                  gchar*** arguments,
                                                  int* exit_status) {
  MyApplication* self = MY_APPLICATION(application);
  // Strip out the first argument as it is the binary name.
  self->dart_entrypoint_arguments = g_strdupv(*arguments + 1);
  self->headless = FALSE;
  self->bypass_registration = FALSE;
  for (int i = 1; (*arguments)[i] != nullptr; i++) {
    if (g_strcmp0((*arguments)[i], "--headless-web") == 0) {
      self->headless = TRUE;
    }
  }

  // A desktop GUI normally keeps using GtkApplication (GTK's startup opens the
  // org.freedesktop.portal.Settings proxy synchronously; a GNOME/KDE/Wayland
  // session has the portal and the process stays a registered GApplication).
  // Only when the session bus cannot be used at all — DBUS_SESSION_BUS_ADDRESS
  // is empty, or the address it names cannot connect (a bare Xvfb, a container,
  // a stale socket) — does the window take the same no-D-Bus path the headless
  // host uses: NO_AT_BRIDGE, an unreachable bus so the portal/a11y lookups fail
  // at once instead of waiting on a D-Bus activation that will never finish,
  // gtk_init and a plain GtkWindow. This is a connection check, not a short
  // timeout probe: a real desktop whose portal activates late stays on
  // GtkApplication.
  if (!self->headless && !session_bus_usable()) {
    g_message(
        "session D-Bus is not usable; starting the window without "
        "GApplication registration");
    self->bypass_registration = TRUE;
    g_setenv("NO_AT_BRIDGE", "1", TRUE);
    g_setenv("DBUS_SESSION_BUS_ADDRESS", "unix:path=/dev/null", TRUE);
    gtk_init(nullptr, nullptr);
    my_application_activate(application);
    GMainLoop* loop = g_main_loop_new(nullptr, FALSE);
    g_main_loop_run(loop);
    *exit_status = 0;
    return TRUE;
  }

  // `--headless-web` never shows a window: the Dart entrypoint only starts the
  // Web Remote surface and stays alive. Registering the GApplication with
  // GApplication::startup (g_application_register) emits `startup`, and the
  // default GTK handler opens the org.freedesktop.portal.Desktop proxy with a
  // synchronous D-Bus call; on a host without a session bus or portal that
  // blocked the process for 25 s (plus another 10 s when a portal attempted to
  // start). Skip registration and call the activate handler directly so the
  // headless path only needs an X display for Flutter's hidden window.
  if (self->headless) {
    // `gtk_init` is the display/theme setup GtkApplication's default `startup`
    // does when registering; without it the first widget created has no
    // display connection ("Can't create a GtkStyleContext without a display
    // connection"). It opens no D-Bus proxy and makes no portal call.
    // Flutter's GTK embedder starts an FlSettingsPortal proxy on realize
    // (`org.freedesktop.portal.Settings`), and the ATK bridge looks up
    // `org.a11y.Bus`. On a host whose session bus exists but whose portal/
    // a11y service is not running, D-Bus activation waits 25 s for each
    // (measured 2026-12-28: 25 s after the GtkApplication portal stall was
    // removed; 42–50 s before). Headless needs no D-Bus: pointing the session
    // bus at an unreachable socket makes those optional lookups fail at once,
    // instead of waiting on a service activation that will never finish.
    g_setenv("NO_AT_BRIDGE", "1", TRUE);
    g_setenv("DBUS_SESSION_BUS_ADDRESS", "unix:path=/dev/null", TRUE);
    gtk_init(nullptr, nullptr);
    my_application_activate(application);
    // `g_application_run` only iterates the GLib main loop after
    // `local_command_line` when the application is registered; the headless
    // path skipped registration on purpose (its startup handler opens the
    // portal proxy), so it runs the loop itself. The Flutter engine and the
    // embedded Web server live on this loop/its worker threads.
    GMainLoop* loop = g_main_loop_new(nullptr, FALSE);
    g_main_loop_run(loop);
    *exit_status = 0;
    return TRUE;
  }

  g_autoptr(GError) error = nullptr;
  if (!g_application_register(application, nullptr, &error)) {
    g_warning("Failed to register: %s", error->message);
    *exit_status = 1;
    return TRUE;
  }

  g_application_activate(application);
  *exit_status = 0;

  return TRUE;
}

// Implements GApplication::startup.
static void my_application_startup(GApplication* application) {
  // MyApplication* self = MY_APPLICATION(object);

  // Perform any actions required at application startup.

  G_APPLICATION_CLASS(my_application_parent_class)->startup(application);
}

// Implements GApplication::shutdown.
static void my_application_shutdown(GApplication* application) {
  // MyApplication* self = MY_APPLICATION(object);

  // Perform any actions required at application shutdown.

  G_APPLICATION_CLASS(my_application_parent_class)->shutdown(application);
}

// Implements GObject::dispose.
static void my_application_dispose(GObject* object) {
  MyApplication* self = MY_APPLICATION(object);
  g_clear_pointer(&self->dart_entrypoint_arguments, g_strfreev);
  G_OBJECT_CLASS(my_application_parent_class)->dispose(object);
}

static void my_application_class_init(MyApplicationClass* klass) {
  G_APPLICATION_CLASS(klass)->activate = my_application_activate;
  G_APPLICATION_CLASS(klass)->local_command_line =
      my_application_local_command_line;
  G_APPLICATION_CLASS(klass)->startup = my_application_startup;
  G_APPLICATION_CLASS(klass)->shutdown = my_application_shutdown;
  G_OBJECT_CLASS(klass)->dispose = my_application_dispose;
}

static void my_application_init(MyApplication* self) {
  self->headless = FALSE;
  self->bypass_registration = FALSE;
}

MyApplication* my_application_new() {
  // Set the program name to the application ID, which helps various systems
  // like GTK and desktop environments map this running application to its
  // corresponding .desktop file. This ensures better integration by allowing
  // the application to be recognized beyond its binary name.
  g_set_prgname(APPLICATION_ID);

  return MY_APPLICATION(g_object_new(my_application_get_type(),
                                     "application-id", APPLICATION_ID, "flags",
                                     G_APPLICATION_NON_UNIQUE, nullptr));
}
