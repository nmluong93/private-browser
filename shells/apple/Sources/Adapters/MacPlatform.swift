import CoreBindings
import Foundation
import Network
import Security

/// `PlatformPort` on Foundation and Security.
public final class MacPlatform: PlatformAdapter, @unchecked Sendable {
    private let folder: URL
    private let network = NWPathMonitor()

    public init(folder: URL) {
        self.folder = folder
        network.start(queue: DispatchQueue(label: "network-state"))
    }

    deinit { network.cancel() }

    public func dataDir() -> String { folder.path }

    public func isOnline() -> Bool { network.currentPath.status == .satisfied }

    public func nowUnixMs() -> UInt64 {
        UInt64(max(0, Date().timeIntervalSince1970 * 1000))
    }

    public func randomBytes(len: UInt32) throws -> Data {
        var bytes = Data(count: Int(len))
        let status = bytes.withUnsafeMutableBytes { buffer -> OSStatus in
            guard let start = buffer.baseAddress else { return errSecSuccess }
            return SecRandomCopyBytes(kSecRandomDefault, buffer.count, start)
        }
        guard status == errSecSuccess else {
            throw AdapterError.Platform(reason: "random \(status)")
        }
        return bytes
    }
}
