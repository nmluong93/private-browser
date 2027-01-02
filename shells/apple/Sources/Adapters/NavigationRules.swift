import Foundation

/// What to do with a main-page load WebKit is about to start.
enum MainLoad: Equatable {
    /// Let the engine go on.
    case proceed
    /// Plain HTTP from a page: cancel and let the core decide.
    case askCore
    /// The site sent an HTTPS page to plain HTTP: report it.
    case httpsUnavailable
    /// An address for another app (phone, mail).
    case externalApp
    /// Never loaded.
    case refuse
}

/// Sort a main-page load. `httpAllowedHost` is the host the core last loaded
/// over plain HTTP in this tab, because the user chose to (ADR 0013).
func sortMainLoad(
    url: URL,
    fromCore: Bool,
    redirect: Bool,
    userGesture: Bool,
    httpsOnly: Bool,
    httpAllowedHost: String?
) -> MainLoad {
    switch url.scheme?.lowercased() {
    case "https", "blob":
        return .proceed
    case "about":
        return url.absoluteString == "about:blank" ? .proceed : .refuse
    case "http":
        if fromCore || !httpsOnly { return .proceed }
        if let allowed = httpAllowedHost, url.host()?.lowercased() == allowed { return .proceed }
        return redirect ? .httpsUnavailable : .askCore
    case "tel", "mailto", "sms", "facetime":
        return userGesture ? .externalApp : .refuse
    default:
        return .refuse
    }
}

/// Whether a frame inside a page may load `url`.
func frameMayLoad(_ url: URL) -> Bool {
    ["https", "http", "blob", "data", "about"].contains(url.scheme?.lowercased() ?? "")
}

/// Whether a page may save `url` as a file. Plain HTTP only where the user
/// already chose it.
func mayDownload(_ url: URL, httpsOnly: Bool, httpAllowedHost: String?) -> Bool {
    if url.scheme?.lowercased() == "data" { return true }
    return sortMainLoad(
        url: url, fromCore: false, redirect: false, userGesture: false, httpsOnly: httpsOnly,
        httpAllowedHost: httpAllowedHost
    ) == .proceed
}

/// Whether loading `url` only moves within `page`, to a `#` part of it.
func isSameDocument(_ url: URL, _ page: URL) -> Bool {
    func whole(_ u: URL) -> Substring { u.absoluteString.prefix { $0 != "#" } }
    return url.fragment != nil && whole(url) == whole(page)
}

func isWebAddress(_ url: URL) -> Bool {
    ["https", "http"].contains(url.scheme?.lowercased() ?? "")
}

/// Whether both addresses have the same scheme, host and port. A page can
/// only rewrite its own address within its origin.
func sameOrigin(_ a: URL, _ b: URL) -> Bool {
    a.scheme?.lowercased() == b.scheme?.lowercased()
        && a.host()?.lowercased() == b.host()?.lowercased()
        && a.port == b.port
}

/// Whether an origin as WebKit describes it, where port 0 is the scheme's
/// own, is the one of `page`.
func isOrigin(scheme: String, host: String, port: Int, of page: URL) -> Bool {
    let usual = ["https": 443, "http": 80]
    guard let pageScheme = page.scheme?.lowercased(), let pageHost = page.host()?.lowercased(),
        let pagePort = page.port ?? usual[pageScheme]
    else { return false }
    return scheme.lowercased() == pageScheme && host.lowercased() == pageHost
        && (port == 0 ? usual[pageScheme] : port) == pagePort
}

/// `http://site/x` as `https://site/x`.
func secureAddress(_ url: URL) -> String {
    "https:" + url.absoluteString.drop { $0 != ":" }.dropFirst()
}
