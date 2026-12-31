import AVFoundation
#if os(tvOS)
import AVKit
#endif
import Foundation
import os
import QuickAVKit
#if canImport(UIKit)
import UIKit
#endif

/// Facts about the device the app runs on.
enum Platform {
    /// How this client describes itself when registering with a server.
    static var clientInfo: ClientInfo {
        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
        return ClientInfo(name: ProcessInfo.processInfo.hostName, platform: "\(name) \(ProcessInfo.processInfo.operatingSystemVersionString)", appVersion: version)
    }

    /// The platform name.
    static var name: String {
        #if os(tvOS)
        "tvOS"
        #elseif os(iOS)
        "iOS"
        #else
        "macOS"
        #endif
    }

    /// Where servers and the chosen profile are remembered. On tvOS this is the App Group
    /// shared with the Top Shelf extension; elsewhere the app's own defaults (no App Group
    /// entitlement is needed there).
    static var serverStore: ServerStore {
        #if os(tvOS)
        ServerStore(suite: ServerStore.appGroup)
        #else
        ServerStore()
        #endif
    }

    /// Whether the app runs on Apple TV (focus-driven, large-screen layout).
    static var isTV: Bool {
        #if os(tvOS)
        true
        #else
        false
        #endif
    }
}

import SwiftUI

extension View {
    /// A bordered text field where the platform has one (tvOS fields are always focusable
    /// cards and have no border style).
    func platformTextFieldStyle() -> some View {
        #if os(tvOS)
        self
        #else
        textFieldStyle(.roundedBorder)
        #endif
    }
}

extension View {
    /// The button style of library cards: plain (no tint) on iOS and macOS, the focus-lifting
    /// card style on Apple TV.
    func cardButtonStyle() -> some View {
        #if os(tvOS)
        buttonStyle(.card)
        #else
        buttonStyle(.plain)
        #endif
    }
}

/// Runs `work`, asking the system for extra time when the app is moving to the background,
/// so a final save reaches the server before the app is suspended (iOS, tvOS). macOS does
/// not suspend apps, so there it simply runs.
@MainActor
func withBackgroundTime(_ name: String, _ work: @escaping @MainActor () async -> Void) {
    #if canImport(UIKit)
    let assertion = BackgroundTime(name: name)
    Task {
        await work()
        assertion.end()
    }
    #else
    Task { await work() }
    #endif
}

#if canImport(UIKit)
/// One request for background time; ended when the work is done or the time runs out.
@MainActor
private final class BackgroundTime {
    /// The system's identifier for the request.
    private var identifier: UIBackgroundTaskIdentifier = .invalid

    /// Asks for background time.
    init(name: String) {
        identifier = UIApplication.shared.beginBackgroundTask(withName: name) { [weak self] in
            MainActor.assumeIsolated { self?.end() }
        }
    }

    /// Gives the time back (once).
    func end() {
        guard identifier != .invalid else { return }
        UIApplication.shared.endBackgroundTask(identifier)
        identifier = .invalid
    }
}
#endif

extension Platform {
    /// Waits while Apple TV switches the TV to the video's frame rate and dynamic range (the
    /// screen is black meanwhile), five seconds at most. At once on other platforms.
    @MainActor
    static func displayModeSettled() async {
        #if os(tvOS)
        let window = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first
        guard let manager = window?.avDisplayManager, manager.isDisplayCriteriaMatchingEnabled else { return }
        // The switch begins shortly after the player gets the video.
        try? await Task.sleep(for: .milliseconds(300))
        let deadline = ContinuousClock.now + .seconds(5)
        while manager.isDisplayModeSwitchInProgress, ContinuousClock.now < deadline {
            try? await Task.sleep(for: .milliseconds(50))
        }
        #endif
    }
}

/// What is about to play, for the audio session's mode.
enum PlaybackKind {
    /// A video.
    case movie
    /// Music.
    case music
}

/// Sets up the audio session for playback and activates it without blocking the main
/// thread (iOS, tvOS; macOS has no audio session).
func activatePlaybackAudio(for kind: PlaybackKind) async {
    #if os(iOS) || os(tvOS)
    let session = AVAudioSession.sharedInstance()
    do {
        try session.setCategory(.playback, mode: kind == .movie ? .moviePlayback : .default)
        _ = try await session.activate(options: [])
    } catch {
        Logger(subsystem: "com.jackalworks.quickav", category: "playback").error("audio session: \(error, privacy: .public)")
    }
    #endif
}

extension View {
    /// Hides a list row's separator where lists have them (tvOS lists have none).
    func hiddenRowSeparator() -> some View {
        #if os(tvOS)
        self
        #else
        listRowSeparator(.hidden)
        #endif
    }
}
