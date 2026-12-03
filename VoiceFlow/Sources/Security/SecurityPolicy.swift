import Foundation

/// Rules for text that dictation is about to store or inject into another app.
enum TranscriptTextPolicy {
    /// A spoken take should not be able to flood a text field.
    static let maximumCharacters = 20_000

    /// Drops characters that do not belong in dictated text: terminal controls,
    /// zero-width characters, and bidirectional overrides that can disguise what
    /// will be pasted.
    static func sanitize(_ text: String) -> String {
        let kept = text.unicodeScalars.filter { scalar in
            if scalar.value == 0x09 || scalar.value == 0x0A || scalar.value == 0x0D {
                return true
            }
            if scalar.value < 0x20 || scalar.value == 0x7F || (0x80...0x9F).contains(scalar.value) {
                return false
            }
            switch scalar.value {
            case 0x200B, 0x200C, 0x200D, 0xFEFF:
                return false
            case 0x2028, 0x2029:
                return false
            case 0x202A...0x202E, 0x2066...0x2069:
                return false
            default:
                return true
            }
        }
        var cleaned = String(String.UnicodeScalarView(kept))
        if cleaned.count > maximumCharacters {
            let end = cleaned.index(cleaned.startIndex, offsetBy: maximumCharacters)
            cleaned = String(cleaned[..<end])
        }
        return cleaned.trimmingCharacters(in: .whitespacesAndNewlines)
    }
}

/// Where an automatic paste is allowed to land.
enum SensitiveTargetPolicy {
    static func isSecureField(role: String?, subrole: String?) -> Bool {
        role == "AXSecureTextField" || subrole == "AXSecureTextField"
    }

    /// A take is pasted into the app that was focused when recording started.
    /// A missing current pid fails closed once a target was captured. A missing
    /// captured pid stays open so a workspace lookup failure does not block dictation.
    static func focusStillMatches(recordedPID: pid_t?, currentPID: pid_t?) -> Bool {
        guard let recordedPID else { return true }
        guard let currentPID else { return false }
        return recordedPID == currentPID
    }
}

/// Hosts VoiceFlow is willing to contact on its own.
enum OutboundPolicy {
    /// The catalog URL must already be HTTPS on huggingface.co. Redirects may
    /// continue to Hugging Face's own download hosts, and nowhere else.
    static func isTrustedModelURL(_ url: URL) -> Bool {
        guard url.scheme?.lowercased() == "https" else { return false }
        guard url.user == nil, url.password == nil else { return false }
        return url.host?.lowercased() == "huggingface.co"
    }

    static func allowsModelRedirect(to url: URL) -> Bool {
        guard url.scheme?.lowercased() == "https" else { return false }
        guard url.user == nil, url.password == nil else { return false }
        guard let host = url.host?.lowercased(), !host.isEmpty else { return false }
        return host == "huggingface.co"
            || host.hasSuffix(".huggingface.co")
            || host.hasSuffix(".hf.co")
    }

    /// Local model cleanup may talk to Ollama on this machine only.
    /// An empty or missing value uses the localhost default. Anything else
    /// that is not loopback is refused so a transcript is not posted out.
    static func loopbackServiceURL(raw: String?, fallback: String = "http://127.0.0.1:11434") -> URL? {
        let candidate = raw?.trimmingCharacters(in: .whitespacesAndNewlines)
        let value = (candidate?.isEmpty == false ? candidate! : fallback)
        guard let url = URL(string: value),
              let scheme = url.scheme?.lowercased(),
              scheme == "http" || scheme == "https",
              url.user == nil,
              url.password == nil,
              let host = url.host?.lowercased() else {
            return nil
        }
        switch host {
        case "localhost", "127.0.0.1", "::1":
            break
        default:
            return nil
        }
        if let port = url.port, !(1...65535).contains(port) {
            return nil
        }
        let path = url.path
        guard path.isEmpty || path == "/" else { return nil }
        guard url.query == nil, url.fragment == nil else { return nil }
        return url
    }
}
