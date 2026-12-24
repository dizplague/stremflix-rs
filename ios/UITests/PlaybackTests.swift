import XCTest

/// Runs against test-addon on the Mac: `cargo run -p test-addon -- --media-dir demo-media/addon --seed`.
final class PlaybackTests: XCTestCase {
    private let app = XCUIApplication()

    override func setUp() {
        continueAfterFailure = false
        app.launch()
    }

    private func shot(_ name: String) {
        let a = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        (a.name, a.lifetime) = (name, .keepAlways)
        add(a)
    }

    private func wait(_ e: XCUIElement, _ seconds: Double = 30, line: UInt = #line) {
        if !e.waitForExistence(timeout: seconds) {
            shot("failed")
            XCTFail("missing: \(e)", line: line)
        }
    }

    /// Plays until the clock moves, then closes the player.
    private func watch(_ stream: String) {
        let row = app.buttons.containing(NSPredicate(format: "label CONTAINS %@", stream)).firstMatch
        wait(row)
        row.tap()
        let clock = app.staticTexts["position"]
        wait(clock)
        let moving = expectation(for: NSPredicate { _, _ in clock.exists && !["0:00", "0:01"].contains(clock.label) }, evaluatedWith: nil)
        let result = XCTWaiter.wait(for: [moving], timeout: 60)
        shot("playing \(stream)")
        XCTAssertEqual(result, .completed, "\(stream) doesn't play")
        if !app.buttons["Close"].exists { app.tap() }
        app.buttons["Close"].tap()
        wait(row)
    }

    func testInstallBrowsePlayAndResume() {
        wait(app.tabBars.buttons["Addons"])
        app.tabBars.buttons["Addons"].tap()
        let field = app.textFields["addonURL"]
        wait(field)
        field.tap()
        field.typeText("http://127.0.0.1:7070/manifest.json\n")
        wait(app.staticTexts["Test Addon"])
        shot("addons")

        app.tabBars.buttons["Home"].tap()
        wait(app.buttons["Test Pattern"])
        shot("home")
        app.buttons["Test Pattern"].tap()
        watch("(HTTP)")
        shot("detail")
        watch("(torrent)")

        app.navigationBars.buttons.firstMatch.tap()
        wait(app.buttons["Resume Test Pattern"])
        shot("continue watching")
    }
}
