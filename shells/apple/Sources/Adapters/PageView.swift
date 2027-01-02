import AppKit
import WebKit

/// The web view of one tab.
final class PageView: WKWebView {
    /// Items that would leave the browser (a search in Safari) or skip its
    /// own way of downloading.
    private static let hidden: Set<String> = [
        "WKMenuItemIdentifierSearchWeb",
        "WKMenuItemIdentifierDownloadLinkedFile",
        "WKMenuItemIdentifierDownloadImage",
        "WKMenuItemIdentifierDownloadMedia",
    ]

    override func willOpenMenu(_ menu: NSMenu, with event: NSEvent) {
        for item in menu.items {
            guard let name = item.identifier?.rawValue else { continue }
            if Self.hidden.contains(name) {
                item.isHidden = true
            } else if name == "WKMenuItemIdentifierOpenLinkInNewWindow" {
                item.title = String(localized: "Open Link in New Tab")
            } else if name == "WKMenuItemIdentifierOpenImageInNewWindow" {
                item.title = String(localized: "Open Image in New Tab")
            } else if name == "WKMenuItemIdentifierOpenMediaInNewWindow" {
                item.title = String(localized: "Open Video in New Tab")
            }
        }
        super.willOpenMenu(menu, with: event)
    }
}

/// The user agent's end, as Safari on this system sends it: pages treat a
/// bare web view as broken, and a name of our own would single users out.
func safariName(system: OperatingSystemVersion) -> String {
    let safari = system.majorVersion >= 26 ? system.majorVersion : system.majorVersion + 3
    let minor = system.majorVersion >= 26 ? 0 : 6
    return "Version/\(safari).\(minor) Safari/605.1.15"
}
