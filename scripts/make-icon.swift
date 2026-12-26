// Draws the Flint app icon and writes AppIcon.icns.
// Usage: swift scripts/make-icon.swift OUT_DIR
// Design (see the Claude artifact, round 5): a metal bezel, a black ring, a dark glass screen
// with a faint ember glow, a grey prompt chevron and an ember spark. Drawn on a 100-unit grid
// that sits inside the macOS icon grid (artwork is 84/100 of the canvas, centred).
import AppKit

let outDir = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "."
let space = CGColorSpaceCreateDeviceRGB()

func hex(_ value: UInt32) -> CGColor {
    CGColor(red: CGFloat((value >> 16) & 0xff) / 255, green: CGFloat((value >> 8) & 0xff) / 255,
            blue: CGFloat(value & 0xff) / 255, alpha: 1)
}

func roundedPath(_ rect: CGRect, radius: CGFloat) -> CGPath {
    CGPath(roundedRect: rect, cornerWidth: radius, cornerHeight: radius, transform: nil)
}

func render(pixels: Int) -> CGImage {
    let ctx = CGContext(data: nil, width: pixels, height: pixels, bitsPerComponent: 8, bytesPerRow: 0,
                        space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    let px = CGFloat(pixels)
    // Top-left origin, y down, like the artboard. Artwork inset to 8% per side on a 100 grid.
    ctx.translateBy(x: 0, y: px)
    ctx.scaleBy(x: px / 100, y: -px / 100)
    ctx.translateBy(x: 8, y: 8)
    ctx.scaleBy(x: 0.84, y: 0.84)

    // Bezel: metal, light at the top.
    let bezel = CGRect(x: 0, y: 0, width: 100, height: 100)
    ctx.saveGState()
    ctx.addPath(roundedPath(bezel, radius: 22.4))
    ctx.clip()
    let metal = CGGradient(colorsSpace: space, colors: [hex(0xE4E6EA), hex(0x8A8E96)] as CFArray, locations: [0, 1])!
    ctx.drawLinearGradient(metal, start: CGPoint(x: 50, y: 0), end: CGPoint(x: 50, y: 100), options: [])
    ctx.restoreGState()

    // Black ring.
    ctx.setFillColor(hex(0x050506))
    ctx.addPath(roundedPath(CGRect(x: 7, y: 7, width: 86, height: 86), radius: 17))
    ctx.fillPath()

    // Glass screen with an ember glow in the lower right.
    let screen = CGRect(x: 11, y: 11, width: 78, height: 78)
    ctx.saveGState()
    ctx.addPath(roundedPath(screen, radius: 14))
    ctx.clip()
    let glass = CGGradient(colorsSpace: space, colors: [hex(0x3A2A1A), hex(0x141418)] as CFArray, locations: [0, 1])!
    ctx.drawRadialGradient(glass, startCenter: CGPoint(x: 78, y: 90), startRadius: 0,
                           endCenter: CGPoint(x: 78, y: 90), endRadius: 70, options: [.drawsAfterEndLocation])
    ctx.restoreGState()

    // Prompt chevron.
    ctx.setStrokeColor(hex(0xB9BDC6))
    ctx.setLineWidth(6.5)
    ctx.setLineCap(.round)
    ctx.setLineJoin(.round)
    ctx.beginPath()
    ctx.move(to: CGPoint(x: 24, y: 38))
    ctx.addLine(to: CGPoint(x: 38, y: 50))
    ctx.addLine(to: CGPoint(x: 24, y: 62))
    ctx.strokePath()

    // Ember spark.
    ctx.setFillColor(hex(0xF2A65A))
    ctx.beginPath()
    ctx.move(to: CGPoint(x: 68, y: 34))
    ctx.addLine(to: CGPoint(x: 72, y: 48))
    ctx.addLine(to: CGPoint(x: 86, y: 52))
    ctx.addLine(to: CGPoint(x: 72, y: 56))
    ctx.addLine(to: CGPoint(x: 68, y: 70))
    ctx.addLine(to: CGPoint(x: 64, y: 56))
    ctx.addLine(to: CGPoint(x: 50, y: 52))
    ctx.addLine(to: CGPoint(x: 64, y: 48))
    ctx.closePath()
    ctx.fillPath()

    return ctx.makeImage()!
}

func writePNG(_ image: CGImage, to path: String) {
    let url = URL(fileURLWithPath: path) as CFURL
    let dest = CGImageDestinationCreateWithURL(url, "public.png" as CFString, 1, nil)!
    CGImageDestinationAddImage(dest, image, nil)
    CGImageDestinationFinalize(dest)
}

/// Straight-alpha RGBA bytes, row by row, top to bottom: the layout egui's IconData expects.
func writeRGBA(_ image: CGImage, to path: String) {
    let w = image.width, h = image.height
    var bytes = [UInt8](repeating: 0, count: w * h * 4)
    let ctx = CGContext(data: &bytes, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
                        space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    ctx.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
    for i in stride(from: 0, to: bytes.count, by: 4) {
        let a = bytes[i + 3]
        if a > 0 && a < 255 {
            for c in 0..<3 { bytes[i + c] = UInt8(min(255, Int(bytes[i + c]) * 255 / Int(a))) }
        }
    }
    FileManager.default.createFile(atPath: path, contents: Data(bytes))
}

let iconset = "\(outDir)/AppIcon.iconset"
try? FileManager.default.removeItem(atPath: iconset)
try! FileManager.default.createDirectory(atPath: iconset, withIntermediateDirectories: true)
// (file name, pixel size) pairs required by iconutil.
let entries: [(String, Int)] = [
    ("icon_16x16.png", 16), ("icon_16x16@2x.png", 32), ("icon_32x32.png", 32), ("icon_32x32@2x.png", 64),
    ("icon_128x128.png", 128), ("icon_128x128@2x.png", 256), ("icon_256x256.png", 256),
    ("icon_256x256@2x.png", 512), ("icon_512x512.png", 512), ("icon_512x512@2x.png", 1024),
]
for (name, px) in entries {
    writePNG(render(pixels: px), to: "\(iconset)/\(name)")
}
writePNG(render(pixels: 1024), to: "\(outDir)/AppIcon-1024.png")
// Raw RGBA (straight alpha, 256x256) for the window and Dock icon at runtime.
writeRGBA(render(pixels: 256), to: "\(outDir)/app-icon-256.rgba")
print("wrote \(iconset)")
