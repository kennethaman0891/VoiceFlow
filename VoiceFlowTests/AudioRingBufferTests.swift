import XCTest
@testable import VoiceFlow

final class AudioRingBufferTests: XCTestCase {
    func testSnapshotKeepsTheNewestSamplesInOrder() {
        var ring = AudioRingBuffer(capacity: 4)
        ring.write([1, 2, 3, 4, 5])
        XCTAssertEqual(ring.snapshot(), [2, 3, 4, 5])
    }

    func testSnapshotBeforeWrapIsThePrefix() {
        var ring = AudioRingBuffer(capacity: 8)
        ring.write([1, 2, 3])
        XCTAssertEqual(ring.snapshot(), [1, 2, 3])
    }

    func testEmptySnapshot() {
        let ring = AudioRingBuffer(capacity: 4)
        XCTAssertEqual(ring.snapshot(), [])
    }

    func testVoiceActivityDetectorThreadSafeResetAndProcessFrame() async {
        let vad = VoiceActivityDetector()
        let speechFrame = [Float](repeating: 0.2, count: 512)
        let silenceFrame = [Float](repeating: 0.001, count: 512)

        await withTaskGroup(of: Void.self) { group in
            for i in 0..<20 {
                group.addTask {
                    for j in 0..<25 {
                        if (i + j) % 7 == 0 {
                            vad.reset()
                        } else if j % 2 == 0 {
                            _ = vad.processFrame(speechFrame)
                        } else {
                            _ = vad.processFrame(silenceFrame)
                        }
                    }
                }
            }
        }

        vad.reset()
        XCTAssertNotNil(vad.processFrame(speechFrame))
    }
}
