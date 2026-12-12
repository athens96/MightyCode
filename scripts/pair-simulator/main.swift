import SwiftUI
import WebKit

@main
struct Fixture: App {
    var body: some Scene {
        WindowGroup { Screen() }
    }
}

struct Screen: UIViewRepresentable {
    final class Ready: NSObject, WKScriptMessageHandler {
        func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
            guard message.frameInfo.isMainFrame, message.body as? String == "pair" else { return }
            let file = URL.documentsDirectory.appending(path: "pair-ready")
            try? Data("pair".utf8).write(to: file, options: .atomic)
        }
    }

    func makeUIView(context: Context) -> WKWebView {
        let config = WKWebViewConfiguration()
        config.userContentController.add(Ready(), name: "ready")
        config.websiteDataStore = .nonPersistent()
        let web = WKWebView(frame: .zero, configuration: config)
        let url = Bundle.main.url(forResource: "index", withExtension: "html")!
        web.loadFileURL(url, allowingReadAccessTo: url.deletingLastPathComponent())
        return web
    }

    func updateUIView(_ web: WKWebView, context: Context) {}
}
