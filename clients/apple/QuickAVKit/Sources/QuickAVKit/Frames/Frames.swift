import AVFoundation
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

/// Frames the app takes from streams and keeps on the device: Home's Last tile shows the
/// last item at its saved position (Design.md §5.1, Q-UX-33). Nothing changes on the
/// server and nothing is transcoded.
///
/// One frame per item and server is kept: a new position replaces the item's older frame.
public struct FrameStore: Sendable {
    /// The folder holding the frames.
    public let directory: URL

    /// A store in `directory` (tests use a temporary one).
    public init(directory: URL) {
        self.directory = directory
    }

    /// The app's store, in its caches folder (the system may empty it; frames are taken
    /// again when needed).
    public static let standard = FrameStore(
        directory: FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0].appending(path: "QuickAV/Frames")
    )

    /// The saved frame of an item at a position (whole seconds), if any.
    public func data(server: String, item: Int, position: Double) -> Data? {
        try? Data(contentsOf: file(server: server, item: item, position: position))
    }

    /// Saves a frame, replacing the item's frames at other positions.
    public func save(_ data: Data, server: String, item: Int, position: Double) throws {
        let folder = self.folder(server: server)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let prefix = "\(item)-"
        for old in (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? [] where old.hasPrefix(prefix) {
            try? FileManager.default.removeItem(at: folder.appending(path: old))
        }
        try data.write(to: file(server: server, item: item, position: position), options: .atomic)
    }

    /// The folder of one server: its ID made safe as a file name.
    private func folder(server: String) -> URL {
        let safe = server.unicodeScalars.map { CharacterSet.alphanumerics.contains($0) || $0 == "-" ? String($0) : "_" }.joined()
        return directory.appending(path: safe.isEmpty ? "_" : safe, directoryHint: .isDirectory)
    }

    /// The file of a frame: `<item>-<seconds>.jpg` in the server's folder.
    private func file(server: String, item: Int, position: Double) -> URL {
        folder(server: server).appending(path: "\(item)-\(Int(position.rounded())).jpg")
    }
}

/// Takes frames from a stream with AVFoundation.
public enum FrameGrabber {
    /// Errors taking a frame.
    public enum FrameError: Error, Sendable {
        /// The image could not be encoded as JPEG.
        case encoding
    }

    /// A JPEG of the video at `seconds` (the nearest frame within two seconds), scaled to
    /// fit `maxPixelSize` on its longer side, with the track's rotation applied.
    public static func jpeg(url: URL, headers: [String: String], at seconds: Double, maxPixelSize: Int = 1280) async throws -> Data {
        let asset = AVURLAsset(url: url, options: ["AVURLAssetHTTPHeaderFieldsKey": headers])
        let generator = AVAssetImageGenerator(asset: asset)
        generator.appliesPreferredTrackTransform = true
        generator.maximumSize = CGSize(width: maxPixelSize, height: maxPixelSize)
        let tolerance = CMTime(seconds: 2, preferredTimescale: 600)
        generator.requestedTimeToleranceBefore = tolerance
        generator.requestedTimeToleranceAfter = tolerance
        let (image, _) = try await generator.image(at: CMTime(seconds: max(seconds, 0), preferredTimescale: 600))
        let data = NSMutableData()
        guard let destination = CGImageDestinationCreateWithData(data, UTType.jpeg.identifier as CFString, 1, nil) else {
            throw FrameError.encoding
        }
        CGImageDestinationAddImage(destination, image, [kCGImageDestinationLossyCompressionQuality: 0.8] as CFDictionary)
        guard CGImageDestinationFinalize(destination) else { throw FrameError.encoding }
        return data as Data
    }
}
