import Foundation

/// The filter lists shipped in the app. The build downloads them at a fixed
/// revision and checks their hashes; the app's signature covers them here.
struct FilterLists {
    static let cookieBanners = "-cookies.txt"

    let folder: URL

    func load(cookieBanners: Bool) throws -> [String] {
        let files = try FileManager.default
            .contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)
            .filter { $0.pathExtension == "txt" }
            .filter { cookieBanners || !$0.lastPathComponent.hasSuffix(Self.cookieBanners) }
            .sorted { $0.lastPathComponent < $1.lastPathComponent }
        guard !files.isEmpty else { throw CocoaError(.fileNoSuchFile) }
        return try files.map { try String(contentsOf: $0, encoding: .utf8) }
    }
}
