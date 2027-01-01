// Takes a see-through picture of a page at twice its size, without showing it:
//   swift design/snap.swift <address> <out.png> <width> <height> [script to run first]
import WebKit

let a = CommandLine.arguments, (w, h) = (Double(a[3])!, Double(a[4])!)
final class Page: NSObject, WKNavigationDelegate {
    func webView(_ view: WKWebView, didFinish _: WKNavigation!) {
        Task { @MainActor in
            try? await Task.sleep(for: .seconds(2.6)) // the app window plays a short opening
            // nothing moves on a page that nobody sees
            let still = "document.head.insertAdjacentHTML('beforeend','<style>*,*::before,*::after{transition:none!important}</style>');1"
            _ = try? await view.evaluateJavaScript(still)
            if a.count > 5 { _ = try? await view.evaluateJavaScript(a[5] + ";1") }
            try? await Task.sleep(for: .seconds(1))
            let shot = WKSnapshotConfiguration()
            shot.afterScreenUpdates = true
            let image = try! await view.takeSnapshot(configuration: shot)
            let whole = NSBitmapImageRep(
                bitmapDataPlanes: nil, pixelsWide: Int(w * 2), pixelsHigh: Int(h * 2), bitsPerSample: 8, samplesPerPixel: 4,
                hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
            NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: whole)
            image.draw(in: NSRect(x: 0, y: 0, width: w * 2, height: h * 2))
            try! whole.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: a[2]))
            exit(0)
        }
    }
}
let page = Page(), view = WKWebView(frame: NSRect(x: 0, y: 0, width: w * 2, height: h * 2))
view.setValue(false, forKey: "drawsBackground")
view.pageZoom = 2
view.navigationDelegate = page
NSApplication.shared.setActivationPolicy(.prohibited)
view.load(URLRequest(url: URL(string: a[1])!))
NSApplication.shared.run()
