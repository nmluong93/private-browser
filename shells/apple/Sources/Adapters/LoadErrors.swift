import CoreBindings
import Foundation

/// The core's code for a WebKit load error. The message, which can hold the
/// host, is never passed on.
func loadErrorKind(_ error: NSError) -> LoadErrorKind {
    guard error.domain == NSURLErrorDomain else { return .other }
    switch error.code {
    case NSURLErrorNotConnectedToInternet, NSURLErrorDataNotAllowed,
        NSURLErrorInternationalRoamingOff:
        return .offline
    case NSURLErrorCannotFindHost, NSURLErrorDNSLookupFailed:
        return .hostNotFound
    case NSURLErrorCannotConnectToHost, NSURLErrorNetworkConnectionLost,
        NSURLErrorBadServerResponse:
        return .connectionFailed
    case NSURLErrorTimedOut:
        return .timedOut
    case NSURLErrorSecureConnectionFailed, NSURLErrorServerCertificateUntrusted,
        NSURLErrorServerCertificateHasBadDate, NSURLErrorServerCertificateHasUnknownRoot,
        NSURLErrorServerCertificateNotYetValid, NSURLErrorClientCertificateRejected,
        NSURLErrorClientCertificateRequired:
        return .insecureConnection
    default:
        return .other
    }
}

/// The load ended without a failure: it was stopped, replaced by another
/// one, or became a download.
func isInterruption(_ error: NSError) -> Bool {
    (error.domain == NSURLErrorDomain && error.code == NSURLErrorCancelled)
        // WebKitErrorFrameLoadInterruptedByPolicyChange
        || (error.domain == "WebKitErrorDomain" && error.code == 102)
}
