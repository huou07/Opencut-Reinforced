// The Metal surface, for Apple platforms.
//
// macOS cannot use the GL path: Core OpenGL stops at 4.1 and Rive's GL backend requires
// 4.2. Metal is what the platform has instead, it is what the runtime's standard macOS
// build carries, and it needs no window — a texture and a command queue are enough,
// which is also why this works over ssh.
#include "surface.hpp"

#include "rive/renderer/rive_renderer.hpp"
#include "rive/renderer/render_context.hpp"
#include "rive/renderer/metal/render_context_metal_impl.h"

#import <Metal/Metal.h>

#include <memory>

namespace orrive
{
namespace
{
class MetalSurface final : public Surface
{
public:
    bool open(std::string& why)
    {
        m_device = MTLCreateSystemDefaultDevice();
        if (m_device == nil)
        {
            why = "this machine has no Metal device";
            return false;
        }
        m_context = rive::gpu::RenderContextMetalImpl::MakeContext(m_device);
        if (!m_context)
        {
            why = "Metal refused a render context";
            return false;
        }
        m_queue = [m_device newCommandQueue];
        if (m_queue == nil)
        {
            why = "Metal refused a command queue";
            return false;
        }
        return true;
    }

    ~MetalSurface() override
    {
        m_target = nullptr;
        m_texture = nil;
    }

    bool ready() const override { return m_context != nullptr && m_queue != nil; }
    const char* backend() const override { return "metal"; }
    rive::gpu::RenderContext* context() override { return m_context.get(); }
    rive::gpu::RenderTarget* target() override { return m_target.get(); }

    bool beginFrame(uint32_t width, uint32_t height) override
    {
        if (m_texture == nil || m_width != width || m_height != height)
        {
            MTLTextureDescriptor* descriptor = [MTLTextureDescriptor
                texture2DDescriptorWithPixelFormat:MTLPixelFormatBGRA8Unorm
                                             width:width
                                            height:height
                                         mipmapped:NO];
            // Render target AND read source: the readback below is a blit out of it.
            descriptor.usage = MTLTextureUsageRenderTarget | MTLTextureUsageShaderRead;
            descriptor.storageMode = MTLStorageModePrivate;
            m_texture = [m_device newTextureWithDescriptor:descriptor];
            if (m_texture == nil)
                return false;
            m_target = m_context->static_impl_cast<rive::gpu::RenderContextMetalImpl>()
                           ->makeRenderTarget(MTLPixelFormatBGRA8Unorm, width, height);
            m_target->setTargetTexture(m_texture);
            m_width = width;
            m_height = height;
        }
        m_command = [m_queue commandBuffer];
        return m_command != nil;
    }

    void* commandBuffer() override
    {
        // `__bridge_retained` is not needed: the buffer is owned by this object for the
        // length of the frame, and the runtime only writes into it.
        return (__bridge void*)m_command;
    }

    bool endFrame(std::vector<uint8_t>& pixels) override
    {
        // Rendering went into a private texture, so the pixels have to be blitted into
        // a buffer the CPU can see. One buffer per frame, sized exactly, because a
        // renderer that reused a large one would make the last frame the only one whose
        // readback is checked.
        const size_t rowBytes = static_cast<size_t>(m_width) * 4u;
        const size_t length = rowBytes * m_height;
        id<MTLBuffer> buffer = [m_device newBufferWithLength:length
                                                     options:MTLResourceStorageModeShared];
        if (buffer == nil)
            return false;
        id<MTLCommandBuffer> command = m_command;
        m_command = nil;
        if (command == nil)
            return false;
        id<MTLBlitCommandEncoder> blit = [command blitCommandEncoder];
        [blit copyFromTexture:m_texture
                  sourceSlice:0
                  sourceLevel:0
                 sourceOrigin:MTLOriginMake(0, 0, 0)
                   sourceSize:MTLSizeMake(m_width, m_height, 1)
                     toBuffer:buffer
            destinationOffset:0
       destinationBytesPerRow:rowBytes
     destinationBytesPerImage:length];
        [blit endEncoding];
        [command commit];
        [command waitUntilCompleted];

        pixels.assign(length, 0);
        const uint8_t* source = static_cast<const uint8_t*>(buffer.contents);
        // BGRA in memory, RGBA in every other companion's PNG, and Metal's rows are top
        // down already — the opposite of GL, so no flip here.
        for (size_t i = 0; i < length; i += 4)
        {
            pixels[i] = source[i + 2];
            pixels[i + 1] = source[i + 1];
            pixels[i + 2] = source[i];
            pixels[i + 3] = source[i + 3];
        }
        return true;
    }

private:
    id<MTLDevice> m_device = nil;
    id<MTLCommandQueue> m_queue = nil;
    id<MTLTexture> m_texture = nil;
    id<MTLCommandBuffer> m_command = nil;
    std::unique_ptr<rive::gpu::RenderContext> m_context;
    rive::rcp<rive::gpu::RenderTargetMetal> m_target;
    uint32_t m_width = 0;
    uint32_t m_height = 0;
};
} // namespace

bool try_open_metal_surface(std::string& why, std::unique_ptr<Surface>& out)
{
    auto surface = std::make_unique<MetalSurface>();
    if (!surface->open(why))
        return false;
    out = std::move(surface);
    return true;
}
} // namespace orrive
