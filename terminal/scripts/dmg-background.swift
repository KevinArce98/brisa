import AppKit
import CoreText

let arguments = CommandLine.arguments
guard arguments.count == 4, let scale = Double(arguments[2]) else {
    FileHandle.standardError.write(Data("usage: dmg-background.swift <fonts-dir> <scale> <output.png>\n".utf8))
    exit(64)
}
let fontsDirectory = URL(fileURLWithPath: arguments[1])
let outputURL = URL(fileURLWithPath: arguments[3])
let size = CGSize(width: 660, height: 420)
let appCenter = CGPoint(x: 180, y: 232)
let applicationsCenter = CGPoint(x: 480, y: 232)

for file in (try? FileManager.default.contentsOfDirectory(at: fontsDirectory, includingPropertiesForKeys: nil)) ?? [] {
    CTFontManagerRegisterFontsForURL(file as CFURL, .process, nil)
}

let pixelWidth = Int(size.width * scale)
let pixelHeight = Int(size.height * scale)
let colorSpace = CGColorSpace(name: CGColorSpace.sRGB)!
let context = CGContext(
    data: nil,
    width: pixelWidth,
    height: pixelHeight,
    bitsPerComponent: 8,
    bytesPerRow: 0,
    space: colorSpace,
    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
)!
context.scaleBy(x: scale, y: scale)

func color(_ hex: UInt32, _ alpha: CGFloat = 1) -> CGColor {
    CGColor(
        srgbRed: CGFloat((hex >> 16) & 0xff) / 255,
        green: CGFloat((hex >> 8) & 0xff) / 255,
        blue: CGFloat(hex & 0xff) / 255,
        alpha: alpha
    )
}

let topColor: [CGFloat] = [0x5f, 0x9f, 0xab]
let bottomColor: [CGFloat] = [0x3d, 0x76, 0x84]
context.saveGState()
context.scaleBy(x: 1 / scale, y: 1 / scale)
for row in 0..<pixelHeight {
    let progress = CGFloat(row) / CGFloat(pixelHeight - 1)
    let channels = (0..<3).map { (bottomColor[$0] + (topColor[$0] - bottomColor[$0]) * progress).rounded() / 255 }
    context.setFillColor(CGColor(srgbRed: channels[0], green: channels[1], blue: channels[2], alpha: 1))
    context.fill(CGRect(x: 0, y: row, width: pixelWidth, height: 1))
}
context.restoreGState()

context.setLineCap(.round)
let streaks: [(y: CGFloat, start: CGFloat, length: CGFloat, width: CGFloat, alpha: CGFloat)] = [
    (372, 330, 250, 5, 0.10), (350, 410, 190, 5, 0.07), (92, 28, 140, 5, 0.09), (70, 18, 96, 5, 0.06),
]
for streak in streaks {
    let path = CGMutablePath()
    path.move(to: CGPoint(x: streak.start, y: streak.y))
    path.addCurve(
        to: CGPoint(x: streak.start + streak.length, y: streak.y + 6),
        control1: CGPoint(x: streak.start + streak.length * 0.35, y: streak.y + 14),
        control2: CGPoint(x: streak.start + streak.length * 0.7, y: streak.y - 10)
    )
    context.addPath(path)
    context.setStrokeColor(color(0xffffff, streak.alpha))
    context.setLineWidth(streak.width)
    context.strokePath()
}

let arrowStart = CGPoint(x: appCenter.x + 92, y: appCenter.y)
let arrowEnd = CGPoint(x: applicationsCenter.x - 92, y: appCenter.y)
context.setStrokeColor(color(0xffffff, 0.9))
context.setLineWidth(5)
context.setLineJoin(.round)
context.setLineDash(phase: 0, lengths: [1, 13])
context.move(to: arrowStart)
context.addLine(to: CGPoint(x: arrowEnd.x - 16, y: arrowEnd.y))
context.strokePath()
context.setLineDash(phase: 0, lengths: [])
context.move(to: CGPoint(x: arrowEnd.x - 16, y: arrowEnd.y + 14))
context.addLine(to: arrowEnd)
context.addLine(to: CGPoint(x: arrowEnd.x - 16, y: arrowEnd.y - 14))
context.strokePath()

func draw(_ text: String, fontSize: CGFloat, alpha: CGFloat, centerX: CGFloat, baseline: CGFloat) {
    let font = CTFontCreateWithName("DMMono-Regular" as CFString, fontSize, nil)
    let attributes: [NSAttributedString.Key: Any] = [
        .font: font,
        .foregroundColor: NSColor(srgbRed: 1, green: 1, blue: 1, alpha: alpha),
        .kern: 0.4,
    ]
    let line = CTLineCreateWithAttributedString(NSAttributedString(string: text, attributes: attributes))
    let width = CGFloat(CTLineGetTypographicBounds(line, nil, nil, nil))
    context.textPosition = CGPoint(x: centerX - width / 2, y: baseline)
    CTLineDraw(line, context)
}

draw("Arrastra Brisa a Aplicaciones", fontSize: 15, alpha: 0.96, centerX: size.width / 2, baseline: 74)
draw("Drag Brisa to Applications", fontSize: 12, alpha: 0.72, centerX: size.width / 2, baseline: 52)

guard let image = context.makeImage(),
      let destination = CGImageDestinationCreateWithURL(outputURL as CFURL, "public.png" as CFString, 1, nil) else { exit(1) }
let dpi = 72 * scale
CGImageDestinationAddImage(destination, image, [kCGImagePropertyDPIWidth: dpi, kCGImagePropertyDPIHeight: dpi] as CFDictionary)
exit(CGImageDestinationFinalize(destination) ? 0 : 1)
