import AppKit

let args = CommandLine.arguments
let source = URL(fileURLWithPath: args[1])
let output = URL(fileURLWithPath: args[2])
let label = args.count > 3 ? args[3] : nil
let size = 1024

func band(_ label: String, variant: String) {
    let side = CGFloat(size)
    let rect = NSRect(x: 0, y: side * 0.11, width: side, height: side * 0.2)
    let fill = variant == "tinted" ? NSColor(white: 0.62, alpha: 1) : NSColor(srgbRed: 0.686, green: 0.322, blue: 0.871, alpha: 1)
    let ink = variant == "tinted" ? NSColor.black : NSColor.white
    fill.setFill()
    rect.fill()
    let font = NSFont.systemFont(ofSize: rect.height * 0.62, weight: .heavy)
    let text = NSAttributedString(string: label, attributes: [.font: font, .foregroundColor: ink, .kern: rect.height * 0.04])
    let textSize = text.size()
    text.draw(at: NSPoint(x: rect.midX - textSize.width / 2, y: rect.midY - textSize.height / 2))
}

for variant in ["light", "dark", "tinted"] {
    let svg = source.appendingPathComponent("\(variant).svg")
    guard let image = NSImage(contentsOf: svg) else { fatalError("cannot read \(svg.path)") }
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    let info = CGImageAlphaInfo.noneSkipLast.rawValue
    let context = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0, space: space, bitmapInfo: info)!
    NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
    image.draw(in: NSRect(x: 0, y: 0, width: size, height: size))
    if let label { band(label, variant: variant) }
    let rep = NSBitmapImageRep(cgImage: context.makeImage()!)
    let png = rep.representation(using: .png, properties: [:])!
    try png.write(to: output.appendingPathComponent("\(variant).png"))
}
