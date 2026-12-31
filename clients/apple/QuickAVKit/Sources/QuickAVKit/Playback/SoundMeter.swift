#if DEBUG
import AVFoundation
import MediaToolbox
import Synchronization

/// Measures the sound a player decodes (before volume and mute), for the playback tests and
/// the playback log of long runs on real devices. Debug builds only.
public final class SoundMeter: Sendable {
    /// What was decoded so far.
    public struct Reading: Sendable {
        /// Audio frames decoded.
        public var frames = 0
        /// The loudest sample since the last reading, 0…1.
        public var loudest: Float = 0
    }

    /// The reading in progress.
    private let current = Mutex(Reading())

    /// Creates a meter.
    public init() {}

    /// Everything decoded so far; the loudest sample starts over.
    public func read() -> Reading {
        current.withLock { reading in
            defer { reading.loudest = 0 }
            return reading
        }
    }

    /// Adds decoded audio.
    private func add(frames: Int, loudest: Float) {
        current.withLock {
            $0.frames += frames
            $0.loudest = max($0.loudest, loudest)
        }
    }

    /// Listens to an item's audio; `track` must belong to the item's asset. Call before the
    /// item plays.
    @MainActor
    public func attach(to item: AVPlayerItem, track: AVAssetTrack) {
        var callbacks = MTAudioProcessingTapCallbacks(
            version: kMTAudioProcessingTapCallbacksVersion_0,
            clientInfo: Unmanaged.passRetained(self).toOpaque(),
            init: { _, info, storage in storage.pointee = info },
            finalize: { tap in Unmanaged<SoundMeter>.fromOpaque(MTAudioProcessingTapGetStorage(tap)).release() },
            prepare: nil,
            unprepare: nil,
            process: { tap, frames, _, buffers, framesOut, flagsOut in
                guard MTAudioProcessingTapGetSourceAudio(tap, frames, buffers, flagsOut, nil, framesOut) == noErr else { return }
                var loudest: Float = 0
                for buffer in UnsafeMutableAudioBufferListPointer(buffers) {
                    guard let samples = buffer.mData?.assumingMemoryBound(to: Float.self) else { continue }
                    for index in 0..<Int(buffer.mDataByteSize) / MemoryLayout<Float>.size { loudest = max(loudest, abs(samples[index])) }
                }
                Unmanaged<SoundMeter>.fromOpaque(MTAudioProcessingTapGetStorage(tap)).takeUnretainedValue()
                    .add(frames: framesOut.pointee, loudest: loudest)
            }
        )
        var tap: MTAudioProcessingTap?
        MTAudioProcessingTapCreate(kCFAllocatorDefault, &callbacks, kMTAudioProcessingTapCreationFlag_PreEffects, &tap)
        let parameters = AVMutableAudioMixInputParameters(track: track)
        parameters.audioTapProcessor = tap
        let mix = AVMutableAudioMix()
        mix.inputParameters = [parameters]
        item.audioMix = mix
    }
}
#endif
