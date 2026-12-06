import XCTest

/// Drives the app against a running server (address in `QUICKAV_TEST_SERVER`, passed by
/// `just ui-test-apple` as `TEST_RUNNER_QUICKAV_TEST_SERVER`) and attaches screenshots of
/// each screen to the test results.
final class QuickAVUITests: XCTestCase {
    /// The server address, or `nil` to skip.
    private var server: String? { ProcessInfo.processInfo.environment["QUICKAV_TEST_SERVER"] }

    /// Stops at the first failure: later steps depend on earlier screens.
    override func setUp() {
        continueAfterFailure = false
    }

    /// Launches the app connected to the test server with a fresh profile name.
    @MainActor
    private func launch() throws -> XCUIApplication {
        let server = try XCTUnwrap(server, "set QUICKAV_TEST_SERVER (just ui-test-apple does)")
        let app = XCUIApplication()
        app.launchArguments = ["-QuickAVServer", server, "-QuickAVProfile", "UITest"]
        app.launch()
        return app
    }

    /// Saves a screenshot of the current screen in the test results.
    @MainActor
    private func snapshot(_ name: String, _ app: XCUIApplication) {
        let attachment = XCTAttachment(screenshot: app.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    #if !os(tvOS)
    // Touch and pointer platforms; Apple TV is driven with the remote below.

    /// Home → Movies → a movie's details (with chapters) → the player.
    @MainActor
    func testBrowseToDetailAndPlay() throws {
        let app = try launch()
        XCTAssertTrue(app.staticTexts["Hi, UITest"].waitForExistence(timeout: 15))
        snapshot("home", app)

        // iPhone: Library → Movies; iPad, Mac, Apple TV: the Movies tab.
        if app.tabBars.buttons["Library"].exists {
            app.tabBars.buttons["Library"].tap()
            app.buttons.containing(.staticText, identifier: "Movies").firstMatch.tap()
        } else {
            app.buttons["Movies"].firstMatch.tap()
        }
        let movie = app.buttons.containing(.staticText, identifier: "Test Movie").firstMatch
        XCTAssertTrue(movie.waitForExistence(timeout: 10))
        snapshot("movies", app)
        movie.tap()

        XCTAssertTrue(app.staticTexts["Chapters"].waitForExistence(timeout: 10))
        XCTAssertTrue(app.staticTexts["Opening"].exists)
        snapshot("detail", app)

        // "Resume" when an earlier run (on a shared server) left a position.
        let play = app.buttons["Play"].firstMatch
        (play.exists ? play : app.buttons["Resume"].firstMatch).tap()
        sleep(3)
        snapshot("player", app)
    }

    /// Search finds the music track by artist.
    @MainActor
    func testSearch() throws {
        let app = try launch()
        XCTAssertTrue(app.staticTexts["Hi, UITest"].waitForExistence(timeout: 15))
        app.tabBars.buttons["Search"].firstMatch.tap()
        let field = app.searchFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.tap()
        field.typeText("test artist")
        XCTAssertTrue(app.staticTexts["Track Three"].waitForExistence(timeout: 10))
        snapshot("search", app)
    }

    #else
    /// Top Shelf: a started movie appears on the home screen above QuickAV, and selecting
    /// it opens its details in the app (through a `quickav://` link).
    @MainActor
    func testTopShelf() async throws {
        let app = try launch()
        XCTAssertTrue(app.staticTexts["Hi, UITest"].waitForExistence(timeout: 15))
        try await setPosition(1, of: "Test Movie", profile: "UITest")
        // Leave the shared server as it was, so other tests see "Play" again.
        addTeardownBlock { @MainActor in try await self.setPosition(0, of: "Test Movie", profile: "UITest") }

        // On the home screen, focus QuickAV in the top row to show its Top Shelf. The home
        // screen (HeadBoard) cannot be queried by XCTest, so it is driven by position: on the
        // test simulator QuickAV is the second app, after Settings.
        XCUIRemote.shared.press(.home)
        sleep(2)
        for _ in 0..<4 { XCUIRemote.shared.press(.left) }
        XCUIRemote.shared.press(.right)
        sleep(5)
        snapshot("top shelf")

        // The first tile is the movie; selecting it opens its details in the app.
        XCUIRemote.shared.press(.up)
        sleep(1)
        snapshot("tile focused")
        XCUIRemote.shared.press(.select)
        XCTAssertTrue(app.buttons["Resume"].waitForExistence(timeout: 15))
        XCTAssertTrue(app.staticTexts["Test Movie"].exists)
        sleep(1)  // Let the cover's transition finish before the screenshot.
        snapshot("opened from top shelf", app)
    }

    /// Saves a screenshot of the whole screen (outside the app) in the test results.
    @MainActor
    private func snapshot(_ name: String) {
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    /// Sets a profile's playback position for an item through the server's API (a position
    /// above zero puts it in Continue Watching).
    @MainActor
    private func setPosition(_ seconds: Double, of title: String, profile name: String) async throws {
        let base = try XCTUnwrap(URL(string: "http://\(try XCTUnwrap(server))/api/v1/"))
        /// A list entry with an ID and a name or title.
        struct Entry: Decodable {
            /// The ID.
            let id: Int
            /// A profile's name.
            let name: String?
            /// An item's title.
            let title: String?
        }
        let (profiles, _) = try await URLSession.shared.data(from: base.appending(path: "profiles"))
        let profile = try XCTUnwrap(try JSONDecoder().decode([Entry].self, from: profiles).first { $0.name == name })
        let (found, _) = try await URLSession.shared.data(from: base.appending(path: "search").appending(queryItems: [URLQueryItem(name: "q", value: title)]))
        let item = try XCTUnwrap(try JSONDecoder().decode([Entry].self, from: found).first { $0.title == title })
        var request = URLRequest(url: base.appending(path: "profiles/\(profile.id)/items/\(item.id)/state"))
        request.httpMethod = "PUT"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = Data(#"{"positionSeconds": \#(seconds), "watched": false}"#.utf8)
        let (_, response) = try await URLSession.shared.data(for: request)
        XCTAssertEqual((response as? HTTPURLResponse)?.statusCode, 200)
    }
    #endif
}
