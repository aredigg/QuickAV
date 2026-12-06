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

        app.buttons["Play"].firstMatch.tap()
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
}
