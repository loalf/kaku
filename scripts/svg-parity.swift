// How far WebKit and Chrome draw kaku's SVG from what resvg draws: for
// each NAME given, compares DIR/NAME.png (resvg) with WebKit's drawing of
// DIR/NAME.html (taken here) and with DIR/NAME.chrome.png (taken by
// svg-parity.sh), and writes DIR/NAME.webkit.png and the differences,
// DIR/NAME.{webkit,chrome}.diff.png. Built and run by scripts/svg-parity.sh.
//
//   svg-parity-compare DIR NAME...

import AppKit
import WebKit

/// A pixel differs when a channel is this far from resvg's (of 255).
let threshold = 40

struct Bitmap {
    let width: Int
    let height: Int
    var rgba: [UInt8]

    init(width: Int, height: Int) {
        self.width = width
        self.height = height
        rgba = [UInt8](repeating: 255, count: width * height * 4)
    }

    /// `image` drawn over white at width × height.
    init(_ image: CGImage, width: Int, height: Int) {
        self.init(width: width, height: height)
        rgba.withUnsafeMutableBytes { buf in
            let ctx = CGContext(
                data: buf.baseAddress, width: width, height: height, bitsPerComponent: 8,
                bytesPerRow: width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
            ctx.setFillColor(.white)
            ctx.fill(CGRect(x: 0, y: 0, width: width, height: height))
            ctx.interpolationQuality = .high
            ctx.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
        }
    }

    func write(_ path: String) {
        var data = rgba
        data.withUnsafeMutableBytes { buf in
            let ctx = CGContext(
                data: buf.baseAddress, width: width, height: height, bitsPerComponent: 8,
                bytesPerRow: width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
            let rep = NSBitmapImageRep(cgImage: ctx.makeImage()!)
            try? rep.representation(using: .png, properties: [:])!
                .write(to: URL(fileURLWithPath: path))
        }
    }
}

func load(_ path: String) -> CGImage? {
    guard let src = CGImageSourceCreateWithURL(URL(fileURLWithPath: path) as CFURL, nil) else {
        return nil
    }
    return CGImageSourceCreateImageAtIndex(src, 0, nil)
}

/// The share of pixels that differ, the mean difference per channel, and
/// an image of where they differ (red) over a faint copy of resvg's.
func compare(_ a: Bitmap, _ b: Bitmap) -> (Double, Double, Bitmap) {
    var diff = Bitmap(width: a.width, height: a.height)
    var differing = 0
    var total = 0
    for i in stride(from: 0, to: a.rgba.count, by: 4) {
        var most = 0
        for c in 0..<3 {
            let d = abs(Int(a.rgba[i + c]) - Int(b.rgba[i + c]))
            total += d
            most = max(most, d)
        }
        if most > threshold {
            differing += 1
            diff.rgba[i] = 255
            diff.rgba[i + 1] = 0
            diff.rgba[i + 2] = 0
        } else {
            for c in 0..<3 {
                diff.rgba[i + c] = UInt8(255 - (255 - Int(a.rgba[i + c])) / 5)
            }
        }
    }
    let pixels = Double(a.width * a.height)
    return (Double(differing) / pixels, Double(total) / (pixels * 3), diff)
}

/// Draws a page in WebKit at one CSS pixel per image pixel.
final class Shooter: NSObject, WKNavigationDelegate {
    let view: WKWebView
    let window: NSWindow
    var done: ((CGImage?) -> Void)?
    var size = CGSize.zero

    override init() {
        view = WKWebView(frame: CGRect(x: 0, y: 0, width: 100, height: 100))
        window = NSWindow(
            contentRect: CGRect(x: -20000, y: -20000, width: 100, height: 100),
            styleMask: [.borderless], backing: .buffered, defer: false)
        super.init()
        window.contentView = view
        window.orderBack(nil)
        view.navigationDelegate = self
    }

    func shoot(_ html: URL, width: Int, height: Int, then: @escaping (CGImage?) -> Void) {
        size = CGSize(width: width, height: height)
        window.setContentSize(size)
        view.frame = CGRect(origin: .zero, size: size)
        done = then
        view.loadFileURL(html, allowingReadAccessTo: html.deletingLastPathComponent())
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        // Give the image and its fonts time to be drawn.
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.0) {
            let config = WKSnapshotConfiguration()
            config.rect = CGRect(origin: .zero, size: self.size)
            config.afterScreenUpdates = true
            webView.takeSnapshot(with: config) { image, _ in
                self.done?(image?.cgImage(forProposedRect: nil, context: nil, hints: nil))
            }
        }
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        done?(nil)
    }
}

let args = CommandLine.arguments
guard args.count >= 3 else {
    FileHandle.standardError.write("usage: svg-parity-compare DIR NAME...\n".data(using: .utf8)!)
    exit(2)
}
let dir = args[1]
var names = Array(args.dropFirst(2))

let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
let shooter = Shooter()

print("drawing                       webkit %      mean  chrome %      mean")

func report(_ name: String, _ ref: Bitmap, _ other: Bitmap?, _ suffix: String) -> String {
    guard let other else { return String(format: "%9@ %9@", "-" as NSString, "-" as NSString) }
    let (share, mean, diff) = compare(ref, other)
    diff.write("\(dir)/\(name).\(suffix).diff.png")
    return String(format: "%9.2f %9.2f", share * 100, mean)
}

func next() {
    guard !names.isEmpty else {
        exit(0)
    }
    let name = names.removeFirst()
    guard let refImage = load("\(dir)/\(name).png") else {
        print("\(name): no \(name).png")
        next()
        return
    }
    let w = refImage.width
    let h = refImage.height
    let ref = Bitmap(refImage, width: w, height: h)
    let chrome = load("\(dir)/\(name).chrome.png").map { Bitmap($0, width: w, height: h) }
    let html = URL(fileURLWithPath: "\(dir)/\(name).html")
    shooter.shoot(html, width: w, height: h) { image in
        let webkit = image.map { Bitmap($0, width: w, height: h) }
        webkit?.write("\(dir)/\(name).webkit.png")
        let line = (name as NSString).padding(toLength: 28, withPad: " ", startingAt: 0)
        print("\(line) \(report(name, ref, webkit, "webkit")) \(report(name, ref, chrome, "chrome"))")
        next()
    }
}

DispatchQueue.main.async { next() }
app.run()
