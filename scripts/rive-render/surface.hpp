// The one platform surface the helper draws through.
//
// Linux and Windows have an OpenGL context Rive's GL backend accepts. macOS does not
// have that option any more: its GL is capped at 4.1 and Rive requires 4.2, so the same
// machine that builds `librive_pls_renderer.a` cannot render through it. What macOS DOES
// ship is the runtime's Metal backend, which is in the archive the standard build
// produces.
//
// The interface below is therefore about one picture and nothing else: make a surface,
// begin a frame, end a frame, read the pixels out. Everything above it — loading the
// file, choosing an artboard, advancing a state machine — is platform-independent, which
// is the point of putting the line here rather than in `main.cpp`.
#pragma once

#include <cstdint>
#include <memory>
#include <string>
#include <vector>

namespace rive::gpu
{
class RenderContext;
class RenderTarget;
} // namespace rive::gpu

namespace orrive
{
/// A drawable surface of a fixed size, with one GPU backend behind it.
class Surface
{
public:
    virtual ~Surface() = default;

    /// Prepares one frame of this size, reallocating when it changes.
    virtual bool beginFrame(uint32_t width, uint32_t height) = 0;

    /// The backend's command buffer for this frame, or null when it needs none.
    ///
    /// Metal's `flush` records into the buffer it is HANDED, so a null one means it
    /// records into nothing and every draw is silently dropped — files still appear,
    /// fully transparent. OpenGL needs no such thing.
    virtual void* commandBuffer() { return nullptr; }

    /// Finishes the frame, waits for the GPU and fills `pixels`, top row first.
    virtual bool endFrame(std::vector<uint8_t>& pixels) = 0;

    /// The runtime context this surface draws with.
    virtual rive::gpu::RenderContext* context() = 0;

    /// The render target the flush writes into.
    virtual rive::gpu::RenderTarget* target() = 0;

    /// True when the backend has what it needs (a device, a queue, a context).
    virtual bool ready() const = 0;

    /// Names the backend, for the message a failure prints.
    virtual const char* backend() const = 0;

    /// Creates the best surface this platform has, or null with `why` filled in.
    static std::unique_ptr<Surface> make(std::string& why);
};
} // namespace orrive
