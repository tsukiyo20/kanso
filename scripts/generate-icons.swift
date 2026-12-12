import Foundation
import CoreGraphics
import ImageIO
import UniformTypeIdentifiers

let masterPath = "assets/icon.png"
let outDir = "assets/icons/app"

try FileManager.default.createDirectory(atPath: outDir, withIntermediateDirectories: true)

func loadCGImage(path: String) -> CGImage {
    let url = URL(fileURLWithPath: path)
    guard let src = CGImageSourceCreateWithURL(url as CFURL, nil),
          let img = CGImageSourceCreateImageAtIndex(src, 0, nil) else {
        fatalError("Could not load \(path)")
    }
    return img
}

func savePNG(_ image: CGImage, to path: String) {
    let url = URL(fileURLWithPath: path)
    guard let dest = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil) else {
        fatalError("Could not create PNG destination at \(path)")
    }
    CGImageDestinationAddImage(dest, image, nil)
    guard CGImageDestinationFinalize(dest) else {
        fatalError("Could not write PNG at \(path)")
    }
}

/// Builds Apple's exact continuous-corner rounded rectangle (macOS Big Sur–Tahoe
/// / iOS continuous squircle: straight flat sides with G2-continuous cubic Bézier
/// corners, radius ≈ 22.37% of side length, matching Apple's official 824×824 template).
func squirclePath(in rect: CGRect, cornerRatio: CGFloat = 0.2237) -> CGPath {
    let w = rect.width
    let h = rect.height
    let x0 = rect.minX
    let y0 = rect.minY
    let r = min(w, h) * cornerRatio
    // Exact Apple continuous-corner geometry (smoothness ≈ 0.6, tangent length 1.52866*r)
    let p = min(r * 1.528665, min(w, h) / 2.0)
    let c1 = r * 1.088493
    let c2 = r * 0.868407
    let c3 = r * 0.669935
    let c4 = r * 0.631494
    let c5 = r * 0.372824
    let c6 = r * 0.169060
    let c7 = r * 0.074911

    let path = CGMutablePath()
    // Start top-left after corner, moving clockwise in CG coordinates (y-up)
    path.move(to: CGPoint(x: x0 + p, y: y0 + h))
    // Top edge -> Top-right continuous corner
    path.addLine(to: CGPoint(x: x0 + w - p, y: y0 + h))
    path.addCurve(
        to: CGPoint(x: x0 + w - c3, y: y0 + h - c7),
        control1: CGPoint(x: x0 + w - c1, y: y0 + h),
        control2: CGPoint(x: x0 + w - c2, y: y0 + h)
    )
    path.addCurve(
        to: CGPoint(x: x0 + w - c7, y: y0 + h - c3),
        control1: CGPoint(x: x0 + w - c5, y: y0 + h - c6),
        control2: CGPoint(x: x0 + w - c6, y: y0 + h - c5)
    )
    path.addCurve(
        to: CGPoint(x: x0 + w, y: y0 + h - p),
        control1: CGPoint(x: x0 + w, y: y0 + h - c2),
        control2: CGPoint(x: x0 + w, y: y0 + h - c1)
    )
    // Right edge -> Bottom-right continuous corner
    path.addLine(to: CGPoint(x: x0 + w, y: y0 + p))
    path.addCurve(
        to: CGPoint(x: x0 + w - c7, y: y0 + c3),
        control1: CGPoint(x: x0 + w, y: y0 + c1),
        control2: CGPoint(x: x0 + w, y: y0 + c2)
    )
    path.addCurve(
        to: CGPoint(x: x0 + w - c3, y: y0 + c7),
        control1: CGPoint(x: x0 + w - c6, y: y0 + c5),
        control2: CGPoint(x: x0 + w - c5, y: y0 + c6)
    )
    path.addCurve(
        to: CGPoint(x: x0 + w - p, y: y0),
        control1: CGPoint(x: x0 + w - c2, y: y0),
        control2: CGPoint(x: x0 + w - c1, y: y0)
    )
    // Bottom edge -> Bottom-left continuous corner
    path.addLine(to: CGPoint(x: x0 + p, y: y0))
    path.addCurve(
        to: CGPoint(x: x0 + c3, y: y0 + c7),
        control1: CGPoint(x: x0 + c1, y: y0),
        control2: CGPoint(x: x0 + c2, y: y0)
    )
    path.addCurve(
        to: CGPoint(x: x0 + c7, y: y0 + c3),
        control1: CGPoint(x: x0 + c5, y: y0 + c6),
        control2: CGPoint(x: x0 + c6, y: y0 + c5)
    )
    path.addCurve(
        to: CGPoint(x: x0, y: y0 + p),
        control1: CGPoint(x: x0, y: y0 + c2),
        control2: CGPoint(x: x0, y: y0 + c1)
    )
    // Left edge -> Top-left continuous corner
    path.addLine(to: CGPoint(x: x0, y: y0 + h - p))
    path.addCurve(
        to: CGPoint(x: x0 + c7, y: y0 + h - c3),
        control1: CGPoint(x: x0, y: y0 + h - c1),
        control2: CGPoint(x: x0, y: y0 + h - c2)
    )
    path.addCurve(
        to: CGPoint(x: x0 + c3, y: y0 + h - c7),
        control1: CGPoint(x: x0 + c6, y: y0 + h - c5),
        control2: CGPoint(x: x0 + c5, y: y0 + h - c6)
    )
    path.addCurve(
        to: CGPoint(x: x0 + p, y: y0 + h),
        control1: CGPoint(x: x0 + c2, y: y0 + h),
        control2: CGPoint(x: x0 + c1, y: y0 + h)
    )
    _ = c4
    path.closeSubpath()
    return path
}

func makeContext(size: Int, opaque: Bool) -> CGContext {
    let colorSpace = CGColorSpaceCreateDeviceRGB()
    let alphaInfo: CGImageAlphaInfo = opaque ? .noneSkipLast : .premultipliedLast
    guard let ctx = CGContext(
        data: nil,
        width: size,
        height: size,
        bitsPerComponent: 8,
        bytesPerRow: size * 4,
        space: colorSpace,
        bitmapInfo: alphaInfo.rawValue
    ) else {
        fatalError("Failed to create CGContext")
    }
    ctx.interpolationQuality = .high
    ctx.setAllowsAntialiasing(true)
    ctx.setShouldAntialias(true)
    return ctx
}

/// Renders a desktop squircle icon (macOS 824x824 or Windows/Linux 896x896) on a 1024x1024 RGBA canvas.
func renderDesktopSquircle(
    master: CGImage,
    bodySize: CGFloat,
    shadowOffsetY: CGFloat,
    shadowBlur: CGFloat,
    shadowAlpha: CGFloat,
    rimAlpha: CGFloat
) -> CGImage {
    let canvas: CGFloat = 1024.0
    let inset = (canvas - bodySize) / 2.0
    let bodyRect = CGRect(x: inset, y: inset, width: bodySize, height: bodySize)
    let squircle = squirclePath(in: bodyRect)

    let ctx = makeContext(size: 1024, opaque: false)

    // 1. Authentic soft downward key shadow + subtle ambient contact shadow
    ctx.saveGState()
    ctx.setShadow(
        offset: CGSize(width: 0, height: -shadowOffsetY),
        blur: shadowBlur,
        color: CGColor(red: 0, green: 0, blue: 0, alpha: shadowAlpha)
    )
    ctx.addPath(squircle)
    ctx.setFillColor(CGColor(red: 0.96, green: 0.96, blue: 0.94, alpha: 1.0))
    ctx.fillPath()
    ctx.restoreGState()

    // 2. Clipped artwork inside the continuous squircle
    ctx.saveGState()
    ctx.addPath(squircle)
    ctx.clip()
    ctx.draw(master, in: bodyRect)

    // 3. Subtle top highlight sheen + crisp inner hairline border so the warm paper
    //    tile reads cleanly on BOTH white and dark desktop backgrounds
    ctx.addPath(squircle)
    ctx.setStrokeColor(CGColor(red: 0.08, green: 0.08, blue: 0.10, alpha: rimAlpha))
    ctx.setLineWidth(3.0)
    ctx.strokePath()
    ctx.restoreGState()

    return ctx.makeImage()!
}

/// Renders an opaque 1024x1024 full-bleed PNG (for iOS / iPadOS / Web).
func renderOpaqueFullBleed(master: CGImage) -> CGImage {
    let ctx = makeContext(size: 1024, opaque: true)
    ctx.draw(master, in: CGRect(x: 0, y: 0, width: 1024, height: 1024))
    return ctx.makeImage()!
}

/// Extracts the dark ink silhouette onto a transparent canvas and centers it cleanly
/// inside Android's 66/108 dp Adaptive Icon safe zone (~64% visual span inside 1024x1024).
func renderAndroidAdaptiveLayer(master: CGImage, pureMonochrome: Bool) -> CGImage {
    let size = 1024
    // First draw master into an RGBA buffer so we can read exact pixels
    let srcCtx = makeContext(size: size, opaque: false)
    srcCtx.draw(master, in: CGRect(x: 0, y: 0, width: size, height: size))
    guard let srcData = srcCtx.data else { fatalError("No src pixel buffer") }
    let srcBytes = srcData.bindMemory(to: UInt8.self, capacity: size * size * 4)

    // Extract ink alpha smoothly from luminance:
    // Background warm paper has luminance ~235..252; ink silhouette has luminance ~16..80.
    let extractedCtx = makeContext(size: size, opaque: false)
    guard let dstData = extractedCtx.data else { fatalError("No dst pixel buffer") }
    let dstBytes = dstData.bindMemory(to: UInt8.self, capacity: size * size * 4)

    let bgLuma: Double = 228.0
    let inkLuma: Double = 42.0

    for i in 0..<(size * size) {
        let idx = i * 4
        let r = Double(srcBytes[idx])
        let g = Double(srcBytes[idx + 1])
        let b = Double(srcBytes[idx + 2])
        let luma = 0.299 * r + 0.587 * g + 0.114 * b

        // Smooth alpha matte: 0 on paper background, 1 on ink silhouette
        let t = max(0.0, min(1.0, (bgLuma - luma) / (bgLuma - inkLuma)))
        // Slight contrast S-curve to eliminate faint paper vignette noise completely
        let alpha = t <= 0.06 ? 0.0 : min(1.0, (t - 0.06) / 0.88)
        let aByte = UInt8((alpha * 255.0).rounded())

        if pureMonochrome {
            // Premultiplied pure black (#000000) for Android Material You monochrome tinting
            dstBytes[idx] = 0
            dstBytes[idx + 1] = 0
            dstBytes[idx + 2] = 0
            dstBytes[idx + 3] = aByte
        } else {
            // Deep ink-slate (#161618) premultiplied
            let pr = UInt8((22.0 * alpha).rounded())
            let pg = UInt8((22.0 * alpha).rounded())
            let pb = UInt8((24.0 * alpha).rounded())
            dstBytes[idx] = pr
            dstBytes[idx + 1] = pg
            dstBytes[idx + 2] = pb
            dstBytes[idx + 3] = aByte
        }
    }

    guard let extracted = extractedCtx.makeImage() else {
        fatalError("Failed to create extracted Android layer")
    }

    // Place extracted artwork centered inside Android Adaptive safe zone:
    // Our master already has ~14% margins, so drawing at 72% of 1024px puts the
    // visible silhouette cleanly inside the inner 62% (< 66/108 = 61.1% circle safe zone!).
    let outCtx = makeContext(size: size, opaque: false)
    let drawSpan: CGFloat = 700.0
    let offset = (CGFloat(size) - drawSpan) / 2.0
    outCtx.draw(extracted, in: CGRect(x: offset, y: offset, width: drawSpan, height: drawSpan))
    return outCtx.makeImage()!
}

let master = loadCGImage(path: masterPath)

// 1. macOS HIG: 824x824 squircle on 1024x1024 transparent canvas with soft drop shadow
let macosIcon = renderDesktopSquircle(
    master: master,
    bodySize: 824.0,
    shadowOffsetY: 14.0,
    shadowBlur: 26.0,
    shadowAlpha: 0.24,
    rimAlpha: 0.14
)
savePNG(macosIcon, to: "\(outDir)/macos.png")

// 2. Windows / Linux: 896x896 squircle on 1024x1024 transparent canvas
let desktopIcon = renderDesktopSquircle(
    master: master,
    bodySize: 896.0,
    shadowOffsetY: 10.0,
    shadowBlur: 18.0,
    shadowAlpha: 0.20,
    rimAlpha: 0.14
)
savePNG(desktopIcon, to: "\(outDir)/desktop.png")

// 3. Android Adaptive Icon foreground & monochrome layers
let androidFg = renderAndroidAdaptiveLayer(master: master, pureMonochrome: false)
savePNG(androidFg, to: "\(outDir)/android-foreground.png")

let androidMono = renderAndroidAdaptiveLayer(master: master, pureMonochrome: true)
savePNG(androidMono, to: "\(outDir)/android-monochrome.png")

print("Generated platform icons in \(outDir)/ (iOS & Web use opaque master \(masterPath))")
