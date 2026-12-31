import CoreVideo
import Darwin
import FlutterMacOS

@usableFromInline @frozen struct OrViewerPixelBuffer {
  var pixels: UnsafePointer<UInt8>?
  var width: Int
  var height: Int
  var releaseContext: UnsafeMutableRawPointer?
}

private typealias AcquireLatest = @convention(c) (UnsafeMutableRawPointer) -> UInt8
private typealias ReleaseFrame = @convention(c) (UnsafeMutableRawPointer?) -> Void

private struct ViewerFfi {
  let acquire: AcquireLatest
  let release: ReleaseFrame
}

private func viewerFfi() -> ViewerFfi? {
  for index in 0..<_dyld_image_count() {
    guard let image = _dyld_get_image_name(index),
          String(cString: image).contains("or_app_bridge"),
          let handle = dlopen(image, RTLD_NOW | RTLD_NOLOAD) else {
      continue
    }
    defer { dlclose(handle) }
    guard let acquireSymbol = dlsym(handle, "or_viewer_acquire_latest"),
          let releaseSymbol = dlsym(handle, "or_viewer_release_frame") else {
      continue
    }
    return ViewerFfi(
      acquire: unsafeBitCast(acquireSymbol, to: AcquireLatest.self),
      release: unsafeBitCast(releaseSymbol, to: ReleaseFrame.self)
    )
  }
  return nil
}

/// A small ring of IOSurface-backed CVPixelBuffers reused across frames.
///
/// Allocating a fresh pixel buffer (and its IOSurface) every frame was the old
/// path and put steady pressure on the 16 GB Air: the texture is replaced up to
/// 30-60 times a second. A ring of three buffers means a buffer handed to
/// Flutter is not written again until three frames later, while the engine's
/// own retain keeps the currently displayed one alive. The ring is cleared when
/// the picture size changes, never mid-frame.
private final class ViewerPixelBufferPool {
  private static let ringSize = 3
  private var buffers: [CVPixelBuffer] = []
  private var width = 0
  private var height = 0
  private var next = 0

  /// Returns a locked, writable buffer of `width` x `height` BGRA, or nil when
  /// CoreVideo refuses the allocation.
  func nextBuffer(width: Int, height: Int) -> CVPixelBuffer? {
    if width != self.width || height != self.height {
      buffers.removeAll(keepingCapacity: true)
      next = 0
      self.width = width
      self.height = height
    }
    if buffers.count < Self.ringSize {
      let attributes = [
        kCVPixelBufferMetalCompatibilityKey as String: true,
        kCVPixelBufferIOSurfacePropertiesKey as String: [String: Any](),
      ] as CFDictionary
      var created: CVPixelBuffer?
      let status = CVPixelBufferCreate(
        kCFAllocatorDefault,
        width,
        height,
        kCVPixelFormatType_32BGRA,
        attributes,
        &created
      )
      guard status == kCVReturnSuccess, let created else { return nil }
      buffers.append(created)
    }
    let buffer = buffers[next]
    next = (next + 1) % Self.ringSize
    return buffer
  }

  func clear() {
    buffers.removeAll(keepingCapacity: false)
    width = 0
    height = 0
    next = 0
  }
}

private final class OrViewerTexture: NSObject, FlutterTexture {
  private let pool = ViewerPixelBufferPool()

  func copyPixelBuffer() -> Unmanaged<CVPixelBuffer>? {
    guard let ffi = viewerFfi() else { return nil }
    let framePointer = UnsafeMutablePointer<OrViewerPixelBuffer>.allocate(capacity: 1)
    framePointer.initialize(to: OrViewerPixelBuffer(pixels: nil, width: 0, height: 0, releaseContext: nil))
    defer {
      framePointer.deinitialize(count: 1)
      framePointer.deallocate()
    }
    guard ffi.acquire(UnsafeMutableRawPointer(framePointer)) != 0 else { return nil }
    let frame = framePointer.pointee
    defer { ffi.release(frame.releaseContext) }
    guard let pixels = frame.pixels, frame.width > 0, frame.height > 0,
          frame.width <= Int.max / frame.height / 4,
          frame.width * frame.height * 4 <= 256 * 1024 * 1024 else {
      return nil
    }

    guard let pixelBuffer = pool.nextBuffer(width: frame.width, height: frame.height) else {
      return nil
    }
    guard CVPixelBufferLockBaseAddress(pixelBuffer, []) == kCVReturnSuccess else { return nil }
    defer { CVPixelBufferUnlockBaseAddress(pixelBuffer, []) }
    guard let destination = CVPixelBufferGetBaseAddress(pixelBuffer) else { return nil }
    let sourceBytesPerRow = frame.width * 4
    // Metal/VideoToolbox IOSurfaces pad the stride (64-byte alignment on Apple
    // Silicon): the row copy uses the destination buffer's own bytesPerRow, not
    // `width * 4`, and leaves the padding untouched.
    let destinationBytesPerRow = CVPixelBufferGetBytesPerRow(pixelBuffer)
    guard destinationBytesPerRow >= sourceBytesPerRow else { return nil }
    for row in 0..<frame.height {
      destination.advanced(by: row * destinationBytesPerRow).copyMemory(
        from: UnsafeRawPointer(pixels.advanced(by: row * sourceBytesPerRow)),
        byteCount: sourceBytesPerRow
      )
    }
    return Unmanaged.passRetained(pixelBuffer)
  }
}

public class OrViewerTexturePlugin: NSObject, FlutterPlugin {
  private static let channelName = "or_viewer_texture"

  private var registrar: FlutterPluginRegistrar?
  private var textureId: Int64?
  private var texture: OrViewerTexture?

  public static func register(with registrar: FlutterPluginRegistrar) {
    let plugin = OrViewerTexturePlugin()
    plugin.registrar = registrar
    plugin.texture = OrViewerTexture()
    registrar.addMethodCallDelegate(
      plugin,
      channel: FlutterMethodChannel(
        name: channelName,
        binaryMessenger: registrar.messenger
      )
    )
  }

  public func handle(_ call: FlutterMethodCall, result: @escaping FlutterResult) {
    switch call.method {
    case "textureId":
      guard let registrar, let texture else {
        result(FlutterError(
          code: "TEXTURE_UNAVAILABLE",
          message: "The viewer texture registrar is unavailable.",
          details: nil
        ))
        return
      }
      let resolvedTextureId: Int64
      if let textureId {
        resolvedTextureId = textureId
      } else {
        let registeredId = registrar.textures.register(texture)
        guard registeredId != 0 else {
          result(FlutterError(
            code: "TEXTURE_UNAVAILABLE",
            message: "The viewer texture could not be registered.",
            details: nil
          ))
          return
        }
        textureId = registeredId
        resolvedTextureId = registeredId
      }
      result(resolvedTextureId)
    case "frameAvailable":
      guard let textureId, textureId != 0, let registrar else {
        result(false)
        return
      }
      registrar.textures.textureFrameAvailable(textureId)
      result(true)
    default:
      result(FlutterMethodNotImplemented)
    }
  }
}
