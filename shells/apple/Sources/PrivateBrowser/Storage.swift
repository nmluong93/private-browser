import CoreBindings
import Foundation

/// The encrypted files: history and bookmarks, the session and the settings.
/// Everything runs in order on one background queue, so nothing recorded
/// before a Burn can be written after it (ADR 0020).
final class Storage: @unchecked Sendable {
    struct Saved {
        let settings: Data?
        let session: Data?
        let burnPending: Bool
    }

    private let folder: URL
    private let secrets: SecureStoreAdapter
    private let platform: PlatformAdapter
    private let queue = DispatchQueue(label: "storage", qos: .userInitiated)
    private var sealer: FileSealer?

    private let lock = NSLock()
    private var opened: BrowserData?
    /// Nil until opened, or when history could not be opened.
    var data: BrowserData? { lock.withLock { opened } }

    init(folder: URL, secrets: SecureStoreAdapter, platform: PlatformAdapter) {
        self.folder = folder
        self.secrets = secrets
        self.platform = platform
    }

    func open() async throws -> Saved {
        try await run { [self] in
            try FileManager.default.createDirectory(
                at: folder, withIntermediateDirectories: true,
                attributes: [.posixPermissions: 0o700]
            )
            Self.keepOutOfBackups(folder)

            sealer = try FileSealer.open(secrets: secrets, platform: platform)
            let data = try? BrowserData.open(
                path: folder.appendingPathComponent("data.db").path, secrets: secrets,
                platform: platform
            )
            lock.withLock { opened = data }
            return Saved(
                settings: read(.settings),
                session: read(.session),
                // Burning twice is safe; restoring a burned session is not.
                burnPending: (try? data?.burnPending()) ?? true
            )
        }
    }

    /// Burned data must not live on in a backup. Makes the folder if needed.
    static func keepOutOfBackups(_ folder: URL) {
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var place = folder
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? place.setResourceValues(values)
    }

    /// The folders WebKit writes to in the app's own container. Outside a
    /// sandbox they belong to every app, so they are left alone.
    static func keepWebsiteDataOutOfBackups() {
        guard ProcessInfo.processInfo.environment["APP_SANDBOX_CONTAINER_ID"] != nil,
            let library = FileManager.default.urls(for: .libraryDirectory, in: .userDomainMask).first
        else { return }
        for name in ["WebKit", "Cookies", "HTTPStorages"] {
            keepOutOfBackups(library.appendingPathComponent(name))
        }
    }

    // Queued before these return, so in the order of the calls.
    func saveSoon(_ kind: SealedFileKind, _ bytes: Data) {
        queue.async { [self] in try? write(kind, bytes) }
    }

    func recordSoon(_ visits: [HistoryUpdateInfo]) {
        queue.async { [self] in _ = try? data?.record(updates: visits) }
    }

    func save(_ kind: SealedFileKind, _ bytes: Data) async throws {
        try await run { [self] in try write(kind, bytes) }
    }

    /// Run `body` on the storage queue; nil if history is unavailable.
    func withData<T>(_ body: @escaping (BrowserData) throws -> T) async throws -> T? {
        try await run { [self] in try data.map(body) }
    }

    /// Finish a Burn after the core and the engine did their part. The mark
    /// goes only when every step worked; otherwise the next launch retries.
    func finishBurn(settings: Data, engineCleared: Bool) async -> Bool {
        let done = try? await run { [self] in
            // Each step runs even when another failed: erase all that can be.
            let session = file(.session)
            try? FileManager.default.removeItem(at: session)
            let sessionGone = !FileManager.default.fileExists(atPath: session.path)
            let historyGone = data != nil && (try? data?.clearHistory()) != nil
            let saved = (try? write(.settings, settings)) != nil
            guard engineCleared, sessionGone, historyGone, saved else { return false }
            return (try? data?.finishBurn()) != nil
        }
        return done ?? false
    }

    private func run<T>(_ body: @escaping () throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { next in
            queue.async { next.resume(with: Result(catching: body)) }
        }
    }

    private func read(_ kind: SealedFileKind) -> Data? {
        // A changed or foreign file counts as missing.
        guard let sealed = try? Data(contentsOf: file(kind)) else { return nil }
        return try? sealer?.unseal(kind: kind, file: sealed)
    }

    private func write(_ kind: SealedFileKind, _ bytes: Data) throws {
        guard let sealer else { throw CocoaError(.fileWriteUnknown) }
        try sealer.seal(kind: kind, plain: bytes).write(to: file(kind), options: .atomic)
    }

    private func file(_ kind: SealedFileKind) -> URL {
        folder.appendingPathComponent(kind == .session ? "session.bin" : "settings.bin")
    }
}
