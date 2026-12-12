import XCTest

final class CoreTests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    /// The app on folders of this test's own, with what these tests drive below it
    /// (`Hooks` of the app).
    private func launched() -> XCUIApplication {
        launched(hooks: true)
    }

    /// The app shows the word the core has for it (`notes_core::i18n::tr`, through
    /// `welcome` of `notes-ios`), and git was set up without a complaint (`start`).
    func testTheGreetingComesFromRust() {
        let app = launched()

        let welcome = app.staticTexts["welcome"]
        XCTAssertTrue(welcome.waitForExistence(timeout: 30))
        XCTAssertEqual(welcome.label, "Welcome")
        XCTAssertFalse(app.alerts.firstMatch.exists)
    }

    /// The core runs on its thread: a command makes and opens a vault (`NotesApp.run`),
    /// the listener hears which note it shows first (`Effect.opened`, on the core's
    /// thread, handed to the main actor), and the getters tell the vault and its tab
    /// (`NotesApp.vaults`, `NotesApp.tabs`).
    func testACommandAnEffectAndAGetter() {
        let app = launched()

        XCTAssertTrue(app.buttons["create-vault"].waitForExistence(timeout: 30))
        XCTAssertFalse(app.staticTexts["vault"].exists)
        createVault(app)

        let vault = app.staticTexts["vault"]
        XCTAssertTrue(vault.waitForExistence(timeout: 30))
        XCTAssertEqual(vault.label, "Notes")
        XCTAssertEqual(app.staticTexts["tab"].label, "Welcome")
        let opened = app.staticTexts["opened"]
        let heard = NSPredicate(format: "label == %@", "Welcome.md")
        wait(for: [expectation(for: heard, evaluatedWith: opened)], timeout: 30)
    }

    /// A document goes the same way: a command makes a canvas and shows it
    /// (`Command.newCanvas`), an operation adds a card to it (`NotesApp.canvasDo`), and the
    /// getter tells the card (`NotesApp.canvas`).
    func testACanvasIsMadeChangedAndRead() {
        let app = launched()

        createVault(app)
        let canvas = app.buttons["canvas"]
        XCTAssertTrue(canvas.waitForExistence(timeout: 30))
        canvas.tap()

        let cards = app.staticTexts["cards"]
        XCTAssertTrue(cards.waitForExistence(timeout: 30))
        XCTAssertEqual(cards.label, "Card 😀")
        XCTAssertEqual(app.staticTexts["tab"].label, "Untitled")
    }

    /// Git from end to end without a network: the vault becomes a repository
    /// (`Command.gitInit`), is committed once git was told who commits
    /// (`GitOutcome.needsIdentity`, `Command.gitIdentity`), and the history of its note
    /// is read back (`NotesApp.gitLog`) — each step begun by what the listener heard.
    /// An SSH remote is refused in the core's words: git speaks `https://` alone here.
    func testAVaultIsCommittedAndItsHistoryRead() {
        let app = launched()

        createVault(app)
        let git = app.buttons["git"]
        XCTAssertTrue(git.waitForExistence(timeout: 30))
        git.tap()

        let log = app.staticTexts["log"]
        let read = NSPredicate(format: "label == %@", "Erste Fassung ✓")
        wait(for: [expectation(for: read, evaluatedWith: log)], timeout: 60)
        let refused = app.staticTexts["refused"]
        XCTAssertTrue(refused.waitForExistence(timeout: 30))
        XCTAssertEqual(refused.label, "Only https:// addresses can be used as a remote here: SSH remotes are not available on this system.")
    }

    /// A file that is no note: an SVG in the vault is known as one, has a path only
    /// inside the vault, and comes through as pixels (`NotesApp.picture`), drawn at the
    /// size asked for, its text with a font of the system.
    func testAnSVGComesThroughAsPixels() {
        let app = launched()

        createVault(app)
        let picture = app.buttons["picture"]
        XCTAssertTrue(picture.waitForExistence(timeout: 30))
        picture.tap()

        let drawn = app.staticTexts["drawn"]
        XCTAssertTrue(drawn.waitForExistence(timeout: 30))
        XCTAssertEqual(drawn.label, "160×80 of 80×40, 255,0,0,255, text drawn")
    }

    /// A file that was written behind the app's back while it was typed into here is asked
    /// about (`Effect.conflict`, as an alert), and the answer is the core's to act on
    /// (`NotesApp.answerConflict`): the note shows what its file holds (`Effect.noteReloaded`).
    func testAConflictIsAskedAndAnswered() {
        let app = launched()

        createVault(app)
        let elsewhere = app.buttons["elsewhere"]
        XCTAssertTrue(elsewhere.waitForExistence(timeout: 30))
        elsewhere.tap()

        let asked = app.alerts["File changed on disk"]
        XCTAssertTrue(asked.waitForExistence(timeout: 30))
        asked.buttons["Reload"].tap()
        XCTAssertTrue(asked.waitForNonExistence(timeout: 30))
        app.buttons["tree-Welcome.md"].tap()
        source(app)
        let text = app.textViews["note-text"]
        XCTAssertTrue(text.waitForExistence(timeout: 30))
        XCTAssertEqual(text.value as? String, "written elsewhere\n")
    }

    /// The Keychain keeps a secret and gives it back (`keychainCheck` of `notes-ios`: the
    /// store a sign-in at a git remote is kept in): written under a name of this test's
    /// own, read back and removed.
    func testTheKeychainKeepsASecret() {
        let app = launched()

        let check = app.buttons["keychain-check"]
        XCTAssertTrue(check.waitForExistence(timeout: 30))
        check.tap()
        let keychain = app.staticTexts["keychain"]
        XCTAssertTrue(keychain.waitForExistence(timeout: 30))
        XCTAssertEqual(keychain.label, "kept")
    }
}
