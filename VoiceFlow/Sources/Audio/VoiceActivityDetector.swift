import Foundation
import Accelerate
import os

// MARK: - VadEvent

public enum VadEvent: Sendable {
    case speechStarted
    case silenceCountdown(remainingSeconds: Double, progress: Double)
    case silenceTimeout(trailingSilenceSeconds: Double)
}

// MARK: - VadConfig

public struct VadConfig: Sendable {
    public var sampleRate: Double
    public var speechThreshold: Float
    public var silenceTimeoutSeconds: Double
    public var noiseFloorSmoothing: Float

    public init(
        sampleRate: Double = 16_000,
        speechThreshold: Float = 0.025,
        silenceTimeoutSeconds: Double = 2.0,
        noiseFloorSmoothing: Float = 0.05
    ) {
        self.sampleRate = sampleRate
        self.speechThreshold = speechThreshold
        self.silenceTimeoutSeconds = silenceTimeoutSeconds
        self.noiseFloorSmoothing = noiseFloorSmoothing
    }
}

// MARK: - VoiceActivityDetector

public final class VoiceActivityDetector: @unchecked Sendable {
    private struct State: Sendable {
        var config: VadConfig
        var noiseFloor: Float = 0.005
        var hasSpoken: Bool = false
        var silenceDuration: Double = 0.0
        var lastFrameTime: Date?
    }

    private let state: OSAllocatedUnfairLock<State>

    public var config: VadConfig {
        get { state.withLock { $0.config } }
        set { state.withLock { $0.config = newValue } }
    }

    public init(config: VadConfig = VadConfig()) {
        self.state = OSAllocatedUnfairLock(initialState: State(config: config))
    }

    public func reset() {
        state.withLock { s in
            s.noiseFloor = 0.005
            s.hasSpoken = false
            s.silenceDuration = 0.0
            s.lastFrameTime = nil
        }
    }

    public func setSilenceTimeout(_ seconds: Double) {
        state.withLock { s in
            s.config.silenceTimeoutSeconds = max(0.5, seconds)
        }
    }

    /// Process a frame of 16 kHz Float32 samples and returns any triggered VAD event.
    public func processFrame(_ samples: [Float]) -> VadEvent? {
        guard !samples.isEmpty else { return nil }

        // Compute RMS using Accelerate vDSP
        var rmsRaw: Float = 0.0
        vDSP_rmsqv(samples, 1, &rmsRaw, vDSP_Length(samples.count))
        let rms = rmsRaw

        let now = Date()
        return state.withLock { s in
            let dt = s.lastFrameTime.map { now.timeIntervalSince($0) } ?? (Double(samples.count) / s.config.sampleRate)
            s.lastFrameTime = now

            let activeThreshold = max(s.config.speechThreshold, s.noiseFloor * 2.2)

            if rms > activeThreshold {
                // Speech detected
                s.silenceDuration = 0.0
                if !s.hasSpoken {
                    s.hasSpoken = true
                    return .speechStarted
                }
                return nil
            } else {
                // Update adaptive background noise floor
                s.noiseFloor = s.noiseFloor * (1.0 - s.config.noiseFloorSmoothing) + rms * s.config.noiseFloorSmoothing

                // Only track silence auto-stop after user has actually begun speaking
                guard s.hasSpoken else { return nil }

                s.silenceDuration += dt

                if s.silenceDuration >= s.config.silenceTimeoutSeconds {
                    // Truncate 80% of silence timeout window to eliminate trailing dead air
                    let trailingSilence = s.config.silenceTimeoutSeconds * 0.8
                    return .silenceTimeout(trailingSilenceSeconds: trailingSilence)
                } else if s.silenceDuration >= 0.3 {
                    let remaining = max(0, s.config.silenceTimeoutSeconds - s.silenceDuration)
                    let progress = min(1.0, s.silenceDuration / s.config.silenceTimeoutSeconds)
                    return .silenceCountdown(remainingSeconds: remaining, progress: progress)
                }

                return nil
            }
        }
    }

    /// Trims trailing silence from sample buffer before transcription.
    public static func trimTrailingSilence(samples: [Float], sampleRate: Double = 16_000, trailingSilenceSeconds: Double = 1.6) -> [Float] {
        let samplesToTrim = Int(trailingSilenceSeconds * sampleRate)
        if samples.count > samplesToTrim + Int(sampleRate * 0.5) {
            return Array(samples.dropLast(samplesToTrim))
        }
        return samples
    }
}
