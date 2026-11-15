import Foundation

/// Private on-disk history for dictated text.
///
/// Transcripts are not stored in UserDefaults. That plist is easier to sync
/// and to read from backups. This file is mode 0600 and excluded from backup.
struct TranscriptHistoryStore {
    let fileURL: URL

    init(directory: URL? = nil) {
        let folder = directory ?? Self.defaultDirectory
        fileURL = folder.appendingPathComponent("transcripts.json")
    }

    static var defaultDirectory: URL {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("VoiceFlow", isDirectory: true)
            .appendingPathComponent("history", isDirectory: true)
    }

    /// `nil` when the file does not exist yet, so a caller can migrate an older store.
    /// An unreadable file returns an empty list and is not replaced from the old store.
    func load() -> [TranscriptionEntry]? {
        let fileManager = FileManager.default
        guard fileManager.fileExists(atPath: fileURL.path) else { return nil }
        guard let data = try? Data(contentsOf: fileURL),
              let entries = try? JSONDecoder().decode([TranscriptionEntry].self, from: data) else {
            return []
        }
        return entries
    }

    func save(_ entries: [TranscriptionEntry]) {
        let fileManager = FileManager.default
        let directory = fileURL.deletingLastPathComponent()
        do {
            try fileManager.createDirectory(
                at: directory,
                withIntermediateDirectories: true,
                attributes: [.posixPermissions: 0o700]
            )
            var directoryValues = URLResourceValues()
            directoryValues.isExcludedFromBackup = true
            var excludedDirectory = directory
            try? excludedDirectory.setResourceValues(directoryValues)

            let data = try JSONEncoder().encode(entries)
            let temporary = directory.appendingPathComponent(".transcripts-\(UUID().uuidString).tmp")
            fileManager.createFile(
                atPath: temporary.path,
                contents: data,
                attributes: [.posixPermissions: 0o600]
            )
            if fileManager.fileExists(atPath: fileURL.path) {
                try fileManager.removeItem(at: fileURL)
            }
            try fileManager.moveItem(at: temporary, to: fileURL)
            try fileManager.setAttributes([.posixPermissions: 0o600], ofItemAtPath: fileURL.path)
            var fileValues = URLResourceValues()
            fileValues.isExcludedFromBackup = true
            var excludedFile = fileURL
            try? excludedFile.setResourceValues(fileValues)
        } catch {
            // History is best-effort. A failed write must not block dictation.
        }
    }

    func destroy() {
        try? FileManager.default.removeItem(at: fileURL)
    }
}
