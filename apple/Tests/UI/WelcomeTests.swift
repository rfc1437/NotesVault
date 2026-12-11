import XCTest

final class WelcomeTests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    /// The app shows the word the core has for it (`notes_core::i18n::tr`, through
    /// `welcome` of `notes-ios`), and git was set up without a complaint (`start`).
    func testTheGreetingComesFromRust() {
        let app = XCUIApplication()
        app.launch()

        let welcome = app.staticTexts["welcome"]
        XCTAssertTrue(welcome.waitForExistence(timeout: 30))
        XCTAssertEqual(welcome.label, "Welcome")
        XCTAssertFalse(app.staticTexts["problem"].exists)
    }
}
