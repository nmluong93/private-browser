import CoreBindings
import Foundation
import Security

/// `SecureStore` on the user's Keychain. Values stay on this Mac: they are
/// never marked for iCloud Keychain.
public final class KeychainStore: SecureStoreAdapter {
    private let service: String

    public init(service: String) {
        self.service = service
    }

    private func query(_ name: String) -> [CFString: Any] {
        [
            kSecClass: kSecClassGenericPassword,
            kSecAttrService: service,
            kSecAttrAccount: name,
            kSecAttrSynchronizable: false,
        ]
    }

    public func get(name: String) throws -> Data? {
        var q = query(name)
        q[kSecReturnData] = true
        q[kSecMatchLimit] = kSecMatchLimitOne
        var found: CFTypeRef?
        let status = SecItemCopyMatching(q as CFDictionary, &found)
        if status == errSecItemNotFound { return nil }
        try check(status)
        return found as? Data
    }

    public func put(name: String, value: Data) throws {
        let change = [kSecValueData: value] as CFDictionary
        let status = SecItemUpdate(query(name) as CFDictionary, change)
        guard status == errSecItemNotFound else { return try check(status) }
        var q = query(name)
        q[kSecValueData] = value
        q[kSecAttrLabel] = "Private Browser"
        try check(SecItemAdd(q as CFDictionary, nil))
    }

    public func delete(name: String) throws {
        let status = SecItemDelete(query(name) as CFDictionary)
        if status != errSecItemNotFound { try check(status) }
    }

    private func check(_ status: OSStatus) throws {
        guard status == errSecSuccess else {
            throw AdapterError.Platform(reason: "keychain \(status)")
        }
    }
}
