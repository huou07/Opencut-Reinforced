// Which surface this platform offers.
//
// One line of policy, deliberately isolated: Apple takes Metal (its GL is 4.1 and Rive
// needs 4.2), everywhere else takes OpenGL. Writing the choice here rather than in the
// helper keeps `main.cpp` free of platform branches and makes the fallback — a Metal
// surface that cannot open on a machine without a GPU — a named message instead of a
// crash.
#include "surface.hpp"

namespace orrive
{
#if defined(__APPLE__)
bool try_open_metal_surface(std::string& why, std::unique_ptr<Surface>& out);
#else
bool try_open_gl_surface(std::string& why, std::unique_ptr<Surface>& out);
#endif

std::unique_ptr<Surface> Surface::make(std::string& why)
{
    std::unique_ptr<Surface> surface;
#if defined(__APPLE__)
    if (!try_open_metal_surface(why, surface))
        return nullptr;
#else
    if (!try_open_gl_surface(why, surface))
        return nullptr;
#endif
    if (!surface || !surface->ready())
    {
        why = "the surface did not come up";
        return nullptr;
    }
    return surface;
}
} // namespace orrive
