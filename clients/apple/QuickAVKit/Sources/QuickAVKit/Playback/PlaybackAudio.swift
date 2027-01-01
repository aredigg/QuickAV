import AVFoundation
import os

/// What is about to play, for the audio session's mode.
public enum PlaybackKind: Sendable {
    /// A video.
    case movie
    /// Music.
    case music
}

/// Sets up the audio session for playback and activates it without blocking the main
/// thread (iOS, tvOS; macOS has no audio session).
public func activatePlaybackAudio(for kind: PlaybackKind) async {
    #if os(iOS) || os(tvOS)
    let session = AVAudioSession.sharedInstance()
    do {
        try session.setCategory(.playback, mode: kind == .movie ? .moviePlayback : .default)
        _ = try await session.activate(options: [])
    } catch {
        VideoPlayback.log.error("audio session: \(error, privacy: .public)")
    }
    #endif
}
