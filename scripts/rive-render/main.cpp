// Render a .riv into a numbered PNG sequence with the OFFICIAL Rive runtime.
//
// Usage: rive-render <file.riv> <frames-dir> <frame-count> <fps> <width> <height>
//                     [--artboard NAME] [--state-machine NAME] [--animation NAME]
//
// The output contract is the one every other companion already speaks, so the same
// ffmpeg stitch turns it into a clip: `<frames-dir>/frame-0000.png`, one file per
// frame, RGBA, top row first.
//
// Two decisions worth stating, because both are the difference between a clip that
// matches the editor and one that does not:
//
//   - A STATE MACHINE is advanced, at a FIXED timestep, rather than sampling an
//     animation timeline. State machines are documented as deterministic only at
//     fixed steps, so a variable step would make the same file render two different
//     clips on two machines. 1/120 s is the runtime's own recommendation.
//   - The artboard is fitted to the requested size with `Fit::contain` and centred,
//     which is what a person sees in the editor's default view and what keeps the
//     artwork's aspect ratio instead of stretching it.
extern "C"
{
#include "glad_custom.h"
}

#include "rive/file.hpp"
#include "rive/artboard.hpp"
#include "rive/animation/state_machine_instance.hpp"
#include "rive/animation/linear_animation_instance.hpp"
#include "rive/renderer/rive_renderer.hpp"
#include "rive/renderer/render_context.hpp"
#include "rive/renderer/gl/render_context_gl_impl.hpp"
#include "rive/renderer/gl/render_target_gl.hpp"

#include "png_writer.hpp"
#include "surface.hpp"

#include <sys/stat.h>
#include <sys/types.h>
#if defined(_WIN32)
#include <direct.h>
#endif

#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <iterator>
#include <memory>
#include <string>
#include <vector>

namespace orrive
{
/// Creates `path` and every parent it needs, like `mkdir -p`.
inline bool make_directory(const std::string& path)
{
    if (path.empty())
        return false;
    std::string walked;
    walked.reserve(path.size());
    for (size_t i = 0; i <= path.size(); ++i)
    {
        const bool at_end = i == path.size();
        if (!at_end && path[i] != '/' && path[i] != '\\')
        {
            walked.push_back(path[i]);
            continue;
        }
        if (!walked.empty() && walked != ".")
        {
#if defined(_WIN32)
            _mkdir(walked.c_str());
#else
            mkdir(walked.c_str(), 0777);
#endif
        }
        if (!at_end)
            walked.push_back(path[i]);
    }
#if defined(_WIN32)
    // `_stat` takes an `_stat64i32`, not a POSIX `struct stat`: MSVC's own header
    // declares both names and they are unrelated types, so the buffer has to be the
    // CRT's. Asking the Win32 API instead would be a third spelling of "is this a
    // directory" on a platform that already has one.
    struct _stat64i32 info
    {
    };
    return _stat(path.c_str(), &info) == 0;
#else
    struct stat info
    {
    };
    return stat(path.c_str(), &info) == 0 && S_ISDIR(info.st_mode);
#endif
}
} // namespace orrive

namespace
{
#ifndef OR_RIVE_RUNTIME_TAG
#define OR_RIVE_RUNTIME_TAG "unknown"
#endif
#ifndef OR_RIVE_RUNTIME_VERSION
#define OR_RIVE_RUNTIME_VERSION "unknown"
#endif

constexpr float kFixedStep = 1.0f / 120.0f;

std::vector<uint8_t> read_file(const char* path)
{
    std::ifstream in(path, std::ios::binary);
    return {std::istreambuf_iterator<char>(in), {}};
}

int usage(const char* message)
{
    std::fprintf(stderr,
                 "%s\n"
                 "usage: rive-render <file.riv> <frames-dir> <frame-count> <fps> <width> <height>\n"
                 "                   [--artboard NAME] [--state-machine NAME] [--animation NAME]\n",
                 message);
    return 2;
}
} // namespace

/// Prints what a .riv holds as one JSON object: artboards, and per artboard its
/// animations and state machines.
///
/// JSON by hand rather than a library: the shape is three arrays of strings and one
/// string per name needs escaping, which is the only thing this has to get right.
void print_json_string(const std::string& text)
{
    std::printf("\"");
    for (char character : text)
    {
        switch (character)
        {
            case '"': std::printf("\\\""); break;
            case '\\': std::printf("\\\\"); break;
            case '\n': std::printf("\\n"); break;
            case '\r': std::printf("\\r"); break;
            case '\t': std::printf("\\t"); break;
            default:
                if (static_cast<unsigned char>(character) < 0x20)
                    std::printf("\\u%04x", character);
                else
                    std::printf("%c", character);
        }
    }
    std::printf("\"");
}

int describe(const char* source)
{
    std::string surface_why;
    std::unique_ptr<orrive::Surface> surface = orrive::Surface::make(surface_why);
    if (!surface)
    {
        std::fprintf(stderr, "%s\n", surface_why.c_str());
        return 3;
    }
    const std::vector<uint8_t> bytes = read_file(source);
    if (bytes.empty())
    {
        std::fprintf(stderr, "the file is empty or cannot be read: %s\n", source);
        return 4;
    }
    rive::ImportResult imported = rive::ImportResult::malformed;
    rive::rcp<rive::File> file = rive::File::import(
        rive::Span<const uint8_t>(bytes.data(), bytes.size()), surface->context(), &imported);
    if (!file || imported != rive::ImportResult::success)
    {
        std::fprintf(stderr, "this is not a readable .riv file (import result %d)\n",
                     (int)imported);
        return 4;
    }

    std::printf("{\"bytes\": %zu, \"artboards\": [", bytes.size());
    const size_t count = file->artboardCount();
    for (size_t index = 0; index < count; ++index)
    {
        const std::string name = file->artboardNameAt(index);
        std::unique_ptr<rive::ArtboardInstance> artboard =
            name.empty() ? file->artboardAt(index) : file->artboardNamed(name);
        std::printf("%s{\"name\": ", index == 0 ? "" : ", ");
        print_json_string(name);
        // The bounds are what a person needs to know whether the file will be cropped
        // at the size they asked for, so they are part of the answer rather than
        // something they discover in the render.
        std::printf(", \"width\": %.3f, \"height\": %.3f", artboard->bounds().width(),
                    artboard->bounds().height());
        std::printf(", \"animations\": [");
        for (size_t at = 0; at < artboard->animationCount(); ++at)
        {
            if (at > 0)
                std::printf(", ");
            print_json_string(artboard->animationNameAt(at));
        }
        std::printf("], \"state_machines\": [");
        for (size_t at = 0; at < artboard->stateMachineCount(); ++at)
        {
            if (at > 0)
                std::printf(", ");
            print_json_string(artboard->stateMachineNameAt(at));
        }
        std::printf("]}");
    }
    std::printf("]}\n");
    return 0;
}

int main(int argc, char** argv)
{
    // The probe the catalog names. It answers the version of the RUNTIME the helper
    // was built against, because that is what decides whether a .riv is readable:
    // a helper built for an older runtime refuses a newer file, and the person
    // needs to see which one they have rather than a parse failure.
    if (argc == 2 && std::strcmp(argv[1], "--version") == 0)
    {
        // The bare version comes FIRST, because OR's probe takes the first token that
        // begins with a digit and `runtime-v0.1.830` does not: a tag with the vendor's
        // prefix on the front would read as a tool that printed no version at all, and
        // the panel would call a working helper "needs attention".
        // The OPTIONS come after the version, in the same answer, so a probe can tell a
        // helper that can serve this build from one that answers `--version` and nothing
        // else. Without that, an install from an older OR reads as ready and then fails
        // at the first question the panel asks.
        std::printf("rive-render %s (rive-runtime %s) options: describe artboard state-machine "
                    "animation\n",
                    OR_RIVE_RUNTIME_VERSION, OR_RIVE_RUNTIME_TAG);
        return 0;
    }
    // `--describe` answers what the file HOLDS, so a person (or a panel) can choose an
    // artboard, a state machine or an animation before anything is rendered. Rendering
    // without it means guessing which of several artboards the file opens by default,
    // and a file with a state machine draws something different from the animation of
    // the same name.
    if (argc == 3 && std::strcmp(argv[1], "--describe") == 0)
        return describe(argv[2]);

    if (argc < 7)
        return usage("not enough arguments");

    const std::string source = argv[1];
    const std::string frames = argv[2];
    const int frame_count = std::atoi(argv[3]);
    const int fps = std::atoi(argv[4]);
    const int width = std::atoi(argv[5]);
    const int height = std::atoi(argv[6]);
    if (frame_count <= 0 || frame_count > 36'000)
        return usage("the frame count must be between 1 and 36000");
    if (fps <= 0 || fps > 240)
        return usage("the frame rate must be between 1 and 240");
    if (width <= 0 || height <= 0 || width > 7680 || height > 7680)
        return usage("the size must be between 1 and 7680 in each direction");

    std::string artboard_name;
    std::string machine_name;
    std::string animation_name;
    for (int i = 7; i + 1 < argc; i += 2)
    {
        const std::string flag = argv[i];
        if (flag == "--artboard")
            artboard_name = argv[i + 1];
        else if (flag == "--state-machine")
            machine_name = argv[i + 1];
        else if (flag == "--animation")
            animation_name = argv[i + 1];
        else
            return usage(("unknown option " + flag).c_str());
    }

    // The folder the frames go into. Every other companion creates its own — the HTML
    // and glTF scripts both call `mkdirSync(outDir, { recursive: true })` — and this
    // one did not, so the first end-to-end run compiled, rendered a frame and then
    // failed to write it. Creating it here rather than in the caller keeps the promise
    // the catalog makes: a folder job writes `frame-NNNN.png` into `{frames}`, and the
    // program that writes them is the one that knows whether the folder is there.
    if (!orrive::make_directory(frames))
    {
        std::fprintf(stderr, "cannot create the frames folder: %s\n", frames.c_str());
        return 7;
    }

    // One surface, whichever backend this platform has. The reason a surface cannot
    // come up is printed: "no render context" would hide that macOS's GL stops at 4.1.
    std::string surface_why;
    std::unique_ptr<orrive::Surface> surface = orrive::Surface::make(surface_why);
    if (!surface)
    {
        std::fprintf(stderr, "%s\n", surface_why.c_str());
        return 3;
    }
    std::fprintf(stderr, "drawing through %s\n", surface->backend());

    const std::vector<uint8_t> bytes = read_file(source.c_str());
    if (bytes.empty())
    {
        std::fprintf(stderr, "the file is empty or cannot be read: %s\n", source.c_str());
        return 4;
    }

    rive::ImportResult imported = rive::ImportResult::malformed;
    rive::rcp<rive::File> file = rive::File::import(
        rive::Span<const uint8_t>(bytes.data(), bytes.size()), surface->context(), &imported);
    if (!file || imported != rive::ImportResult::success)
    {
        std::fprintf(stderr, "this is not a readable .riv file (import result %d)\n",
                     (int)imported);
        return 4;
    }

    std::unique_ptr<rive::ArtboardInstance> artboard =
        artboard_name.empty() ? file->artboardDefault() : file->artboardNamed(artboard_name);
    if (!artboard)
    {
        std::fprintf(stderr,
                     "this file holds no artboard%s%s\n",
                     artboard_name.empty() ? "" : " named ",
                     artboard_name.c_str());
        return 6;
    }
    if (!artboard_name.empty())
        artboard = artboard->instance();

    // A state machine wins over an animation, because that is the order a person
    // means them in: a file shipped with a machine is meant to run, and the
    // animation is the fallback for a file without one.
    std::unique_ptr<rive::StateMachineInstance> machine;
    std::unique_ptr<rive::LinearAnimationInstance> animation;
    if (!machine_name.empty())
        machine = artboard->stateMachineNamed(machine_name);
    else if (artboard->stateMachineCount() > 0)
        machine = artboard->defaultStateMachine();
    if (machine)
    {
        std::printf("drawing state machine %s\n", machine->name().c_str());
    }
    else
    {
        if (!animation_name.empty())
            animation = artboard->animationNamed(animation_name);
        else if (artboard->animationCount() > 0)
            animation = artboard->animationAt(0);
        if (animation)
            std::printf("drawing animation %s\n", animation->name().c_str());
        else
            std::printf("drawing a still artboard\n");
    }

    std::vector<uint8_t> pixels;
    float elapsed = 0.0f;
    for (int index = 0; index < frame_count; ++index)
    {
        // Advance to this frame's instant. The machine is stepped at the fixed rate
        // rather than jumping, so a transition that fires mid-way still fires at the
        // frame a person would see it in.
        const float target_time = static_cast<float>(index) / static_cast<float>(fps);
        while (elapsed + kFixedStep <= target_time)
        {
            if (machine)
                machine->advanceAndApply(kFixedStep);
            else if (animation)
                animation->advance(kFixedStep);
            else
                artboard->advance(kFixedStep);
            elapsed += kFixedStep;
        }

        if (!surface->beginFrame(static_cast<uint32_t>(width), static_cast<uint32_t>(height)))
        {
            std::fprintf(stderr, "cannot prepare a %dx%d frame\n", width, height);
            return 7;
        }
        rive::gpu::RenderContext::FrameDescriptor descriptor{};
        descriptor.renderTargetWidth = static_cast<uint32_t>(width);
        descriptor.renderTargetHeight = static_cast<uint32_t>(height);
        descriptor.loadAction = rive::gpu::LoadAction::clear;
        descriptor.clearColor = 0x00000000;
        surface->context()->beginFrame(descriptor);
        rive::RiveRenderer renderer(surface->context());
        renderer.save();
        renderer.align(rive::Fit::contain,
                       rive::Alignment::center,
                       rive::AABB(0, 0, static_cast<float>(width), static_cast<float>(height)),
                       artboard->bounds());
        if (machine)
            machine->draw(&renderer);
        else
            artboard->draw(&renderer);
        renderer.restore();
        rive::gpu::RenderContext::FlushResources flush{};
        flush.renderTarget = surface->target();
        // Metal records into the buffer it is given; GL ignores it. Either way the
        // surface owns the decision, not this file.
        flush.externalCommandBuffer = surface->commandBuffer();
        surface->context()->flush(flush);

        if (!surface->endFrame(pixels))
        {
            std::fprintf(stderr, "cannot read back frame %d\n", index);
            return 7;
        }
        char name[32];
        std::snprintf(name, sizeof(name), "frame-%04d.png", index);
        const std::string path = frames + "/" + name;
        if (!orrive::png::write(path, pixels.data(), static_cast<uint32_t>(width),
                                static_cast<uint32_t>(height)))
        {
            std::fprintf(stderr, "cannot write %s\n", path.c_str());
            return 7;
        }
    }

    std::printf("wrote %d frame(s) at %dx%d into %s\n", frame_count, width, height,
                frames.c_str());
    return 0;
}
