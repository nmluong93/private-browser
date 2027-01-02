import Foundation

/// A safe name for a downloaded file; the site's own words are not trusted.
public enum DownloadName {
    static let longest = 120

    public static func clean(_ suggested: String) -> String {
        let last = suggested.split(whereSeparator: { $0 == "/" || $0 == "\\" || $0 == ":" }).last
        let kept = String(last ?? "").filter {
            $0.isLetter || $0.isNumber || " ._-()".contains($0)
        }
        let trimmed = kept.trimmingCharacters(in: CharacterSet(charactersIn: " ."))
        // Keep the end: it holds the type.
        let name = String(trimmed.suffix(longest))
            .trimmingCharacters(in: CharacterSet(charactersIn: " ."))
        return name.isEmpty ? "download" : name
    }

    /// `name` in `folder`, numbered when a file of that name is there.
    public static func free(_ name: String, in folder: URL) -> URL {
        let plain = folder.appendingPathComponent(name)
        if !FileManager.default.fileExists(atPath: plain.path) { return plain }
        let stem = plain.deletingPathExtension().lastPathComponent
        let type = plain.pathExtension
        for n in 2... {
            let next = folder.appendingPathComponent(
                type.isEmpty ? "\(stem) \(n)" : "\(stem) \(n).\(type)"
            )
            if !FileManager.default.fileExists(atPath: next.path) { return next }
        }
        return plain
    }
}
