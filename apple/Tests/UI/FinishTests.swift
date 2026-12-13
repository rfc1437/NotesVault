import XCTest

/// What A11 of IPHONEPLAN.md added: the sidebars of an iPad as they were left, the keys of
/// the core's list and where the palette shows them, and `notesvault://` links.
final class FinishTests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    override func tearDown() {
        XCUIDevice.shared.orientation = .portrait
    }

    /// The palette copies the link of the file shown and shows the keys of its commands;
    /// the link, opened as the system opens one, shows its file again.
    func testALinkIsCopiedAndFollowedAndThePaletteShowsKeys() {
        let app = launched(hooks: true)
        createVault(app)
        app.buttons["tree-Welcome.md"].tap()
        shows(app, "Welcome")

        app.buttons["palette"].tap()
        pick(app, "Copy NotesVault", "Copy NotesVault URL")
        let read = app.buttons["pasteboard"]
        XCTAssertTrue(read.waitForExistence(timeout: 30))
        read.tap()
        let copied = app.staticTexts["pasteboard-text"]
        XCTAssertTrue(copied.waitForExistence(timeout: 30))
        let link = copied.label
        XCTAssertEqual(link, "notesvault://open?vault=Notes&file=Welcome&exact=Welcome.md")

        // (a command of the core with its keys beside its name; it makes a note)
        app.buttons["palette"].tap()
        pick(app, "Create new note", "Create new note", told: "⌘N")
        shows(app, "Untitled")

        XCUIDevice.shared.system.open(URL(string: link)!)
        shows(app, "Welcome")
    }

    /// On an iPad on its side the file tree is beside the file from the start; the
    /// inspector is where it was left when the app is started again; a key of the core's
    /// list does what the palette's row of its name does.
    func testAnIPadKeepsItsSidebarsAndHasTheKeysOfTheCore() throws {
        try XCTSkipUnless(onAnIPad, "the sidebars are beside the file on an iPad alone")
        XCUIDevice.shared.orientation = .landscapeLeft
        let folders = ownFolders()
        var app = launched(folders: folders)
        createVault(app)
        app.buttons["tree-Welcome.md"].tap()
        shows(app, "Welcome")
        XCTAssertTrue(app.buttons["tree-Welcome.md"].isHittable)
        let inspector = app.buttons["inspector-property-add"]
        XCTAssertFalse(inspector.exists)
        app.buttons["inspector-toggle"].tap()
        XCTAssertTrue(inspector.waitForExistence(timeout: 30))

        XCUIDevice.shared.press(.home)
        XCTAssertTrue(app.wait(for: .runningBackground, timeout: 30))
        sleep(2)
        app.terminate()
        app = launched(folders: folders)
        shows(app, "Welcome")
        XCTAssertTrue(app.buttons["inspector-property-add"].waitForExistence(timeout: 30))
        XCTAssertTrue(app.buttons["tree-Welcome.md"].isHittable)
        // (put away, it stays away)
        app.buttons["inspector-toggle"].tap()
        XCTAssertTrue(app.buttons["inspector-property-add"].waitForNonExistence(timeout: 30))
        XCUIDevice.shared.press(.home)
        XCTAssertTrue(app.wait(for: .runningBackground, timeout: 30))
        app.terminate()
        app = launched(folders: folders)
        shows(app, "Welcome")
        XCTAssertTrue(app.buttons["tree-Welcome.md"].isHittable)
        XCTAssertFalse(app.buttons["inspector-property-add"].exists)

        // ⌘T: a new tab (a key with a modifier now and then arrives without it)
        let second = app.buttons["tab-1"]
        for _ in 0..<5 where !second.exists {
            app.typeKey("t", modifierFlags: .command)
            _ = second.waitForExistence(timeout: 5)
        }
        XCTAssertTrue(second.exists)
    }
}
