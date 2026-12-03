import Cocoa
import ApplicationServices
import CoreGraphics

// MARK: - PasteResult

enum PasteResult: Equatable {
    case pasted
    case copiedToClipboard
    case cancelled
    case clipboardError(String)
}

// MARK: - TextPaster

/// Pastes transcribed text into the focused text field by simulating Cmd+V.
/// Saves and restores the clipboard around the paste operation to avoid clobbering user data.
/// Requires Accessibility permission for CGEvent posting.
/// Includes clipboard safety: confirmation for large content, auto-clear timeout.
@MainActor
final class TextPaster {

    struct PasteSession {
        let targetApplication: PasteTargetApplication?
        let originalClipboard: String?
        let timestamp: Date
        let textLength: Int
    }

    var onPaste: ((PasteSession) -> Void)?
    var onPasteStart: (() -> Void)?
    var onPasteEnd: (() -> Void)?

    // MARK: - Configuration

    /// Maximum text length before prompting for confirmation (characters).
    static let confirmationThreshold: Int = 10_000

    /// Auto-clear clipboard after this delay (seconds).
    static let clipboardAutoClearDelay: TimeInterval = 60.0

    /// Delay after writing text to clipboard before simulating Cmd+V.
    static let preKeystrokeDelay: TimeInterval = 0.05

    /// Delay after simulating Cmd+V before restoring the original clipboard.
    static let postKeystrokeDelay: TimeInterval = 0.1

    // MARK: - Virtual Key Codes

    private static let vKeyCode: CGKeyCode = 0x09
    private static let commandKey: CGKeyCode = 0x37

    // MARK: - Paste Target

    struct PasteTargetApplication: Codable, Equatable, Identifiable {
        let bundleIdentifier: String
        let displayName: String

        var id: String { bundleIdentifier }
    }

    // MARK: - Auto-clear Timer

    private var clipboardRestoreTimer: Timer?
    private var pendingClipboard: (changeCount: Int, text: String)?

    // MARK: - Public API

    /// Paste the given text into the currently focused text field.
    /// Returns the result of the paste operation.
    /// For large text (> confirmationThreshold), copies to clipboard only and requires user confirmation.
    func paste(
        _ text: String,
        delay: TimeInterval? = nil,
        requireConfirmationForLargeText: Bool = true,
        expectedTargetPID: pid_t? = nil
    ) async -> PasteResult {
        let text = TranscriptTextPolicy.sanitize(text)
        guard !text.isEmpty else { return .cancelled }

        let currentPID = NSWorkspace.shared.frontmostApplication?.processIdentifier
        guard SensitiveTargetPolicy.focusStillMatches(recordedPID: expectedTargetPID, currentPID: currentPID) else {
            return .cancelled
        }
        if focusedElementIsSecure() {
            return .cancelled
        }

        guard let targetApp = frontmostApplication() else {
            return .copiedToClipboard
        }

        // Check if confirmation needed for large text
        if requireConfirmationForLargeText && text.count > Self.confirmationThreshold {
            pendingClipboard = (writeConcealed(text), text)
            scheduleClipboardAutoClear()
            
            let session = PasteSession(
                targetApplication: targetApp,
                originalClipboard: nil,
                timestamp: Date(),
                textLength: text.count
            )
            onPaste?(session)
            
            return .copiedToClipboard
        }

        if insertViaAccessibility(text) {
            let session = PasteSession(
                targetApplication: targetApp,
                originalClipboard: NSPasteboard.general.string(forType: .string),
                timestamp: Date(),
                textLength: text.count
            )
            onPaste?(session)
            onPasteEnd?()
            return .pasted
        }

        // Save current clipboard
        let originalClipboard = ClipboardState.save()

        // One pasteboard item, marked concealed so clipboard managers skip it.
        let writtenChangeCount = writeConcealed(text)

        onPasteStart?()

        // Wait a bit for clipboard to settle
        try? await Task.sleep(nanoseconds: UInt64((delay ?? Self.preKeystrokeDelay) * 1_000_000_000))

        // Simulate Cmd+V
        simulatePaste()

        // Restore clipboard after delay unless the user copied something else meanwhile
        try? await Task.sleep(nanoseconds: UInt64(Self.postKeystrokeDelay * 1_000_000_000))
        ClipboardState.restore(originalClipboard, expectedChangeCount: writtenChangeCount)

        let session = PasteSession(
            targetApplication: targetApp,
            originalClipboard: originalClipboard.stringValue,
            timestamp: Date(),
            textLength: text.count
        )
        onPaste?(session)
        onPasteEnd?()

        return .pasted
    }

    /// Explicitly confirm and paste large text that was previously copied to clipboard.
    func confirmAndPasteLargeText() async -> PasteResult {
        let pasteboard = NSPasteboard.general
        guard let pending = pendingClipboard,
              pasteboard.changeCount == pending.changeCount,
              pasteboard.string(forType: .string) == pending.text else {
            return .cancelled
        }
        if focusedElementIsSecure() {
            return .cancelled
        }

        onPasteStart?()
        try? await Task.sleep(nanoseconds: UInt64(Self.preKeystrokeDelay * 1_000_000_000))
        simulatePaste()
        try? await Task.sleep(nanoseconds: UInt64(Self.postKeystrokeDelay * 1_000_000_000))

        pasteboard.clearContents()
        pendingClipboard = nil
        cancelClipboardAutoClear()

        onPasteEnd?()
        return .pasted
    }

    /// Cancel pending large-text paste and clear clipboard.
    func cancelLargeTextPaste() {
        clearClipboardIfOurs()
        pendingClipboard = nil
        cancelClipboardAutoClear()
    }

    // MARK: - Private

    private func frontmostApplication() -> PasteTargetApplication? {
        guard let app = NSWorkspace.shared.frontmostApplication else {
            return nil
        }
        return PasteTargetApplication(
            bundleIdentifier: app.bundleIdentifier ?? "",
            displayName: app.localizedName ?? "Unknown"
        )
    }

    /// Inserts into the focused text element when Accessibility allows it.
    /// Returns false so the caller can fall back to a clipboard paste.
    private func insertViaAccessibility(_ text: String) -> Bool {
        guard AXIsProcessTrusted() else { return false }

        let system = AXUIElementCreateSystemWide()
        var focusedRef: CFTypeRef?
        guard AXUIElementCopyAttributeValue(system, kAXFocusedUIElementAttribute as CFString, &focusedRef) == .success,
              let focusedRef else {
            return false
        }

        let element = focusedRef as! AXUIElement
        let selectedText = kAXSelectedTextAttribute as CFString
        var settable = DarwinBoolean(false)
        guard AXUIElementIsAttributeSettable(element, selectedText, &settable) == .success,
              settable.boolValue else {
            return false
        }
        return AXUIElementSetAttributeValue(element, selectedText, text as CFString) == .success
    }

    /// Writes the transcript as a single concealed pasteboard item and returns the change count.
    private func writeConcealed(_ text: String) -> Int {
        let item = NSPasteboardItem()
        item.setString(text, forType: .string)
        for marker in ["org.nspasteboard.TransientType", "org.nspasteboard.ConcealedType", "org.nspasteboard.AutoGeneratedType"] {
            item.setString("", forType: NSPasteboard.PasteboardType(marker))
        }
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.writeObjects([item])
        return pasteboard.changeCount
    }

    /// Password fields use the secure-text role or subrole. Refusing them here
    /// also blocks the clipboard fallback, which would otherwise type Cmd+V.
    /// Fails closed if Accessibility trust is missing or the focused element
    /// role cannot be read.
    private func focusedElementIsSecure() -> Bool {
        guard AXIsProcessTrusted() else { return true }
        let system = AXUIElementCreateSystemWide()
        var focusedRef: CFTypeRef?
        guard AXUIElementCopyAttributeValue(system, kAXFocusedUIElementAttribute as CFString, &focusedRef) == .success,
              let focusedRef else {
            return true
        }
        let element = focusedRef as! AXUIElement
        let role = copyAXString(element, attribute: kAXRoleAttribute)
        let subrole = copyAXString(element, attribute: kAXSubroleAttribute)
        guard role != nil || subrole != nil else { return true }
        return SensitiveTargetPolicy.isSecureField(role: role, subrole: subrole)
    }

    private func copyAXString(_ element: AXUIElement, attribute: String) -> String? {
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, attribute as CFString, &value) == .success else {
            return nil
        }
        return value as? String
    }

    private func simulatePaste() {
        // Press Command
        let cmdDown = CGEvent(keyboardEventSource: nil, virtualKey: Self.commandKey, keyDown: true)
        cmdDown?.flags = .maskCommand
        cmdDown?.post(tap: .cghidEventTap)

        // Press V
        let vDown = CGEvent(keyboardEventSource: nil, virtualKey: Self.vKeyCode, keyDown: true)
        vDown?.post(tap: .cghidEventTap)

        // Release V
        let vUp = CGEvent(keyboardEventSource: nil, virtualKey: Self.vKeyCode, keyDown: false)
        vUp?.post(tap: .cghidEventTap)

        // Release Command
        let cmdUp = CGEvent(keyboardEventSource: nil, virtualKey: Self.commandKey, keyDown: false)
        cmdUp?.flags = []
        cmdUp?.post(tap: .cghidEventTap)
    }

    private func scheduleClipboardAutoClear() {
        cancelClipboardAutoClear()
        clipboardRestoreTimer = Timer.scheduledTimer(withTimeInterval: Self.clipboardAutoClearDelay, repeats: false) { [weak self] _ in
            self?.clearClipboardIfOurs()
        }
    }

    private func cancelClipboardAutoClear() {
        clipboardRestoreTimer?.invalidate()
        clipboardRestoreTimer = nil
    }

    private func clearClipboardIfOurs() {
        guard let pending = pendingClipboard else { return }
        let pasteboard = NSPasteboard.general
        guard pasteboard.changeCount == pending.changeCount,
              pasteboard.string(forType: .string) == pending.text else {
            return
        }
        pasteboard.clearContents()
        pendingClipboard = nil
    }
}

// MARK: - ClipboardState

struct ClipboardState {
    let items: [[(NSPasteboard.PasteboardType, Data)]]
    let changeCount: Int
    var stringValue: String? {
        items.first?.first { $0.0 == .string }.flatMap { String(data: $0.1, encoding: .utf8) }
    }

    static func save() -> ClipboardState {
        let pb = NSPasteboard.general
        let pasteboardItems = pb.pasteboardItems ?? []
        let items: [[(NSPasteboard.PasteboardType, Data)]] = pasteboardItems.compactMap { pbItem in
            let representations: [(NSPasteboard.PasteboardType, Data)] = pbItem.types.compactMap { type in
                guard let data = pbItem.data(forType: type) else { return nil }
                return (type, data)
            }
            return representations.isEmpty ? nil : representations
        }

        return ClipboardState(items: items, changeCount: pb.changeCount)
    }

    static func restore(_ state: ClipboardState?, expectedChangeCount: Int? = nil) {
        guard let state else { return }
        let pb = NSPasteboard.general
        if let expectedChangeCount, pb.changeCount != expectedChangeCount {
            return
        }
        pb.clearContents()
        guard !state.items.isEmpty else { return }

        let restoredItems: [NSPasteboardItem] = state.items.map { representations in
            let item = NSPasteboardItem()
            for (type, data) in representations {
                item.setData(data, forType: type)
            }
            return item
        }
        pb.writeObjects(restoredItems)
    }
}
