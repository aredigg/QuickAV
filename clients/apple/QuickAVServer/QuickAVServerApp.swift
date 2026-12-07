import AppKit
import ServiceManagement
import SwiftUI

/// "QuickAV Server": the QuickAV server as a menu-bar app for macOS (decision Q-PKG-12 c).
///
/// It runs the bundled `quickavd` while the user is logged in, as that user, so macOS asks
/// for access to the user's folders through this app. The only setting is the list of
/// media folders (asked for on first start); everything else uses the server's defaults.
/// The other way to run QuickAV on a Mac is the system service from `make install`.
@main
struct QuickAVServerApp: App {
    /// The running server and its settings.
    @State private var server = ServerController()

    /// The menu-bar item and its menu.
    var body: some Scene {
        MenuBarExtra("QuickAV Server", systemImage: server.isRunning ? "play.rectangle.fill" : "play.rectangle") {
            ServerMenu()
                .environment(server)
        }
    }
}

/// The menu: status, media folders and actions.
struct ServerMenu: View {
    /// The server.
    @Environment(ServerController.self) private var server

    /// The menu items.
    var body: some View {
        Text(server.status)
        if let address = server.address {
            Text(address)
        }
        Divider()
        Section("Media Folders") {
            ForEach(server.mediaFolders, id: \.self) { folder in
                Menu(folder.lastPathComponent) {
                    Button("Show in Finder") { NSWorkspace.shared.activateFileViewerSelecting([folder]) }
                    Button("Remove") { server.removeFolder(folder) }
                }
            }
            Button("Add Media Folder…") { server.chooseFolder() }
        }
        Divider()
        Button("Open Log") { NSWorkspace.shared.open(ServerController.logFile) }
        Toggle("Start at Login", isOn: Binding(get: { server.startsAtLogin }, set: { server.startsAtLogin = $0 }))
        Divider()
        Button("Quit QuickAV Server") {
            server.stop()
            NSApplication.shared.terminate(nil)
        }
        .keyboardShortcut("q")
    }
}

/// Starts and stops `quickavd`, and keeps its configuration (the media folders).
@MainActor
@Observable
final class ServerController {
    /// The configuration folder: the server's default location on macOS.
    static let folder = URL.applicationSupportDirectory.appending(path: "QuickAV")
    /// The configuration file.
    static let configFile = folder.appending(path: "quickavd.json")
    /// The log file.
    static let logFile = URL.libraryDirectory.appending(path: "Logs/QuickAV/quickavd.log")
    /// The port (fixed, decision Q-OPS-6).
    static let port = 9393

    /// The configured media folders.
    private(set) var mediaFolders: [URL] = []
    /// A sentence about the server's state.
    private(set) var status = "Starting…"
    /// The address clients use, while running.
    private(set) var address: String?
    /// Whether the server runs.
    private(set) var isRunning = false

    /// The server process.
    @ObservationIgnored private var process: Process?
    /// Set while stopping on purpose (so the exit is not reported as a failure).
    @ObservationIgnored private var stopping = false

    /// Loads the configuration and starts the server; asks for a folder the first time.
    init() {
        mediaFolders = Self.readFolders()
        if mediaFolders.isEmpty {
            Task { @MainActor in self.chooseFolder() }
        } else {
            start()
        }
    }

    /// Whether the app opens at login (a login item).
    var startsAtLogin: Bool {
        get { SMAppService.mainApp.status == .enabled }
        set {
            do {
                if newValue {
                    try SMAppService.mainApp.register()
                } else {
                    try SMAppService.mainApp.unregister()
                }
            } catch {
                status = "Start at login: \(error.localizedDescription)"
            }
        }
    }

    /// Asks for a media folder and adds it.
    func chooseFolder() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = true
        panel.prompt = "Use as Media Folder"
        panel.message = "QuickAV serves the MP4 files in these folders. New files can be copied into the Import folder of the first one."
        NSApplication.shared.activate()
        guard panel.runModal() == .OK else {
            if mediaFolders.isEmpty { status = "No media folder chosen" }
            return
        }
        for url in panel.urls where !mediaFolders.contains(url) {
            mediaFolders.append(url)
        }
        saveAndRestart()
    }

    /// Removes a media folder (the files stay where they are).
    func removeFolder(_ folder: URL) {
        mediaFolders.removeAll { $0 == folder }
        saveAndRestart()
    }

    /// Writes the configuration and restarts the server.
    private func saveAndRestart() {
        do {
            try Self.writeConfig(folders: mediaFolders)
        } catch {
            status = "Cannot save the settings: \(error.localizedDescription)"
            return
        }
        stop()
        if !mediaFolders.isEmpty { start() }
    }

    /// Starts the bundled `quickavd` with the configuration, logging to the log file.
    func start() {
        guard let executable = Bundle.main.url(forAuxiliaryExecutable: "quickavd") else {
            status = "The server program is missing from the app"
            return
        }
        do {
            try FileManager.default.createDirectory(at: Self.logFile.deletingLastPathComponent(), withIntermediateDirectories: true)
            if !FileManager.default.fileExists(atPath: Self.logFile.path) {
                FileManager.default.createFile(atPath: Self.logFile.path, contents: nil)
            }
            let log = try FileHandle(forWritingTo: Self.logFile)
            try log.seekToEnd()
            let process = Process()
            process.executableURL = executable
            process.arguments = ["--config", Self.configFile.path]
            process.standardOutput = log
            process.standardError = log
            process.terminationHandler = { [weak self] finished in
                let code = finished.terminationStatus
                Task { @MainActor in self?.exited(status: code) }
            }
            stopping = false
            try process.run()
            self.process = process
            isRunning = true
            status = "Running"
            address = Self.localAddress().map { "Address: \($0):\(Self.port)" }
        } catch {
            status = "Cannot start: \(error.localizedDescription)"
        }
    }

    /// Stops the server and waits for it.
    func stop() {
        guard let process, process.isRunning else { return }
        stopping = true
        process.terminate()
        process.waitUntilExit()
        self.process = nil
        isRunning = false
        address = nil
        status = "Stopped"
    }

    /// Reacts to the server exiting.
    private func exited(status code: Int32) {
        isRunning = false
        address = nil
        process = nil
        if !stopping {
            // The usual cause: another QuickAV (e.g. the system service) uses the port.
            status = code == 0 ? "Stopped" : "Stopped with an error — see the log (is port \(Self.port) in use?)"
        }
    }

    /// The media folders in the configuration file.
    private static func readFolders() -> [URL] {
        guard let data = try? Data(contentsOf: configFile),
              let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let media = object["media"] as? [String] else { return [] }
        return media.map { URL(filePath: $0, directoryHint: .isDirectory) }
    }

    /// Writes the configuration, keeping options the user may have added by hand.
    private static func writeConfig(folders: [URL]) throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var object: [String: Any] = [:]
        if let data = try? Data(contentsOf: configFile),
           let existing = try? JSONSerialization.jsonObject(with: data) as? [String: Any] {
            object = existing
        }
        object["media"] = folders.map(\.path)
        object["log"] = object["log"] ?? "info"
        let data = try JSONSerialization.data(withJSONObject: object, options: [.prettyPrinted, .sortedKeys])
        try data.write(to: configFile, options: .atomic)
    }

    /// The Mac's first private IPv4 address, for showing to the user.
    private static func localAddress() -> String? {
        var pointer: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&pointer) == 0, let first = pointer else { return nil }
        defer { freeifaddrs(pointer) }
        for entry in sequence(first: first, next: { $0.pointee.ifa_next }) {
            guard let address = entry.pointee.ifa_addr, address.pointee.sa_family == UInt8(AF_INET) else { continue }
            let name = String(cString: entry.pointee.ifa_name)
            guard name.hasPrefix("en") else { continue }
            var host = [CChar](repeating: 0, count: Int(NI_MAXHOST))
            if getnameinfo(address, socklen_t(address.pointee.sa_len), &host, socklen_t(host.count), nil, 0, NI_NUMERICHOST) == 0 {
                return String(decoding: host.prefix { $0 != 0 }.map { UInt8(bitPattern: $0) }, as: UTF8.self)
            }
        }
        return nil
    }
}
