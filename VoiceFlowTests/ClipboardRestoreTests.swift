import AppKit
import XCTest
@testable import VoiceFlow

final class ClipboardRestoreTests: XCTestCase {
    func testRestorePutsThePreviousClipboardBack() {
        let pasteboard = NSPasteboard.general
        let original = ClipboardState.save()
        defer { ClipboardState.restore(original) }

        pasteboard.clearContents()
        pasteboard.setString("user-clipboard", forType: .string)
        let saved = ClipboardState.save()

        pasteboard.clearContents()
        pasteboard.setString("transcript that must not stick", forType: .string)
        ClipboardState.restore(saved)

        XCTAssertEqual(pasteboard.string(forType: .string), "user-clipboard")
    }

    func testRestorePreservesMultipleItemsAndRepresentations() {
        let pasteboard = NSPasteboard.general
        let original = ClipboardState.save()
        defer { ClipboardState.restore(original) }

        let item1 = NSPasteboardItem()
        item1.setString("first-item", forType: .string)
        item1.setData(Data("{\"a\":1}".utf8), forType: NSPasteboard.PasteboardType("public.json"))

        let item2 = NSPasteboardItem()
        item2.setString("second-item", forType: .string)

        pasteboard.clearContents()
        pasteboard.writeObjects([item1, item2])
        let saved = ClipboardState.save()

        pasteboard.clearContents()
        pasteboard.setString("temporary-transcript", forType: .string)
        ClipboardState.restore(saved)

        let restoredItems = pasteboard.pasteboardItems ?? []
        XCTAssertEqual(restoredItems.count, 2)
        XCTAssertEqual(restoredItems.first?.string(forType: .string), "first-item")
        XCTAssertEqual(
            restoredItems.first?.data(forType: NSPasteboard.PasteboardType("public.json")),
            Data("{\"a\":1}".utf8)
        )
        XCTAssertEqual(restoredItems.last?.string(forType: .string), "second-item")
    }

    func testRestoreSkipsWhenPasteboardChangedSinceWrite() {
        let pasteboard = NSPasteboard.general
        let original = ClipboardState.save()
        defer { ClipboardState.restore(original) }

        pasteboard.clearContents()
        pasteboard.setString("user-before", forType: .string)
        let saved = ClipboardState.save()

        pasteboard.clearContents()
        pasteboard.setString("dictated-text", forType: .string)
        let writtenChangeCount = pasteboard.changeCount

        // Simulate user copying something new during the paste delay
        pasteboard.clearContents()
        pasteboard.setString("user-new-copy", forType: .string)

        ClipboardState.restore(saved, expectedChangeCount: writtenChangeCount)
        XCTAssertEqual(pasteboard.string(forType: .string), "user-new-copy")
    }
}
