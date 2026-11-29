// The OpenGL surface: Linux through EGL's surfaceless platform, Windows through WGL.
//
// Both draw into a texture Rive's GL backend owns and read it back with
// `glReadPixels`, which is the one readback every GL 4.2+ implementation provides
// without an extension.
#include "surface.hpp"

#include "egl_context.hpp"

#include "rive/renderer/rive_renderer.hpp"
#include "rive/renderer/render_context.hpp"
#include "rive/renderer/gl/render_context_gl_impl.hpp"
#include "rive/renderer/gl/render_target_gl.hpp"

#include <cstring>
#include <memory>

namespace orrive
{
namespace
{
class GlSurface final : public Surface
{
public:
    ~GlSurface() override
    {
        if (m_read_buffer != 0)
            glDeleteFramebuffers(1, &m_read_buffer);
        if (m_texture != 0)
            glDeleteTextures(1, &m_texture);
    }

    bool open(std::string& why)
    {
        if (!m_gl.open())
        {
            why = "no headless GL context";
            return false;
        }
        if (!gladLoadCustomLoader(
                reinterpret_cast<GLADloadfunc>(HeadlessGL::loader())))
        {
            why = "the GL context exposes no entry points";
            return false;
        }
        const auto* version = reinterpret_cast<const char*>(glGetString(GL_VERSION));
        m_context = rive::gpu::RenderContextGLImpl::MakeContext();
        if (!m_context)
        {
            // This is the failure macOS produces, and it is named by its cause rather
            // than by the API that reported it: Core OpenGL stops at 4.1, the backend
            // needs 4.2, so "no render context" would send a reader to the wrong
            // place. `make()` therefore tries Metal first on Apple.
            why = std::string("the GL context cannot run this renderer") +
                  (version ? std::string(" (") + version + ")" : std::string()) +
                  "; Rive needs OpenGL 4.2";
            return false;
        }
        return true;
    }

    bool ready() const override { return m_context != nullptr; }
    const char* backend() const override { return "opengl"; }
    rive::gpu::RenderContext* context() override { return m_context.get(); }
    rive::gpu::RenderTarget* target() override { return m_target.get(); }

    bool beginFrame(uint32_t width, uint32_t height) override
    {
        if (m_texture == 0)
        {
            glGenTextures(1, &m_texture);
            glBindTexture(GL_TEXTURE_2D, m_texture);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
            glGenFramebuffers(1, &m_read_buffer);
        }
        // Allocate ONCE per size. Reallocating every frame destroys the storage the
        // runtime's target is attached to, and the frames alternate between drawn and
        // empty — which a lane that only checked the LAST frame would not notice.
        if (!m_target || m_width != width || m_height != height)
        {
            glBindTexture(GL_TEXTURE_2D, m_texture);
            glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8, static_cast<GLsizei>(width),
                         static_cast<GLsizei>(height), 0, GL_RGBA, GL_UNSIGNED_BYTE,
                         nullptr);
            m_target =
                std::make_unique<rive::gpu::TextureRenderTargetGL>(width, height);
            m_width = width;
            m_height = height;
            m_attached = false;
        }
        // Bound ONCE per size, exactly as the pre-surface helper did. Touching the
        // framebuffer binding every frame desynchronises whatever the runtime cached
        // about the frame it is about to draw: frames 2 onward came out empty, and a
        // lane that checked only the last frame would have called that a pass.
        if (!m_attached)
        {
            glBindTexture(GL_TEXTURE_2D, m_texture);
            glBindFramebuffer(GL_READ_FRAMEBUFFER, m_read_buffer);
            glFramebufferTexture2D(GL_READ_FRAMEBUFFER, GL_COLOR_ATTACHMENT0,
                                   GL_TEXTURE_2D, m_texture, 0);
        }
        if (!m_attached)
        {
            m_target->setTargetTexture(m_texture);
            m_attached = true;
        }
        return true;
    }

    bool endFrame(std::vector<uint8_t>& pixels) override
    {
        pixels.assign(static_cast<size_t>(m_width) * m_height * 4u, 0);
        glBindFramebuffer(GL_READ_FRAMEBUFFER, m_read_buffer);
        glReadPixels(0, 0, static_cast<GLsizei>(m_width), static_cast<GLsizei>(m_height),
                     GL_RGBA, GL_UNSIGNED_BYTE, pixels.data());
        // GL's rows arrive bottom up; every other companion writes top down, and the
        // stitch inherits the PNG's order rather than ffmpeg's.
        std::vector<uint8_t> flipped(pixels.size());
        for (uint32_t row = 0; row < m_height; ++row)
            std::memcpy(flipped.data() + static_cast<size_t>(row) * m_width * 4u,
                        pixels.data() +
                            static_cast<size_t>(m_height - 1 - row) * m_width * 4u,
                        static_cast<size_t>(m_width) * 4u);
        pixels.swap(flipped);
        return true;
    }

private:
    HeadlessGL m_gl;
    std::unique_ptr<rive::gpu::RenderContext> m_context;
    std::unique_ptr<rive::gpu::TextureRenderTargetGL> m_target;
    GLuint m_texture = 0;
    GLuint m_read_buffer = 0;
    uint32_t m_width = 0;
    uint32_t m_height = 0;
    bool m_attached = false;
};

bool open_gl(std::string& why, std::unique_ptr<Surface>& out)
{
    auto surface = std::make_unique<GlSurface>();
    if (!surface->open(why))
        return false;
    out = std::move(surface);
    return true;
}
} // namespace

/// Defined here so `make` on a platform without Metal can call it directly.
bool try_open_gl_surface(std::string& why, std::unique_ptr<Surface>& out)
{
    return open_gl(why, out);
}
} // namespace orrive
