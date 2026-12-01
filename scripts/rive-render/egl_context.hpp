// The smallest headless GL context that Rive's renderer accepts.
//
// Two platforms behave differently and both have to be right:
//
//   - Linux has no display in the environment OR runs in, so the context comes from
//     EGL's surfaceless platform. That is what makes `or tools start rive` work over
//     ssh and in CI.
//   - macOS has no EGL at all. GL 4.3 there comes from a CGL pixel format with the
//     kCGLPFAAccelerated attribute dropped, which is the only documented way to get a
//     context without a window server connection.
//   - Windows uses WGL with a pbuffer, which needs no window because the pixel format
//     is set on a device context the caller owns.
//
// The runtime loads no GL entry points itself: `RIVE_DESKTOP_GL` makes that the
// caller's job, which is why `load()` runs glad against the platform's own proc.
#pragma once

#include <cstdio>
#include <cstring>

#if defined(__APPLE__)
#include <dlfcn.h>
#include <OpenGL/OpenGL.h>
#include <OpenGL/gl3.h>
#elif defined(_WIN32)
#include <windows.h>
#include <GL/gl.h>
#else
#define EGL_PLATFORM_SURFACELESS_MESA 0x31DD
#include <EGL/egl.h>
#include <EGL/eglext.h>
#endif

namespace orrive
{
class HeadlessGL
{
public:
    ~HeadlessGL() { shutdown(); }

    /// Opens the context and loads every entry point the renderer calls.
    bool open()
    {
#if defined(__APPLE__)
        CGLPixelFormatAttribute attributes[] = {
            kCGLPFAOpenGLProfile,
            (CGLPixelFormatAttribute)kCGLOGLPVersion_GL4_Core,
            kCGLPFAColorSize,
            (CGLPixelFormatAttribute)24,
            kCGLPFAAlphaSize,
            (CGLPixelFormatAttribute)8,
            (CGLPixelFormatAttribute)0,
        };
        CGLPixelFormatObj format = nullptr;
        GLint count = 0;
        if (CGLChoosePixelFormat(attributes, &format, &count) != kCGLNoError || !format)
        {
            std::fprintf(stderr, "no accelerated-free CGL pixel format\n");
            return false;
        }
        CGLError error = CGLCreateContext(format, nullptr, &m_cgl);
        CGLDestroyPixelFormat(format);
        if (error != kCGLNoError || !m_cgl)
        {
            std::fprintf(stderr, "no CGL context (%d)\n", (int)error);
            return false;
        }
        if (CGLSetCurrentContext(m_cgl) != kCGLNoError)
        {
            std::fprintf(stderr, "no CGL current context\n");
            return false;
        }
        return true;
#elif defined(_WIN32)
        m_window = CreateWindowExA(0, "STATIC", "rive", WS_POPUP, 0, 0, 8, 8, nullptr,
                                   nullptr, GetModuleHandle(nullptr), nullptr);
        if (!m_window)
        {
            std::fprintf(stderr, "no hidden window\n");
            return false;
        }
        m_dc = GetDC(m_window);
        PIXELFORMATDESCRIPTOR descriptor{};
        descriptor.nSize = sizeof(descriptor);
        descriptor.nVersion = 1;
        descriptor.dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER;
        descriptor.iPixelType = PFD_TYPE_RGBA;
        descriptor.cColorBits = 32;
        descriptor.cAlphaBits = 8;
        descriptor.cDepthBits = 24;
        const int format = ChoosePixelFormat(m_dc, &descriptor);
        if (!format || !SetPixelFormat(m_dc, format, &descriptor))
        {
            std::fprintf(stderr, "no pixel format\n");
            return false;
        }
        m_gl = wglCreateContext(m_dc);
        if (!m_gl || !wglMakeCurrent(m_dc, m_gl))
        {
            std::fprintf(stderr, "no WGL context\n");
            return false;
        }
        return true;
#else
        m_display =
            eglGetPlatformDisplay(EGL_PLATFORM_SURFACELESS_MESA, EGL_DEFAULT_DISPLAY, nullptr);
        if (m_display == EGL_NO_DISPLAY)
        {
            std::fprintf(stderr, "no EGL display\n");
            return false;
        }
        EGLint major = 0, minor = 0;
        if (!eglInitialize(m_display, &major, &minor))
        {
            std::fprintf(stderr, "no EGL %d.%d\n", (int)major, (int)minor);
            return false;
        }
        const EGLint config_attributes[] = {EGL_SURFACE_TYPE, EGL_PBUFFER_BIT,
                                           EGL_RENDERABLE_TYPE, EGL_OPENGL_BIT,
                                           EGL_NONE};
        EGLint count = 0;
        if (!eglChooseConfig(m_display, config_attributes, &m_config, 1, &count) || count < 1)
        {
            std::fprintf(stderr, "no EGL config\n");
            return false;
        }
        if (!eglBindAPI(EGL_OPENGL_API))
        {
            std::fprintf(stderr, "no EGL OpenGL API\n");
            return false;
        }
        const EGLint context_attributes[] = {EGL_CONTEXT_MAJOR_VERSION, 4,
                                            EGL_CONTEXT_MINOR_VERSION, 3,
                                            EGL_NONE};
        m_context = eglCreateContext(m_display, m_config, EGL_NO_CONTEXT, context_attributes);
        if (m_context == EGL_NO_CONTEXT)
        {
            std::fprintf(stderr, "no EGL context (0x%x)\n", (int)eglGetError());
            return false;
        }
        if (!eglMakeCurrent(m_display, EGL_NO_SURFACE, EGL_NO_SURFACE, m_context))
        {
            std::fprintf(stderr, "no EGL current context (0x%x)\n", (int)eglGetError());
            return false;
        }
        return true;
#endif
    }

#if defined(__APPLE__)
    /// One GL entry point, looked up in the framework that exports it.
    static void* open_gl_symbol(const char* name)
    {
        static const void* handle = dlopen(
            "/System/Library/Frameworks/OpenGL.framework/OpenGL", RTLD_LAZY | RTLD_LOCAL);
        if (!handle)
            return nullptr;
        return dlsym(const_cast<void*>(handle), name);
    }
#endif

    void shutdown()
    {
#if defined(__APPLE__)
        if (m_cgl)
        {
            CGLSetCurrentContext(nullptr);
            CGLDestroyContext(m_cgl);
            m_cgl = nullptr;
        }
#elif defined(_WIN32)
        if (m_gl)
        {
            wglMakeCurrent(nullptr, nullptr);
            wglDeleteContext(m_gl);
            m_gl = nullptr;
        }
        if (m_dc)
        {
            ReleaseDC(m_window, m_dc);
            m_dc = nullptr;
        }
        if (m_window)
        {
            DestroyWindow(m_window);
            m_window = nullptr;
        }
#else
        if (m_display != EGL_NO_DISPLAY)
        {
            eglMakeCurrent(m_display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
            if (m_context != EGL_NO_CONTEXT)
                eglDestroyContext(m_display, m_context);
            eglTerminate(m_display);
            m_display = EGL_NO_DISPLAY;
            m_context = EGL_NO_CONTEXT;
        }
#endif
    }

#if defined(_WIN32)
    /// The two-step Windows lookup, in the order the platform documents: the driver
    /// first, and then the DLL that ships the 1.1 functions.
    static void* open_gl_symbol(const char* name)
    {
        void* symbol = reinterpret_cast<void*>(wglGetProcAddress(name));
        // The driver answers a small set of non-NULL sentinels (1, 2, 3, -1) for a name
        // it does not implement, so a plain non-NULL test would accept a bad pointer.
        const auto as_int = reinterpret_cast<intptr_t>(symbol);
        if (symbol != nullptr && as_int != 1 && as_int != 2 && as_int != 3 && as_int != -1)
            return symbol;
        static HMODULE opengl = LoadLibraryA("opengl32.dll");
        if (opengl == nullptr)
            return nullptr;
        return reinterpret_cast<void*>(GetProcAddress(opengl, name));
    }
#endif

    /// The platform's own entry-point lookup, for glad.
    static void* (*loader())(const char*)
    {
#if defined(__APPLE__)
        // A NULL loader is not "use the framework": glad dereferences it and the
        // process dies before a single frame. macOS exposes GL through the OpenGL
        // framework's own symbols, so the loader is `dlsym` against it — the same
        // lookup Core OpenGL is documented to support for every entry point it
        // exports, and the reason a CGL context alone is not enough.
        return &open_gl_symbol;
#elif defined(_WIN32)
        // `wglGetProcAddress` answers NULL for every function OpenGL 1.1 exports, because
        // those live in opengl32.dll rather than in the driver's extension mechanism.
        // glad does not test the pointer before calling it, so a NULL there is a crash
        // before the first frame — which is what this program did until the fallback
        // below was added. Windows' own `GetProcAddress` on the already-loaded module is
        // the documented second half of the lookup.
        return &open_gl_symbol;
#else
        return reinterpret_cast<void* (*)(const char*)>(eglGetProcAddress);
#endif
    }

private:
#if defined(__APPLE__)
    CGLContextObj m_cgl = nullptr;
#elif defined(_WIN32)
    HWND m_window = nullptr;
    HDC m_dc = nullptr;
    HGLRC m_gl = nullptr;
#else
    EGLDisplay m_display = EGL_NO_DISPLAY;
    EGLConfig m_config = nullptr;
    EGLContext m_context = EGL_NO_CONTEXT;
#endif
};
} // namespace orrive
