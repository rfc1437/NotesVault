import XCTest

final class CoreTests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    /// The app with a data folder and a Documents folder of this test's own, inside its
    /// container and new for each run: never a vault of a user's.
    private func launched() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchEnvironment["NOTESVAULT_TEST_FOLDERS"] = "uitest-\(UUID().uuidString)"
        app.launch()
        return app
    }

    /// The app shows the word the core has for it (`notes_core::i18n::tr`, through
    /// `welcome` of `notes-ios`), and git was set up without a complaint (`start`).
    func testTheGreetingComesFromRust() {
        let app = launched()

        let welcome = app.staticTexts["welcome"]
        XCTAssertTrue(welcome.waitForExistence(timeout: 30))
        XCTAssertEqual(welcome.label, "Welcome")
        XCTAssertFalse(app.staticTexts["problem"].exists)
    }

    /// The core runs on its thread: a command makes and opens a vault (`NotesApp.run`),
    /// the listener hears which note it shows first (`Effect.opened`, on the core's
    /// thread, handed to the main actor), and the getters tell the vault and its tab
    /// (`NotesApp.vaults`, `NotesApp.tabs`).
    func testACommandAnEffectAndAGetter() {
        let app = launched()

        let create = app.buttons["create"]
        XCTAssertTrue(create.waitForExistence(timeout: 30))
        XCTAssertFalse(app.staticTexts["vault"].exists)
        create.tap()

        let vault = app.staticTexts["vault"]
        XCTAssertTrue(vault.waitForExistence(timeout: 30))
        XCTAssertEqual(vault.label, "Notes")
        XCTAssertEqual(app.staticTexts["tab"].label, "Welcome")
        let opened = app.staticTexts["opened"]
        let heard = NSPredicate(format: "label == %@", "Welcome.md")
        wait(for: [expectation(for: heard, evaluatedWith: opened)], timeout: 30)
    }
}
