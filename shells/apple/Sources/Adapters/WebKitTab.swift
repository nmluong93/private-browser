import CoreBindings
import Foundation
import WebKit

/// One tab's web view and what WebKit does not tell about it.
@MainActor
final class WebKitTab {
    let id: UInt64
    let isPrivate: Bool
    let view: PageView
    /// Kept here because the web view only holds it weakly.
    var delegate: TabDelegate?

    /// The page really on screen: never a pending load.
    var pageUrl: URL?
    /// The page shown, or the one that failed to load.
    var url: String?
    /// The address the core asked for.
    var requestedUrl: String?
    /// The core asked for a load that WebKit has not started yet.
    var awaitingStart = false
    /// The core's own load, and the load WebKit reports about.
    var coreLoad: WKNavigation?
    var currentLoad: WKNavigation?
    /// A load has started but shows no page yet.
    var provisional = false
    /// This load was cancelled because another takes its place.
    var replaced = false
    /// The host the core last loaded over plain HTTP here.
    var httpHost: String?
    /// Hosts the user chose to open over plain HTTP here.
    var httpChosen: Set<String> = []
    var failed = false
    /// It failed because the app refused a dangerous site: the page behind
    /// the warning is still there.
    var refused = false
    /// The page's process died: WebKit has nothing to reload.
    var mustLoad = false
    var search: String?
    var desktop = false
    /// Dialogs the page has opened since it loaded.
    var dialogs = 0
    var dialogsMuted = false
    /// The page asked to open another app, and was not told yes.
    var appQuestion = false
    /// Pages shown so far.
    var commits = 0

    init(id: UInt64, isPrivate: Bool, configuration: WKWebViewConfiguration) {
        self.id = id
        self.isPrivate = isPrivate
        view = PageView(frame: .zero, configuration: configuration)
        view.allowsBackForwardNavigationGestures = true
        view.allowsMagnification = true
        // A preview would load a page the user did not open.
        view.allowsLinkPreview = false
    }

    /// A failed load leaves the last page behind the error page.
    var hidesPage: Bool {
        guard failed, !mustLoad, let pageUrl else { return false }
        return pageUrl.absoluteString != url
    }

    var canGoBack: Bool { hidesPage || view.canGoBack }
}
