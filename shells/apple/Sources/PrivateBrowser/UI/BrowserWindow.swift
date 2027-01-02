import CoreBindings
import SwiftUI
import WebKit

struct BrowserWindow: View {
    @Environment(Browser.self) private var browser
    @Environment(\.accessibilityReduceMotion) private var still
    @State private var address = AddressModel()

    var body: some View {
        @Bindable var browser = browser
        let theme = browser.isPrivate ? Theme.privateTabs : Theme.normal
        VStack(spacing: 0) {
            TabStrip()
            ToolbarRow(address: address)
            progress(theme)
            HStack(spacing: 0) {
                VStack(spacing: 0) {
                    if browser.findOpen { FindBar() }
                    page
                }
                if let panel = browser.panel {
                    Divider()
                    SidePanel(kind: panel).frame(width: Space.panel)
                }
            }
            .overlay(alignment: .top) {
                if address.isOpen { SuggestionList(address: address) }
            }
        }
        .overlay(alignment: .bottom) { notice }
        .background(theme.bar)
        .tint(theme.accent)
        .environment(\.theme, theme)
        .preferredColorScheme(browser.isPrivate ? .dark : browser.theme.colorScheme)
        .ignoresSafeArea(edges: .top)
        .frame(minWidth: 640, minHeight: 420)
        .background(WindowReader { window in
            window.isRestorable = false
            browser.dialogs.window = window
        })
    }

    @ViewBuilder private var page: some View {
        if browser.startFailed {
            Message(
                symbol: "exclamationmark.triangle",
                title: String(localized: "The browser could not start"),
                detail: String(localized: "It keeps the key to your encrypted data in your Keychain. Quit, open the browser again, and choose Always Allow if macOS asks about the Keychain.")
            )
        } else if browser.core == nil {
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if let tab = browser.active, let error = browser.core?.errorPage(tab: tab.id) {
            ErrorPage(tab: tab, page: error)
        } else if let tab = browser.active, tab.url != nil || tab.loading,
            let view = browser.engine.view(tab.id)
        {
            WebArea(view: view)
        } else {
            StartPage()
        }
    }

    private func progress(_ theme: Theme) -> some View {
        let tab = browser.active
        return ZStack(alignment: .leading) {
            Divider()
            if let tab, tab.loading {
                ProgressView(value: Double(max(tab.progress, 5)), total: 100)
                    .progressViewStyle(.linear)
                    .tint(theme.accent)
                    .accessibilityLabel("Page loading")
            }
        }
        .frame(height: 3)
    }

    @ViewBuilder private var notice: some View {
        if let notice = browser.notice {
            Text(notice.text)
                .padding(.horizontal, Space.medium)
                .padding(.vertical, Space.small)
                .background(.regularMaterial, in: Capsule())
                .padding(Space.large)
                .transition(still ? .identity : .opacity)
                .task(id: notice.id) {
                    AccessibilityNotification.Announcement(notice.text).post()
                    try? await Task.sleep(for: .seconds(4))
                    if browser.notice == notice { browser.notice = nil }
                }
        }
    }
}

/// Shows one tab's web view. The views belong to the engine and move in and
/// out of this place.
struct WebArea: NSViewRepresentable {
    let view: WKWebView

    func makeNSView(context: Context) -> NSView { NSView() }

    func updateNSView(_ place: NSView, context: Context) {
        guard place.subviews.first !== view else { return }
        // A page in full screen has lent its view to another window.
        guard view.fullscreenState == .notInFullscreen else { return }
        place.subviews.forEach { $0.removeFromSuperview() }
        view.frame = place.bounds
        view.autoresizingMask = [.width, .height]
        place.addSubview(view)
        place.window?.makeFirstResponder(view)
    }
}

/// Hands over the window a view is in.
struct WindowReader: NSViewRepresentable {
    let found: (NSWindow) -> Void

    final class Reader: NSView {
        var found: ((NSWindow) -> Void)?
        override func viewDidMoveToWindow() {
            if let window { found?(window) }
        }
    }

    func makeNSView(context: Context) -> Reader {
        let view = Reader()
        view.found = found
        return view
    }

    func updateNSView(_ view: Reader, context: Context) {}
}
