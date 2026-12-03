import Foundation
import AppKit
import UniformTypeIdentifiers

// MARK: - ExportFormat

enum ExportFormat: String, CaseIterable, Identifiable {
    case markdown = "Markdown"
    case pdf = "PDF"
    case text = "Plain Text"
    case json = "JSON"

    var id: String { rawValue }

    var icon: String {
        switch self {
        case .markdown: return "doc.richtext"
        case .pdf: return "doc.fill"
        case .text: return "doc.text"
        case .json: return "curlybraces"
        }
    }
}

// MARK: - MeetingExporter

/// Exports meeting transcripts to various formats.
@MainActor
final class MeetingExporter: ObservableObject {
    static let shared = MeetingExporter()

    private init() {}

    // MARK: - Public API

    /// Export a meeting transcript to the specified format.
    func export(_ transcript: MeetingTranscript, format: ExportFormat) async throws -> URL {
        let filename = exportFilename(for: transcript, format: format)

        switch format {
        case .markdown:
            return try saveData(Data(transcript.formattedOutput.utf8), filename: filename)
        case .text:
            return try saveData(Data(extractPlainText(from: transcript).utf8), filename: filename)
        case .json:
            let data = try JSONEncoder().encode(transcript)
            return try saveData(data, filename: filename)
        case .pdf:
            let pdfData = renderPDFData(from: extractPlainText(from: transcript))
            return try saveData(pdfData, filename: filename)
        }
    }

    /// Share a meeting using the system share sheet.
    func share(_ transcript: MeetingTranscript, formats: [ExportFormat] = [.markdown, .pdf]) async {
        for format in formats {
            do {
                let url = try await export(transcript, format: format)
                showShareSheet(items: [url])
            } catch {
                print("[MeetingExporter] Failed to export \(format): \(error)")
            }
        }
    }

    // MARK: - Private

    func exportFilename(for transcript: MeetingTranscript, format: ExportFormat) -> String {
        let dateFormatter = DateFormatter()
        dateFormatter.dateFormat = "yyyy-MM-dd-HHmmss"
        let timestamp = dateFormatter.string(from: transcript.startDate)
        let sanitized = Self.sanitizeFilenameComponent(transcript.meetingName)
        return "\(timestamp)-\(sanitized).\(format.fileExtension)"
    }

    static func sanitizeFilenameComponent(_ raw: String) -> String {
        let withoutTraversal = raw.replacingOccurrences(of: "..", with: "-")
        let scalars = withoutTraversal.unicodeScalars.filter { !CharacterSet.controlCharacters.contains($0) }
        let noControl = String(String.UnicodeScalarView(scalars))
        let invalidChars = CharacterSet(charactersIn: "/\\:*?\"<>|")
        var cleaned = noControl.components(separatedBy: invalidChars).joined(separator: "-")
        cleaned = cleaned.trimmingCharacters(in: CharacterSet(charactersIn: ".- ").union(.whitespacesAndNewlines))
        return cleaned.isEmpty ? "meeting" : cleaned
    }

    static func uniqueDestinationURL(in directory: URL, filename: String, fileManager: FileManager = .default) -> URL {
        let candidate = directory.appendingPathComponent(filename)
        guard fileManager.fileExists(atPath: candidate.path) else {
            return candidate
        }
        let ext = candidate.pathExtension
        let stem = candidate.deletingPathExtension().lastPathComponent
        var index = 1
        while true {
            let nextName = ext.isEmpty ? "\(stem)-\(index)" : "\(stem)-\(index).\(ext)"
            let nextURL = directory.appendingPathComponent(nextName)
            if !fileManager.fileExists(atPath: nextURL.path) {
                return nextURL
            }
            index += 1
        }
    }

    private func saveData(_ data: Data, filename: String) throws -> URL {
        let downloads = FileManager.default.urls(for: .downloadsDirectory, in: .userDomainMask).first!
        let url = Self.uniqueDestinationURL(in: downloads, filename: filename)
        try data.write(to: url, options: .atomic)
        return url
    }

    private func extractPlainText(from transcript: MeetingTranscript) -> String {
        var text = "\(transcript.meetingName)\n"
        text += "\(transcript.startDate.formatted(date: .long, time: .shortened))\n\n"
        text += "---\n\n"

        for segment in transcript.segments {
            text += "[\(segment.formattedTimestamp)] \(segment.speaker.displayName): \(segment.text)\n"
        }

        if !transcript.notes.isEmpty {
            text += "\n---\n\nNotes:\n\(transcript.notes)\n"
        }

        if let summary = transcript.summary {
            text += "\n---\n\nAI Summary:\n\(summary)\n"
        }

        return text
    }

    private func renderPDFData(from text: String) -> Data {
        let textView = NSTextView(frame: NSRect(x: 0, y: 0, width: 540, height: 720))
        textView.string = text
        textView.font = NSFont.systemFont(ofSize: 12)
        textView.sizeToFit()
        return textView.dataWithPDF(inside: textView.bounds)
    }

    private func showShareSheet(items: [Any]) {
        guard let firstItem = items.first else { return }

        // Use NSSharingServicePicker for macOS
        if let sharingItem = firstItem as? URL {
            let picker = NSSharingServicePicker(items: [sharingItem])
            if let window = NSApp.keyWindow ?? NSApp.mainWindow {
                picker.show(relativeTo: .zero, of: window.contentView!, preferredEdge: .minY)
            }
        }
    }
}

extension ExportFormat {
    var fileExtension: String {
        switch self {
        case .markdown: return "md"
        case .pdf: return "pdf"
        case .text: return "txt"
        case .json: return "json"
        }
    }
}
