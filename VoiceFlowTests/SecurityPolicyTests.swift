import Foundation
import XCTest
@testable import VoiceFlow

final class SecurityPolicyTests: XCTestCase {
    func testSanitizeStripsDisguisingCharacters() {
        let raw = "hello\u{202E}olleh\u{200B} \u{0007}world"
        XCTAssertEqual(TranscriptTextPolicy.sanitize(raw), "helloolleh world")
    }

    func testSanitizeStripsC1ControlsAndLineSeparators() {
        let raw = "line1\u{0085}\u{009B}line2\u{2028}line3\u{2029}end"
        XCTAssertEqual(TranscriptTextPolicy.sanitize(raw), "line1line2line3end")
    }

    func testSanitizeKeepsSpokenPunctuationAndNewlines() {
        let raw = "Ship it.\nYes, today."
        XCTAssertEqual(TranscriptTextPolicy.sanitize(raw), raw)
    }

    func testSanitizeCapsLength() {
        let raw = String(repeating: "a", count: TranscriptTextPolicy.maximumCharacters + 40)
        XCTAssertEqual(TranscriptTextPolicy.sanitize(raw).count, TranscriptTextPolicy.maximumCharacters)
    }

    func testSecureFieldRolesAreBlocked() {
        XCTAssertTrue(SensitiveTargetPolicy.isSecureField(role: "AXSecureTextField", subrole: nil))
        XCTAssertTrue(SensitiveTargetPolicy.isSecureField(role: "AXTextField", subrole: "AXSecureTextField"))
        XCTAssertFalse(SensitiveTargetPolicy.isSecureField(role: "AXTextArea", subrole: nil))
    }

    func testFocusChangeBlocksPaste() {
        XCTAssertFalse(SensitiveTargetPolicy.focusStillMatches(recordedPID: 10, currentPID: 11))
        XCTAssertFalse(SensitiveTargetPolicy.focusStillMatches(recordedPID: 10, currentPID: nil))
        XCTAssertTrue(SensitiveTargetPolicy.focusStillMatches(recordedPID: 10, currentPID: 10))
        XCTAssertTrue(SensitiveTargetPolicy.focusStillMatches(recordedPID: nil, currentPID: 10))
    }

    func testModelDownloadsStayOnHuggingFace() {
        XCTAssertTrue(OutboundPolicy.isTrustedModelURL(URL(string: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.en.bin")!))
        XCTAssertFalse(OutboundPolicy.isTrustedModelURL(URL(string: "http://huggingface.co/model.bin")!))
        XCTAssertFalse(OutboundPolicy.isTrustedModelURL(URL(string: "https://user:pass@huggingface.co/model.bin")!))
        XCTAssertFalse(OutboundPolicy.isTrustedModelURL(URL(string: "https://evil.example/model.bin")!))
        XCTAssertTrue(OutboundPolicy.allowsModelRedirect(to: URL(string: "https://cdn-lfs.huggingface.co/repos/ab/cd")!))
        XCTAssertTrue(OutboundPolicy.allowsModelRedirect(to: URL(string: "https://cas-bridge.xethub.hf.co/file")!))
        XCTAssertFalse(OutboundPolicy.allowsModelRedirect(to: URL(string: "https://huggingface.co.evil.example/file")!))
        XCTAssertFalse(OutboundPolicy.allowsModelRedirect(to: URL(string: "http://cdn-lfs.huggingface.co/file")!))
    }

    func testCleanupHostMustBeLoopback() {
        XCTAssertEqual(
            OutboundPolicy.loopbackServiceURL(raw: nil)?.absoluteString,
            "http://127.0.0.1:11434"
        )
        XCTAssertNotNil(OutboundPolicy.loopbackServiceURL(raw: "http://localhost:11434"))
        XCTAssertNotNil(OutboundPolicy.loopbackServiceURL(raw: "http://[::1]:11434"))
        XCTAssertNil(OutboundPolicy.loopbackServiceURL(raw: "http://ollama.example:11434"))
        XCTAssertNil(OutboundPolicy.loopbackServiceURL(raw: "http://127.0.0.1:11434/proxy"))
        XCTAssertNil(OutboundPolicy.loopbackServiceURL(raw: "http://user:pass@127.0.0.1:11434"))
    }

    @MainActor
    func testHistoryMovesOutOfUserDefaultsIntoAPrivateFile() throws {
        let suiteName = "VoiceFlowSecurityTests.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defaults.removePersistentDomain(forName: suiteName)
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let existing = [TranscriptionEntry(text: "secret take", date: Date(timeIntervalSince1970: 10), duration: 1.5)]
        defaults.set(try JSONEncoder().encode(existing), forKey: AppState.historyStorageKey)

        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("voiceflow-security-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: directory) }

        let state = AppState(defaults: defaults, historyDirectory: directory)
        XCTAssertEqual(state.transcriptionHistory.map(\.text), ["secret take"])
        XCTAssertNil(defaults.data(forKey: AppState.historyStorageKey))

        let file = directory.appendingPathComponent("transcripts.json")
        let mode = try FileManager.default.attributesOfItem(atPath: file.path)[.posixPermissions] as? NSNumber
        XCTAssertEqual((mode?.uint16Value ?? 0) & 0o777, 0o600)

        state.finishTranscription(text: "second take", duration: 2, saveHistory: true)
        let reloaded = AppState(defaults: defaults, historyDirectory: directory)
        XCTAssertEqual(reloaded.transcriptionHistory.map(\.text), ["second take", "secret take"])
        XCTAssertNil(defaults.data(forKey: AppState.historyStorageKey))

        reloaded.clearHistory()
        XCTAssertFalse(FileManager.default.fileExists(atPath: file.path))
    }

    @MainActor
    func testMeetingExporterSanitizesFilenameAndAvoidsOverwrites() throws {
        let transcript = MeetingTranscript(meetingName: "../../..:secret\u{0007}meeting")
        let filename = MeetingExporter.shared.exportFilename(for: transcript, format: .markdown)
        XCTAssertFalse(filename.contains(".."))
        XCTAssertFalse(filename.contains("/"))
        XCTAssertFalse(filename.contains(":"))
        XCTAssertFalse(filename.contains("\u{0007}"))
        XCTAssertTrue(filename.hasSuffix(".md"))

        XCTAssertEqual(MeetingExporter.sanitizeFilenameComponent("..."), "meeting")

        let tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("voiceflow-export-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let first = MeetingExporter.uniqueDestinationURL(in: tempDir, filename: "notes.md")
        XCTAssertEqual(first.lastPathComponent, "notes.md")
        try Data("one".utf8).write(to: first)

        let second = MeetingExporter.uniqueDestinationURL(in: tempDir, filename: "notes.md")
        XCTAssertEqual(second.lastPathComponent, "notes-1.md")
    }
}
