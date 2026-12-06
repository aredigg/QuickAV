import Foundation
import QuickAVKit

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
