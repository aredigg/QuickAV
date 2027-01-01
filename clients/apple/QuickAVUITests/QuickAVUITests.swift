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
        #if os(iOS)
        // iPads run held sideways, in layout B (Design.md §2); iPhones upright, in layout A.
        XCUIDevice.shared.orientation = UIDevice.current.userInterfaceIdiom == .pad ? .landscapeLeft : .portrait
        #endif
        app.launch()
        return app
    }

    /// A tab of the library's bar: in the tab bar at the bottom of an iPhone, anywhere on an
    /// iPad (its bar floats at the top and is not exposed as a tab bar).
    @MainActor
    private func tab(_ name: String, in app: XCUIApplication) -> XCUIElement {
        let bar = app.tabBars.buttons[name].firstMatch
        return bar.exists ? bar : app.buttons[name].firstMatch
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
        XCTAssertTrue(app.scrollViews["home"].waitForExistence(timeout: 15))
        snapshot("home", app)

        // Home lists the categories on every device.
        app.buttons["Movies"].firstMatch.tap()
        let movie = app.buttons.containing(.staticText, identifier: "Test Movie").firstMatch
        XCTAssertTrue(movie.waitForExistence(timeout: 10))
        snapshot("movies", app)
        movie.tap()

        XCTAssertTrue(app.staticTexts["Chapters"].waitForExistence(timeout: 10))
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Opening")).firstMatch.exists)
        snapshot("detail", app)

        // "Resume" when an earlier run (on a shared server) left a position.
        let play = app.buttons["Play"].firstMatch
        (play.exists ? play : app.buttons["Resume"].firstMatch).tap()
        sleep(3)
        snapshot("player", app)
    }

    /// The music screen (Design.md §5.9): an album opens without playing, showing its first
    /// track; the track list replaces the artwork; the info sheet shows the stream tags;
    /// Play starts the album and Current then shows the same screen.
    @MainActor
    func testMusicScreen() throws {
        let app = try launch()
        XCTAssertTrue(app.scrollViews["home"].waitForExistence(timeout: 15))
        app.buttons["Music"].firstMatch.tap()
        let album = app.buttons.containing(.staticText, identifier: "Test Artist").firstMatch
        XCTAssertTrue(album.waitForExistence(timeout: 10))
        album.tap()

        let toggle = app.buttons["music.playPause"]
        XCTAssertTrue(toggle.waitForExistence(timeout: 10))
        XCTAssertEqual(toggle.label, "Play", "opening an album does not start it")
        XCTAssertTrue(app.otherElements["music.track"].exists || app.staticTexts["Track Three"].exists)
        XCTAssertFalse(app.buttons["music.next"].isEnabled, "nothing of the album plays yet")
        sleep(1)
        snapshot("music screen", app)

        app.buttons["music.list"].tap()
        XCTAssertTrue(app.buttons["music.row"].firstMatch.waitForExistence(timeout: 5))
        snapshot("track list", app)
        app.buttons["music.list"].tap()

        app.buttons["music.info"].tap()
        let done = app.otherElements["music.infoView"].buttons["Done"]
        XCTAssertTrue(done.waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["ALAC"].waitForExistence(timeout: 5))
        snapshot("music info", app)
        done.tap()

        // Shuffle and repeat are toggles by the controls.
        let shuffle = app.buttons["music.shuffle"]
        shuffle.tap()
        XCTAssertTrue(shuffle.isSelected)
        shuffle.tap()
        XCTAssertFalse(shuffle.isSelected)

        toggle.tap()
        // The track is half a second long: it plays and ends, and the screen stays on it.
        XCTAssertTrue(tab("Current", in: app).waitForExistence(timeout: 10) || app.buttons["Current"].exists)
        let ended = NSPredicate(format: "label == %@", "Play")
        XCTAssertEqual(XCTWaiter().wait(for: [expectation(for: ended, evaluatedWith: toggle)], timeout: 10), .completed)
        app.buttons["music.stop"].tap()
    }

    /// The shell (Design.md §3.2, §5.3): Home and Search tabs and no Settings or Library;
    /// the top-right mute, server and profile buttons; server and profile screens open
    /// inside the library and go back.
    @MainActor
    func testShell() throws {
        let app = try launch()
        XCTAssertTrue(app.scrollViews["home"].waitForExistence(timeout: 15))
        // The bar is a tab bar at the bottom of an iPhone; on an iPad it floats at the top
        // and is not exposed as a tab bar, so its buttons are looked up anywhere.
        let tabs = app.tabBars.firstMatch.exists ? app.tabBars.buttons : app.buttons
        XCTAssertTrue(tabs["Home"].firstMatch.exists)
        XCTAssertTrue(tabs["Search"].firstMatch.exists)
        XCTAssertFalse(tabs["Settings"].exists)
        XCTAssertFalse(tabs["Library"].exists)

        let mute = app.buttons["library.mute"].firstMatch
        XCTAssertTrue(mute.exists)
        XCTAssertEqual(mute.label, "Mute")
        mute.tap()
        XCTAssertEqual(app.buttons["library.mute"].firstMatch.label, "Unmute")
        app.buttons["library.mute"].firstMatch.tap()
        snapshot("shell", app)

        app.buttons["library.profile"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Profiles"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["UITest"].exists)
        snapshot("profiles", app)
        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(app.scrollViews["home"].waitForExistence(timeout: 5))

        app.buttons["library.server"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Servers"].waitForExistence(timeout: 5))
        snapshot("servers", app)
        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(app.scrollViews["home"].waitForExistence(timeout: 5))
    }

    #if os(iOS)
    /// The profile screen (Design.md §4.2): emoji tiles with the current one marked; a new
    /// profile from the last tile with an emoji chosen from the grid; long press to rename;
    /// swipe to delete, without asking.
    @MainActor
    func testProfiles() throws {
        let app = try launch()
        XCTAssertTrue(app.scrollViews["home"].waitForExistence(timeout: 15))
        app.buttons["library.profile"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Profiles"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["UITest"].isSelected)

        // A new profile: choose the owl, type a name, and it becomes the current one.
        app.buttons["profiles.newEmoji"].tap()
        XCTAssertTrue(app.navigationBars["Emoji"].waitForExistence(timeout: 5))
        snapshot("emoji", app)
        app.buttons["emoji.🦉"].tap()
        XCTAssertEqual(app.buttons["profiles.newEmoji"].label, "Emoji 🦉")
        let field = app.textFields["profiles.newName"]
        field.tap()
        field.typeText("Owl UI\n")
        XCTAssertTrue(app.scrollViews["home"].waitForExistence(timeout: 5))

        app.buttons["library.profile"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Owl UI"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["Owl UI"].isSelected)
        snapshot("profiles-new", app)

        // Long press to rename.
        app.buttons["Owl UI"].press(forDuration: 1.2)
        app.buttons["Rename"].firstMatch.tap()
        // The alert's field keeps no identifier of its own.
        let rename = app.alerts["Rename"].textFields.firstMatch
        XCTAssertTrue(rename.waitForExistence(timeout: 5))
        rename.clearAndType("Night Owl")
        app.alerts.buttons["Rename"].tap()
        XCTAssertTrue(app.buttons["Night Owl"].waitForExistence(timeout: 5))

        // Swipe to delete the other profile: the current one stays.
        app.buttons["UITest"].swipeLeft()
        app.buttons["Delete"].firstMatch.tap()
        XCTAssertTrue(app.buttons["UITest"].waitForNonExistence(timeout: 5))
        XCTAssertTrue(app.buttons["Night Owl"].isSelected)

        // Back to UITest for the other tests: delete this one, which leads to the profile
        // screen; the next launch creates UITest again.
        app.buttons["Night Owl"].swipeLeft()
        app.buttons["Delete"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Night Owl"].waitForNonExistence(timeout: 5))
        XCTAssertTrue(app.navigationBars["Profiles"].exists)
        XCTAssertNil(app.buttons.matching(identifier: "profiles.tile").allElementsBoundByIndex.first { $0.isSelected })
    }

    #endif

    /// The server screen (Design.md §4.1): tiles only, no address field; the current server
    /// is marked and choosing it goes back without changing.
    @MainActor
    func testServers() throws {
        let app = try launch()
        XCTAssertTrue(app.scrollViews["home"].waitForExistence(timeout: 15))
        app.buttons["library.server"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Servers"].waitForExistence(timeout: 5))
        XCTAssertEqual(app.textFields.count, 0)
        let tiles = app.buttons.matching(identifier: "servers.tile")
        guard tiles.firstMatch.waitForExistence(timeout: 10) else {
            // Bonjour may not reach the simulator: then the searching indicator shows.
            XCTAssertTrue(app.otherElements["servers.searching"].exists || app.images["servers.searching"].exists)
            snapshot("servers-searching", app)
            return
        }
        snapshot("servers", app)
        // Other servers on the network may be listed too; exactly one is the current one.
        let current = tiles.allElementsBoundByIndex.filter(\.isSelected)
        XCTAssertEqual(current.count, 1)
        current[0].tap()
        XCTAssertTrue(app.scrollViews["home"].waitForExistence(timeout: 5))
    }

    /// Search finds the music track by artist.
    @MainActor
    func testSearch() throws {
        let app = try launch()
        XCTAssertTrue(app.scrollViews["home"].waitForExistence(timeout: 15))
        tab("Search", in: app).tap()
        let field = app.searchFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        field.tap()
        field.typeText("test artist")
        XCTAssertTrue(app.staticTexts["Track Three"].waitForExistence(timeout: 10))
        snapshot("search", app)
    }

    #endif

    #if os(tvOS)
    /// The profile screen with the remote (Design.md §4.2): a new profile from the last tile
    /// (another emoji from the grid, the name typed on the keyboard screen, left with Menu as
    /// a viewer would) becomes the current one; then Change Emoji, Rename and Delete from its
    /// long-press menu.
    @MainActor
    func testProfilesWithTheRemote() async throws {
        continueAfterFailure = true  // Async tests stop by throwing instead.
        let app = try launch()
        try check(app.scrollViews["home"].waitForExistence(timeout: 15), "home")
        try openProfiles(app)
        let newEmoji = app.buttons["profiles.newEmoji"]
        snapshot("profiles", app)

        // Another emoji for the new profile: the grid opens, and the one chosen shows.
        try check(moveFocus(to: newEmoji, in: app), "new profile's emoji focused")
        XCUIRemote.shared.press(.select)
        let emoji = try chooseEmoji(app, steps: 1)
        try check(newEmoji.waitForExistence(timeout: 5), "back on the profile screen")
        XCTAssertEqual(newEmoji.label, "Emoji \(emoji)")

        // The name on the keyboard screen, left with Menu: the profile is created and becomes
        // the current one (Home shows).
        try check(moveFocus(to: app.textFields["profiles.newName"], in: app), "name field focused")
        XCUIRemote.shared.press(.select)
        sleep(2)
        app.typeText("Remote")
        XCUIRemote.shared.press(.menu)
        let found = try await waitForProfile("Remote")
        let created = try XCTUnwrap(found, "created on leaving the keyboard with Menu")
        addTeardownBlock { @MainActor in try await self.deleteProfile(created.id) }
        XCTAssertEqual(created.emoji, emoji)
        try check(app.scrollViews["home"].waitForExistence(timeout: 10), "home after creating")

        // Change Emoji from the long-press menu.
        try openProfiles(app)
        try openMenu(of: "Remote", app)
        XCUIRemote.shared.press(.select)
        let other = try chooseEmoji(app, steps: 2)
        let changed = try await waitForProfile("Remote", emoji: other)
        XCTAssertNotNil(changed, "Change Emoji")

        // Rename: the system alert with a field (the current name in it), typed on the
        // keyboard screen.
        try openMenu(of: "Remote", app)
        XCUIRemote.shared.press(.down)
        XCUIRemote.shared.press(.select)
        let field = app.alerts.textFields.firstMatch
        try check(field.waitForExistence(timeout: 5), "rename alert")
        snapshot("rename alert", app)
        try check(moveFocus(to: field, in: app), "rename field focused")
        XCUIRemote.shared.press(.select)
        sleep(2)
        app.typeText(" TV")
        XCUIRemote.shared.press(.menu)
        // The alert's button is two nested elements of the same label.
        let rename = app.alerts.buttons["Rename"].firstMatch
        try check(rename.waitForExistence(timeout: 5), "the alert after typing")
        snapshot("rename typed", app)
        try check(moveFocus(to: rename, in: app), "Rename focused")
        XCUIRemote.shared.press(.select)
        let renamed = try await waitForProfile("Remote TV", emoji: other)
        XCTAssertNotNil(renamed, "renamed")
        try check(app.buttons["Remote TV"].waitForExistence(timeout: 5), "renamed tile")

        // Delete, without asking: the current profile is gone, so the profile screen shows.
        try openMenu(of: "Remote TV", app)
        XCUIRemote.shared.press(.down)
        XCUIRemote.shared.press(.down)
        XCUIRemote.shared.press(.select)
        try check(app.buttons["Remote TV"].waitForNonExistence(timeout: 5), "deleted")
        snapshot("deleted", app)
    }

    /// Light mode (the Apple TV's own setting): the toolbar buttons are icons only (their
    /// titles were cut to "…"), and pages opened from a link (Top Shelf) are readable (they
    /// were black on black). The music screen opens with the focus on Play.
    @MainActor
    func testScreensInLightMode() async throws {
        continueAfterFailure = true  // Async tests stop by throwing instead.
        XCUIDevice.shared.appearance = .light
        addTeardownBlock { @MainActor in XCUIDevice.shared.appearance = .dark }
        let app = try launch()
        try check(app.scrollViews["home"].waitForExistence(timeout: 15), "home")
        let toolbar = app.navigationBars.firstMatch.buttons.allElementsBoundByIndex
        XCTAssertFalse(toolbar.isEmpty)
        // An icon-only button is a capsule round the icon (with a title it was twice as wide
        // as tall, the title cut to "…").
        for button in toolbar {
            XCTAssertLessThan(button.frame.width, button.frame.height * 1.8, "\(button.label): an icon only")
        }
        snapshot("home in light mode", app)

        let movie = try await itemID("Long Movie")  // No artwork: nothing behind the text.
        app.open(URL(string: "quickav://item/\(movie)")!)
        try check(app.buttons["detail.play"].waitForExistence(timeout: 15), "details from a link")
        sleep(2)
        snapshot("details in light mode", app)
        XCTAssertTrue(isReadable(app.staticTexts["detail.title"].firstMatch, in: app), "the title")

        let track = try await itemID("Track Three")
        app.open(URL(string: "quickav://item/\(track)")!)
        let play = app.buttons["music.playPause"].firstMatch
        try check(play.waitForExistence(timeout: 15), "music screen from a link")
        sleep(2)
        snapshot("music in light mode", app)
        XCTAssertTrue(isReadable(app.staticTexts["Test Artist"].firstMatch, in: app), "the artist")
        XCTAssertTrue(play.hasFocus, "Play has the focus")
    }

    /// Moving the focus along the tab bar over Last does not play it: Apple TV selects a tab
    /// as soon as it has the focus, so Last only shows the page (with Resume).
    @MainActor
    func testFocusOverLastDoesNotPlay() async throws {
        continueAfterFailure = true  // Async tests stop by throwing instead.
        let app = try launch()
        try check(app.scrollViews["home"].waitForExistence(timeout: 15), "home")
        try await setPosition(10, of: "Long Movie")
        addTeardownBlock { @MainActor in try await self.setPosition(0, of: "Long Movie") }
        let last = tab("Last", in: app)
        try check(last.waitForExistence(timeout: 10), "Last tab")
        try check(moveFocus(to: last, in: app), "Last focused")
        try check(app.buttons["detail.play"].waitForExistence(timeout: 10), "Last's page")
        sleep(13)  // Longer than the periodic save of a playing video.
        snapshot("last", app)
        let position = try await position(of: "Long Movie")
        XCTAssertEqual(position, 10, accuracy: 0.5, "not playing")
        XCTAssertEqual(app.buttons["detail.play"].label, "Resume")
    }

    /// Whether a text stands out from what is behind it: the brightness inside its frame
    /// spans at least half the range (black on black does not).
    @MainActor
    private func isReadable(_ element: XCUIElement, in app: XCUIApplication) -> Bool {
        guard element.exists, let image = app.screenshot().image.cgImage else { return false }
        let scale = CGFloat(image.width) / app.frame.width
        let frame = element.frame
        let rect = CGRect(x: frame.minX * scale, y: frame.minY * scale, width: frame.width * scale, height: frame.height * scale).integral
        guard let crop = image.cropping(to: rect), crop.width > 0, crop.height > 0 else { return false }
        var pixels = [UInt8](repeating: 0, count: crop.width * crop.height * 4)
        let drawn = pixels.withUnsafeMutableBytes { buffer -> Bool in
            guard let context = CGContext(data: buffer.baseAddress, width: crop.width, height: crop.height, bitsPerComponent: 8, bytesPerRow: crop.width * 4, space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
            context.draw(crop, in: CGRect(x: 0, y: 0, width: crop.width, height: crop.height))
            return true
        }
        guard drawn else { return false }
        var low = 1.0
        var high = 0.0
        for index in stride(from: 0, to: pixels.count, by: 4) {
            let brightness = (0.2126 * Double(pixels[index]) + 0.7152 * Double(pixels[index + 1]) + 0.0722 * Double(pixels[index + 2])) / 255
            low = min(low, brightness)
            high = max(high, brightness)
        }
        return high - low > 0.5
    }

    /// Opens the profile screen from the top-right profile button. tvOS toolbar buttons keep
    /// no identifier: it is the navigation bar's last button.
    @MainActor
    private func openProfiles(_ app: XCUIApplication) throws {
        let button = app.navigationBars.firstMatch.buttons.allElementsBoundByIndex.last ?? app.buttons["library.profile"]
        try check(moveFocus(to: button, in: app), "profile button focused")
        XCUIRemote.shared.press(.select)
        try check(app.buttons["profiles.newEmoji"].waitForExistence(timeout: 5), "profile screen")
    }

    /// Opens a profile's long-press menu. Its items are unlabelled cells (Change Emoji,
    /// Rename, Delete), the first one focused.
    @MainActor
    private func openMenu(of profile: String, _ app: XCUIApplication) throws {
        let tile = app.buttons[profile]
        try check(tile.waitForExistence(timeout: 5), "\(profile)'s tile")
        try check(moveFocus(to: tile, in: app), "\(profile)'s tile focused")
        XCUIRemote.shared.press(.select, forDuration: 1.5)
        try check(app.cells.firstMatch.waitForExistence(timeout: 5), "long-press menu")
        sleep(1)
    }

    /// Chooses an emoji in the open grid, `steps` to the right of the focused one, and
    /// returns it.
    @MainActor
    private func chooseEmoji(_ app: XCUIApplication, steps: Int) throws -> String {
        let grid = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "emoji."))
        try check(grid.firstMatch.waitForExistence(timeout: 5), "emoji grid")
        for _ in 0..<steps { XCUIRemote.shared.press(.right) }
        let focused = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@ AND hasFocus == true", "emoji.")).firstMatch
        let emoji = String(focused.identifier.dropFirst("emoji.".count))
        XCUIRemote.shared.press(.select)
        return emoji
    }

    /// Moves the focus with the remote until `element` has it (or an element inside it, as in
    /// an alert's buttons), steering by the frames of the focused element and the target:
    /// down first when the target is below, across first when it is above (the tab bar is
    /// above everything; moving across in it would select another tab).
    @MainActor
    private func moveFocus(to element: XCUIElement, in app: XCUIApplication, presses: Int = 24) -> Bool {
        let focusedInside = element.descendants(matching: .any).matching(NSPredicate(format: "hasFocus == true")).firstMatch
        for _ in 0..<presses {
            guard element.exists else { return false }
            if element.hasFocus || focusedInside.exists { return true }
            let focused = app.descendants(matching: .any).matching(NSPredicate(format: "hasFocus == true")).firstMatch
            guard focused.exists else {
                XCUIRemote.shared.press(.down)
                continue
            }
            let from = focused.frame
            let to = element.frame
            let across: XCUIRemote.Button = to.midX > from.midX ? .right : .left
            // Against the focused element's middle: focus enlarges it over its neighbours.
            if to.minY > from.midY {
                XCUIRemote.shared.press(.down)
            } else if to.maxY < from.midY {
                let aligned = to.minX < from.maxX && to.maxX > from.minX
                XCUIRemote.shared.press(aligned ? .up : across)
            } else {
                XCUIRemote.shared.press(across)
            }
        }
        return element.hasFocus || focusedInside.exists
    }

    /// A profile on the server, as the tests read it.
    private struct ProfileEntry: Decodable {
        /// The ID.
        let id: Int
        /// The name.
        let name: String
        /// The emoji.
        let emoji: String?
    }

    /// Waits up to ten seconds for a profile of this name (and emoji, when given) on the
    /// server.
    @MainActor
    private func waitForProfile(_ name: String, emoji: String? = nil) async throws -> ProfileEntry? {
        let deadline = Date.now.addingTimeInterval(10)
        while Date.now < deadline {
            let (data, _) = try await URLSession.shared.data(from: try api().appending(path: "profiles"))
            let profiles = try JSONDecoder().decode([ProfileEntry].self, from: data)
            if let found = profiles.first(where: { $0.name == name && (emoji == nil || $0.emoji == emoji) }) {
                return found
            }
            try await Task.sleep(for: .milliseconds(500))
        }
        return nil
    }

    /// Deletes a profile through the server's API.
    @MainActor
    private func deleteProfile(_ id: Int) async throws {
        var request = URLRequest(url: try api().appending(path: "profiles/\(id)"))
        request.httpMethod = "DELETE"
        _ = try await URLSession.shared.data(for: request)
    }

    /// Top Shelf: a started movie appears on the home screen above QuickAV, and selecting
    /// it opens its details in the app (through a `quickav://` link).
    @MainActor
    func testTopShelf() async throws {
        let app = try launch()
        XCTAssertTrue(app.scrollViews["home"].waitForExistence(timeout: 15))
        try await setPosition(1, of: "Test Movie")
        // Leave the shared server as it was, so other tests see "Play" again.
        addTeardownBlock { @MainActor in try await self.setPosition(0, of: "Test Movie") }

        // On the home screen, focus QuickAV in the top row to show its Top Shelf. The home
        // screen (HeadBoard) cannot be queried by XCTest, so it is driven by position: on the
        // test simulator QuickAV is the second app, after Settings (scripts/ui-test.sh
        // installs the test runner again before each run, so it comes after the app).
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
    #endif

    // MARK: Closing and sleeping

    #if os(iOS) || os(tvOS)
    /// Home during playback, then the app is killed (swiped away, or the system ends it in
    /// the background): the position is saved when the app leaves the foreground, later
    /// than the last periodic (10-second) save. Also opens the item with a link that
    /// launches the app (`open` restarts it).
    @MainActor
    func testClosingSavesPosition() async throws {
        continueAfterFailure = true  // Async tests stop by throwing instead.
        let app = try launch()
        try check(app.scrollViews["home"].waitForExistence(timeout: 15), "home")
        try await setPosition(0, of: "Long Movie")
        addTeardownBlock { @MainActor in try await self.setPosition(0, of: "Long Movie") }
        let item = try await itemID("Long Movie")

        app.open(URL(string: "quickav://item/\(item)?play=1")!)
        // The periodic save at 10 s shows that playback is running; 4 s later, Home.
        let periodic = try await waitForPosition(of: "Long Movie", atLeast: 10, timeout: 40)
        sleep(4)
        snapshot("playing", app)
        pressHome()
        sleep(3)
        app.terminate()

        let saved = try await position(of: "Long Movie")
        XCTAssertGreaterThanOrEqual(saved, periodic + 2, "saved on leaving the foreground")

        // Started again, the item offers to resume.
        app.launch()
        try check(app.scrollViews["home"].waitForExistence(timeout: 15), "home after relaunch")
        app.open(URL(string: "quickav://item/\(item)")!)
        try check(app.buttons["Resume"].waitForExistence(timeout: 15), "Resume after relaunch")
        snapshot("resume after relaunch", app)
    }

    /// Closing the player stops the video, also while it plays (decided 2026-12-22): the
    /// position is saved on closing, and no later saves come.
    @MainActor
    func testClosingThePlayerStopsTheVideo() async throws {
        continueAfterFailure = true  // Async tests stop by throwing instead.
        let app = try launch()
        try check(app.scrollViews["home"].waitForExistence(timeout: 15), "home")
        try await setPosition(0, of: "Long Movie")
        addTeardownBlock { @MainActor in try await self.setPosition(0, of: "Long Movie") }
        let item = try await itemID("Long Movie")

        app.open(URL(string: "quickav://item/\(item)?play=1")!)
        let periodic = try await waitForPosition(of: "Long Movie", atLeast: 10, timeout: 40)
        sleep(3)
        try leavePlayer(app)
        let closed = try await waitForPosition(of: "Long Movie", atLeast: periodic + 2, timeout: 5)
        snapshot("closed", app)
        sleep(12)  // Longer than the periodic save.
        let later = try await position(of: "Long Movie")
        XCTAssertEqual(later, closed, accuracy: 0.5, "no longer playing after closing")
    }

    /// A video that plays to its end closes the player by itself, back to its page, and is
    /// watched with no position left to resume.
    @MainActor
    func testVideoClosesAtItsEnd() async throws {
        continueAfterFailure = true  // Async tests stop by throwing instead.
        let app = try launch()
        try check(app.scrollViews["home"].waitForExistence(timeout: 15), "home")
        let item = try await itemID("Playback Clip")
        app.open(URL(string: "quickav://item/\(item)?play=1")!)
        sleep(6)
        snapshot("playing", app)
        try check(app.buttons["detail.play"].waitForNonExistence(timeout: 5) || !app.buttons["detail.play"].isHittable, "the player covers the page")
        let play = app.buttons["detail.play"]
        let closed = expectation(for: NSPredicate(format: "exists == true AND hittable == true"), evaluatedWith: play)
        await fulfillment(of: [closed], timeout: 20)
        snapshot("closed by itself", app)
        let position = try await position(of: "Playback Clip")
        XCTAssertLessThan(position, 1, "nothing to resume")
    }

    /// A long run on a real device (scripts/device-playback.sh): plays an item for minutes
    /// while the app logs position and decoded sound; the script judges the log.
    @MainActor
    func testLongPlaybackOnADevice() async throws {
        let environment = ProcessInfo.processInfo.environment
        guard let item = environment["QUICKAV_LONG_ITEM"], let seconds = environment["QUICKAV_LONG_SECONDS"].flatMap(UInt32.init) else {
            throw XCTSkip("only from scripts/device-playback.sh")
        }
        let app = XCUIApplication()
        app.launchArguments = ["-QuickAVServer", try XCTUnwrap(server), "-QuickAVProfile", "UITest", "-QuickAVPlaybackLog", "YES"]
        app.launch()
        try check(app.scrollViews["home"].waitForExistence(timeout: 30), "home")
        app.open(URL(string: "quickav://item/\(item)?play=1")!)
        sleep(seconds)
        snapshot("after \(seconds) s", app)
        app.terminate()
        // The device goes back to the server it is normally used with.
        if let usual = environment["QUICKAV_USUAL_SERVER"] {
            app.launchArguments = ["-QuickAVServer", usual]
            app.launch()
            sleep(5)
            app.terminate()
        }
    }

    /// Closes the video player (its close button; Menu on Apple TV, where a first press may
    /// only hide the controls) and waits for the detail page.
    @MainActor
    private func leavePlayer(_ app: XCUIApplication) throws {
        let play = app.buttons["detail.play"]
        #if os(tvOS)
        XCUIRemote.shared.press(.menu)
        if !play.waitForExistence(timeout: 3) { XCUIRemote.shared.press(.menu) }
        #else
        closePlayer(app)
        #endif
        try check(play.waitForExistence(timeout: 10), "the details after closing the player")
    }

    #if os(iOS)
    // Touch only: the player is closed with its close button.

    /// Turning the phone on pages with little and with much on them, and while a video plays:
    /// the app keeps answering and fills the screen. (Turning once froze the app for good,
    /// with the page partly off the screen, on pages about as tall as the phone is wide.)
    @MainActor
    func testTurningThePhone() async throws {
        continueAfterFailure = true  // Async tests stop by throwing instead.
        let device = XCUIDevice.shared
        let app = try launch()
        addTeardownBlock { @MainActor in device.orientation = .portrait }
        try check(app.scrollViews["home"].waitForExistence(timeout: 15), "home")
        let play = app.buttons["detail.play"]
        for title in ["Playback Clip", "Episode title", "Full Movie"] {
            app.open(URL(string: "quickav://item/\(try await itemID(title))")!)
            try check(play.waitForExistence(timeout: 10), "the page of \(title)")
            for turn in [UIDeviceOrientation.landscapeLeft, .portrait, .landscapeRight, .portrait] {
                try turnPhone(to: turn, app, "\(title)")
            }
            try check(play.isHittable, "\(title): Play is on the screen")
            if title != "Full Movie" { app.buttons["Done"].firstMatch.tap() }
        }
        play.tap()
        sleep(4)
        for turn in [UIDeviceOrientation.landscapeLeft, .portrait, .landscapeRight, .portrait] {
            try turnPhone(to: turn, app, "playing")
        }
        closePlayer(app)
        try check(play.waitForExistence(timeout: 10) && play.isHittable, "the page after closing")
        app.buttons["Done"].firstMatch.tap()

        // The music screen has two columns sideways, too.
        app.open(URL(string: "quickav://item/\(try await itemID("Track Three"))")!)
        try check(app.buttons["music.playPause"].waitForExistence(timeout: 10), "the music screen")
        for turn in [UIDeviceOrientation.landscapeLeft, .portrait, .landscapeRight, .portrait] {
            try turnPhone(to: turn, app, "music")
        }
        try check(app.buttons["Done"].firstMatch.isHittable, "the music screen answers")
    }

    /// Turns the phone and checks that the app's window turned with it.
    @MainActor
    private func turnPhone(to orientation: UIDeviceOrientation, _ app: XCUIApplication, _ name: String) throws {
        XCUIDevice.shared.orientation = orientation
        sleep(1)
        // The window gets its new size at the end of the turn. The largest one: while a video
        // plays on an iPad there is an empty window too.
        var size = CGSize.zero
        for _ in 0..<10 {
            size = app.windows.allElementsBoundByIndex.map(\.frame.size).max { $0.width * $0.height < $1.width * $1.height } ?? .zero
            if (size.width > size.height) == orientation.isLandscape { break }
            usleep(500_000)
        }
        try check((size.width > size.height) == orientation.isLandscape, "\(name): turned to \(orientation.rawValue), window \(size)")
        snapshot("\(name) \(orientation.rawValue)", app)
    }

    /// Choosing Last plays the last video, and only that: when it has played to its end, the
    /// video that becomes the last one does not start, and neither does anything else when
    /// another video is played and closed later.
    @MainActor
    func testLastStartsNothingAfterTheEnd() async throws {
        continueAfterFailure = true  // Async tests stop by throwing instead.
        let app = try launch()
        try check(app.scrollViews["home"].waitForExistence(timeout: 15), "home")
        try await setPosition(10, of: "Long Movie")
        try await Task.sleep(for: .seconds(1.5))  // The clip is the last one played.
        try await setPosition(6, of: "Playback Clip")
        addTeardownBlock { @MainActor in
            try await self.setPosition(0, of: "Long Movie")
            try await self.setPosition(0, of: "Playback Clip")
        }
        sleep(2)
        let last = tab("Last", in: app)
        try check(last.waitForExistence(timeout: 10), "Last tab")
        last.tap()
        sleep(20)  // Six seconds of video, then longer than the periodic save.
        snapshot("after the end", app)
        let clip = try await position(of: "Playback Clip")
        XCTAssertLessThan(clip, 1, "the clip played to its end")
        let untouched = try await position(of: "Long Movie")
        XCTAssertEqual(untouched, 10, accuracy: 0.5, "the next one did not start")
        try check(app.buttons["detail.play"].isHittable, "no player is open")

        // Another video, played over the visited Last tab and closed: it stays closed.
        let item = try await itemID("Long Movie")
        app.open(URL(string: "quickav://item/\(item)?play=1")!)
        _ = try await waitForPosition(of: "Long Movie", atLeast: 20, timeout: 40)
        try leavePlayer(app)
        sleep(2)
        let closed = try await position(of: "Long Movie")
        sleep(12)
        let later = try await position(of: "Long Movie")
        XCTAssertEqual(later, closed, accuracy: 0.5, "nothing plays after closing")
    }

    /// Home (Design.md §5.1): category tiles and no rows; Last plays the last item from its
    /// position; closing the player while it plays stops the video (decided 2026-12-22), and
    /// Last shows again, with no Current tile.
    @MainActor
    func testHome() async throws {
        continueAfterFailure = true  // Async tests stop by throwing instead.
        let app = try launch()
        try check(app.scrollViews["home"].waitForExistence(timeout: 15), "home")
        // Set once the profile exists; the server's state event refreshes Home.
        try await setPosition(10, of: "Long Movie")
        addTeardownBlock { @MainActor in try await self.setPosition(0, of: "Long Movie") }
        XCTAssertTrue(app.buttons["Movies"].exists)
        XCTAssertFalse(app.staticTexts["Recently Added"].exists)
        XCTAssertFalse(app.staticTexts["Continue Watching"].exists)
        let last = app.buttons["home.last"]
        try check(last.waitForExistence(timeout: 10), "Last tile")
        sleep(2)  // The frame at 10 s.
        snapshot("home last", app)

        last.tap()
        // The movie is a minute long: everything below happens well before its end.
        _ = try await waitForPosition(of: "Long Movie", atLeast: 20, timeout: 30)
        closePlayer(app)
        try check(last.waitForExistence(timeout: 10), "Last tile after closing while playing")
        XCTAssertFalse(app.buttons["home.current"].exists)
        snapshot("home after closing", app)
    }

    /// A show's page (Design.md §5.4.2) with the watched toggle, the next episode, the row
    /// and the seasons; a season's list with the sort and filter menu.
    @MainActor
    func testShowPage() throws {
        let app = try launch()
        XCTAssertTrue(app.scrollViews["home"].waitForExistence(timeout: 15))
        app.buttons["Shows"].firstMatch.tap()
        let show = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Test Show")).firstMatch
        XCTAssertTrue(show.waitForExistence(timeout: 10))
        XCTAssertTrue(app.buttons["list.sortFilter"].exists)
        show.tap()

        // The show page: everything unplayed at first.
        let watched = app.buttons["list.watched"]
        XCTAssertTrue(watched.waitForExistence(timeout: 10))
        XCTAssertTrue(app.buttons["next.play"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.scrollViews["episode.row"].exists || app.buttons["episode.card"].exists)
        XCTAssertTrue(app.staticTexts["Seasons"].exists)
        sleep(2)  // The frames.
        snapshot("show page", app)
        watched.tap()
        XCTAssertTrue(app.buttons["next.play"].waitForNonExistence(timeout: 5), "all watched: no next episode")
        XCTAssertTrue(watched.isSelected)
        watched.tap()
        XCTAssertTrue(app.buttons["next.play"].waitForExistence(timeout: 5))

        // A season's list, with the toggle and the sort and filter button.
        // By identifier: episode cards start with "Season 2 · Episode 5" too.
        app.buttons["show.season"].firstMatch.tap()
        XCTAssertTrue(app.buttons["list.sortFilter"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["list.watched"].exists)
        app.buttons["list.sortFilter"].tap()
        XCTAssertTrue(app.buttons["Episode"].waitForExistence(timeout: 5) || app.collectionViews.buttons["Episode"].exists)
        snapshot("season menu", app)
        app.buttons["Unwatched"].firstMatch.tap()
        app.buttons["list.sortFilter"].tap()
        XCTAssertTrue(app.buttons["Clear Filters"].waitForExistence(timeout: 5))
        app.buttons["Clear Filters"].tap()

    }

    /// A channel's page (Design.md §5.4.3): the watched toggle, the next episode, and "All
    /// Episodes" with the sort and filter button.
    @MainActor
    func testChannelPage() throws {
        let app = try launch()
        XCTAssertTrue(app.scrollViews["home"].waitForExistence(timeout: 15))
        app.buttons["Channels"].firstMatch.tap()
        let channel = app.buttons.matching(identifier: "list.sortFilter").firstMatch
        XCTAssertTrue(channel.waitForExistence(timeout: 10))
        let grid = app.scrollViews.buttons.allElementsBoundByIndex.filter { $0.identifier.isEmpty && !$0.label.isEmpty }
        XCTAssertFalse(grid.isEmpty)
        grid[0].tap()
        XCTAssertTrue(app.buttons["channel.allEpisodes"].waitForExistence(timeout: 10))
        snapshot("channel page", app)
        app.buttons["channel.allEpisodes"].tap()
        XCTAssertTrue(app.buttons["list.sortFilter"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["list.watched"].exists)
    }

    /// The detail page (Design.md §5.5.2, §5.5.5): title, length · genre · year, the Play
    /// line with watched and favourite icons, the info sheet with the stream tags, and a
    /// chapter that plays.
    @MainActor
    func testDetailPage() async throws {
        continueAfterFailure = true  // Async tests stop by throwing instead.
        let app = try launch()
        try check(app.scrollViews["home"].waitForExistence(timeout: 15), "home")
        try await setPosition(0, of: "Test Movie")
        addTeardownBlock { @MainActor in try await self.setPosition(0, of: "Test Movie") }
        app.open(URL(string: "quickav://item/\(try await itemID("Test Movie"))")!)

        try check(app.buttons["detail.play"].waitForExistence(timeout: 15), "Play")
        XCTAssertEqual(app.buttons["detail.play"].label, "Play")
        XCTAssertTrue(app.staticTexts["Test Movie"].exists)
        XCTAssertFalse(app.buttons["detail.startOver"].exists, "not started: no start over")
        sleep(1)
        snapshot("detail page", app)

        // Watched and favourite are icons that show their state.
        let watched = app.buttons["detail.watched"]
        watched.tap()
        try check(waitFor(watched, label: "Mark as Unwatched"), "watched")
        XCTAssertTrue(watched.isSelected)
        watched.tap()
        try check(waitFor(watched, label: "Mark as Watched"), "unwatched again")
        XCTAssertFalse(watched.isSelected)
        let favorite = app.buttons["detail.favorite"]
        favorite.tap()
        try check(waitFor(favorite, label: "Remove from Favorites"), "favourite")
        favorite.tap()
        try check(waitFor(favorite, label: "Add to Favorites"), "not favourite again")

        // The stream tags (the fixture is AVC with AAC audio): in layout A in the info
        // sheet, in layout B on the page itself.
        if app.buttons["detail.info"].exists {
            app.buttons["detail.info"].tap()
            // A link opens the page in a sheet of its own, which has a Done button too.
            let done = app.otherElements["detail.infoView"].buttons["Done"]
            try check(done.waitForExistence(timeout: 5), "info sheet")
            XCTAssertTrue(app.staticTexts["AVC"].exists)
            XCTAssertTrue(app.staticTexts["AAC"].exists)
            snapshot("info sheet", app)
            done.tap()
            try check(done.waitForNonExistence(timeout: 5), "info closed")
        } else {
            XCTAssertTrue(app.staticTexts["AVC"].exists, "layout B: tags on the page")
            XCTAssertTrue(app.staticTexts["AAC"].exists)
        }

        // Started elsewhere: the page follows, with Resume and Start Over.
        try await setPosition(1, of: "Test Movie")
        try check(app.buttons["detail.startOver"].waitForExistence(timeout: 10), "start over once started")
        XCTAssertEqual(app.buttons["detail.play"].label, "Resume")
        snapshot("detail page started", app)

        // A chapter plays: the fixture is 2 s long, so it plays to the end, the player closes
        // by itself, and the page shows the movie as watched.
        app.buttons["detail.chapter"].firstMatch.tap()
        sleep(5)
        try check(app.buttons["Close Button"].waitForNonExistence(timeout: 10), "the player closed at the end")
        try check(waitFor(app.buttons["detail.watched"], label: "Mark as Unwatched"), "played to the end")
        XCTAssertEqual(app.buttons["detail.play"].label, "Play", "watched: played from the start")
    }

    /// Waits up to five seconds for an element's label.
    @MainActor
    private func waitFor(_ element: XCUIElement, label: String) -> Bool {
        let predicate = NSPredicate(format: "label == %@", label)
        return XCTWaiter().wait(for: [expectation(for: predicate, evaluatedWith: element)], timeout: 5) == .completed
    }

    /// Shows the player's controls with a tap above the centre (which is play/pause).
    @MainActor
    private func showPlayerControls(_ app: XCUIApplication) {
        let close = app.buttons["Close Button"]
        if !close.isHittable {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3)).tap()
        }
        _ = close.waitForExistence(timeout: 5)
    }

    /// Closes the video player with its close button.
    @MainActor
    private func closePlayer(_ app: XCUIApplication) {
        showPlayerControls(app)
        app.buttons["Close Button"].tap()
    }
    #endif

    /// The app is in the background (or the device asleep) while another device watches:
    /// back in the foreground, the open screen shows the new state.
    @MainActor
    func testReturningFromBackgroundCatchesUp() async throws {
        continueAfterFailure = true  // Async tests stop by throwing instead.
        let app = try launch()
        try check(app.scrollViews["home"].waitForExistence(timeout: 15), "home")
        try await setPosition(0, of: "Long Movie")
        addTeardownBlock { @MainActor in try await self.setPosition(0, of: "Long Movie") }
        let item = try await itemID("Long Movie")
        app.open(URL(string: "quickav://item/\(item)")!)
        try check(app.buttons["Play"].waitForExistence(timeout: 15), "details with Play")

        pressHome()
        sleep(5)
        try await setPosition(20, of: "Long Movie")
        app.activate()
        try check(app.buttons["Resume"].waitForExistence(timeout: 10), "Resume after returning")
        snapshot("after background", app)
    }

    /// Playing a music track (ALAC) from a link opens its music screen, playing.
    @MainActor
    func testPlayMusic() async throws {
        continueAfterFailure = true  // Async tests stop by throwing instead.
        let app = try launch()
        try check(app.scrollViews["home"].waitForExistence(timeout: 15), "home")
        let item = try await itemID("Track Three")
        app.open(URL(string: "quickav://item/\(item)?play=1")!)
        let toggle = app.buttons["music.playPause"].firstMatch
        try check(toggle.waitForExistence(timeout: 15), "music screen")
        XCTAssertTrue(app.staticTexts["Test Artist"].exists)
        snapshot("music playing", app)
        // The track is half a second long: at the end of the queue the button offers Play.
        let ended = expectation(for: NSPredicate(format: "label == %@", "Play"), evaluatedWith: toggle)
        await fulfillment(of: [ended], timeout: 10)
    }

    /// Playing, then Home, then back: playback continues where it was (the system pauses
    /// video in the background). Positions saved on leaving the foreground show it.
    @MainActor
    func testPlaybackContinuesAfterReturning() async throws {
        continueAfterFailure = true  // Async tests stop by throwing instead.
        let app = try launch()
        try check(app.scrollViews["home"].waitForExistence(timeout: 15), "home")
        try await setPosition(0, of: "Long Movie")
        addTeardownBlock { @MainActor in try await self.setPosition(0, of: "Long Movie") }
        let item = try await itemID("Long Movie")
        app.open(URL(string: "quickav://item/\(item)?play=1")!)
        _ = try await waitForPosition(of: "Long Movie", atLeast: 10, timeout: 40)

        pressHome()
        sleep(3)
        let left = try await position(of: "Long Movie")
        app.activate()
        sleep(8)
        pressHome()
        sleep(3)
        let again = try await position(of: "Long Movie")
        XCTAssertGreaterThanOrEqual(again, left + 4, "playing again after returning")
        app.activate()
    }

    /// Presses the Home button (Siri Remote on Apple TV).
    @MainActor
    private func pressHome() {
        #if os(tvOS)
        XCUIRemote.shared.press(.home)
        #else
        XCUIDevice.shared.press(.home)
        #endif
    }
    #endif

    #if os(macOS)
    /// Quitting with Cmd-Q during playback saves the position before the app exits.
    @MainActor
    func testQuittingSavesPosition() async throws {
        continueAfterFailure = true  // Async tests stop by throwing instead.
        let app = try launch()
        try check(app.scrollViews["home"].waitForExistence(timeout: 15), "home")
        try await setPosition(0, of: "Long Movie")
        addTeardownBlock { @MainActor in try await self.setPosition(0, of: "Long Movie") }
        let item = try await itemID("Long Movie")

        app.open(URL(string: "quickav://item/\(item)?play=1")!)
        let periodic = try await waitForPosition(of: "Long Movie", atLeast: 10, timeout: 40)
        sleep(4)
        app.typeKey("q", modifierFlags: .command)
        try check(app.wait(for: .notRunning, timeout: 10), "quit")
        let saved = try await position(of: "Long Movie")
        XCTAssertGreaterThanOrEqual(saved, periodic + 2, "saved before quitting")
    }
    #endif

    /// A step that later steps depend on: records a failure and ends the test by throwing
    /// (`continueAfterFailure = false` cannot stop async tests).
    private func check(_ condition: Bool, _ step: String) throws {
        struct StepFailed: Error, CustomStringConvertible {
            /// The step.
            let description: String
        }
        if !condition { throw StepFailed(description: "step failed: \(step)") }
    }

    /// Waits until the server has a position of at least `seconds` for the item, and
    /// returns it.
    @MainActor
    private func waitForPosition(of title: String, atLeast seconds: Double, timeout: Double) async throws -> Double {
        let deadline = Date.now.addingTimeInterval(timeout)
        while Date.now < deadline {
            let current = try await position(of: title)
            if current >= seconds { return current }
            try await Task.sleep(for: .milliseconds(500))
        }
        try check(false, "position of \(title) reached \(seconds) s")
        return 0
    }

    // MARK: Server helpers

    /// Saves a screenshot of the whole screen (outside the app) in the test results.
    @MainActor
    private func snapshot(_ name: String) {
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    /// A list entry with an ID and a name or title.
    private struct Entry: Decodable {
        /// The ID.
        let id: Int
        /// A profile's name.
        let name: String?
        /// An item's title.
        let title: String?
    }

    /// The server's API base URL.
    @MainActor
    private func api() throws -> URL {
        try XCTUnwrap(URL(string: "http://\(try XCTUnwrap(server))/api/v1/"))
    }

    /// The ID of the item with this title.
    @MainActor
    private func itemID(_ title: String) async throws -> Int {
        let url = try api().appending(path: "search").appending(queryItems: [URLQueryItem(name: "q", value: title)])
        let (data, _) = try await URLSession.shared.data(from: url)
        return try XCTUnwrap(try JSONDecoder().decode([Entry].self, from: data).first { $0.title == title }).id
    }

    /// The ID of the test profile (created by `launch()`).
    @MainActor
    private func profileID(_ name: String = "UITest") async throws -> Int {
        let (data, _) = try await URLSession.shared.data(from: try api().appending(path: "profiles"))
        return try XCTUnwrap(try JSONDecoder().decode([Entry].self, from: data).first { $0.name == name }).id
    }

    /// The URL of the test profile's state for an item.
    @MainActor
    private func stateURL(_ title: String) async throws -> URL {
        let profile = try await profileID()
        let item = try await itemID(title)
        return try api().appending(path: "profiles/\(profile)/items/\(item)/state")
    }

    /// Sets the test profile's playback position for an item through the server's API (a
    /// position above zero puts it in Continue Watching).
    @MainActor
    private func setPosition(_ seconds: Double, of title: String) async throws {
        var request = URLRequest(url: try await stateURL(title))
        request.httpMethod = "PUT"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = Data(#"{"positionSeconds": \#(seconds), "watched": false}"#.utf8)
        let (_, response) = try await URLSession.shared.data(for: request)
        XCTAssertEqual((response as? HTTPURLResponse)?.statusCode, 200)
    }

    /// The test profile's saved playback position for an item.
    @MainActor
    private func position(of title: String) async throws -> Double {
        /// The part of the state that matters here.
        struct State: Decodable {
            /// Resume position in seconds.
            let positionSeconds: Double
        }
        let (data, _) = try await URLSession.shared.data(from: try await stateURL(title))
        return try JSONDecoder().decode(State.self, from: data).positionSeconds
    }
}

#if os(iOS)
extension XCUIElement {
    /// Replaces a text field's contents.
    func clearAndType(_ text: String) {
        tap()
        if let current = value as? String, !current.isEmpty {
            typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: current.count))
        }
        typeText(text)
    }
}
#endif
