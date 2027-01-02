import CoreBindings
import Foundation

/// Messages used from code. Views hold their own text; both are looked up
/// in the app's string tables, with English as the key.
enum Words {
    static var burnDone: String { String(localized: "Browsing data erased") }
    static var burnIncomplete: String {
        String(localized: "Some browsing data could not be erased. Burn again to finish.")
    }
    static var forgetDone: String { String(localized: "The site’s data and history are gone") }
    static var forgetFailed: String {
        String(localized: "The site could not be forgotten completely. Try again.")
    }
    static var bookmarkAdded: String { String(localized: "Bookmark added") }
    static var bookmarkRemoved: String { String(localized: "Bookmark removed") }
    static var failed: String { String(localized: "That did not work. Try again.") }
    static var downloading: String { String(localized: "Downloading") }
    static var downloaded: String { String(localized: "Saved in Downloads") }
    static var downloadFailed: String { String(localized: "The download failed. Try again.") }
    static var shieldsFailed: String {
        String(localized: "Ad blocking or site warnings could not start. Quit and reopen the app to try again.")
    }
    static var newTab: String { String(localized: "New tab") }

    static func message(for error: BrowserError) -> String {
        switch error {
        case .InvalidUrl, .DisallowedScheme:
            String(localized: "That is not an address this browser can open.")
        case .EmptyInput: String(localized: "Type an address or something to search for.")
        case .InputTooLong: String(localized: "That address is too long.")
        case .TooManyTabs:
            String(localized: "Too many tabs are open. Close some and try again.")
        case .PrivateTab: String(localized: "Not available in private tabs.")
        case .BurnIncomplete: burnIncomplete
        default: failed
        }
    }

    /// What went wrong and what to do about it.
    static func loadError(_ kind: LoadErrorKind) -> (title: String, advice: String) {
        let retry = String(localized: "The site may be busy or down. Try again in a moment.")
        switch kind {
        case .offline:
            return (
                String(localized: "You are offline"),
                String(localized: "Check your connection, then try again.")
            )
        case .hostNotFound:
            return (
                String(localized: "Site not found"),
                String(localized: "Check the address for typing mistakes.")
            )
        case .connectionFailed: return (String(localized: "The site did not respond"), retry)
        case .timedOut: return (String(localized: "The site took too long"), retry)
        case .insecureConnection:
            return (
                String(localized: "This connection is not safe"),
                String(localized: "The site could not prove who it is. Someone may be trying to read what you send, so the page was not opened.")
            )
        case .httpsUnavailable:
            return (
                String(localized: "No secure version of this site"),
                String(localized: "Without HTTPS, others on your network can see and change what you do on this site.")
            )
        case .dangerousSite:
            return (
                String(localized: "Dangerous site"),
                String(localized: "This site is known for scams or harmful software. It may try to steal your passwords or money, so it was not opened.")
            )
        case .other: return (String(localized: "The page could not be opened"), retry)
        }
    }

    static func asks(_ kind: PermissionKind, site: String) -> String {
        switch kind {
        case .camera: String(localized: "\(site) wants to use your camera.")
        case .microphone: String(localized: "\(site) wants to use your microphone.")
        case .location: String(localized: "\(site) wants to know your location.")
        case .notifications: String(localized: "\(site) wants to send you notifications.")
        }
    }
}
