import XCTest

/// The shell of the app (A1 of IPHONEPLAN.md), as a user drives it: vaults, the file tree,
/// tabs, the palette and the quick switcher, the settings, messages, and what is kept when
/// the app is left.
final class ShellTests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    override func tearDown() {
        // (the pictures of an iPad are taken with it on its side)
        XCUIDevice.shared.orientation = .portrait
    }

    /// A vault is made, another beside it, the first switched back to, the second
    /// forgotten: its folder stays in Documents, is offered as one to open, and is a vault
    /// again once it is (as a folder copied in with the Files app is found).
    func testVaultsAreMadeSwitchedForgottenAndFound() {
        let app = launched()
        XCTAssertEqual(app.staticTexts["welcome"].label, "Welcome")
        createVault(app, "Notes")

        app.buttons["vaults"].tap()
        createVault(app, "Second")

        app.buttons["vaults"].tap()
        let notes = app.buttons["vault-Notes"]
        XCTAssertTrue(notes.waitForExistence(timeout: 30))
        notes.tap()
        XCTAssertTrue(app.navigationBars["Notes"].waitForExistence(timeout: 30))

        app.buttons["vaults"].tap()
        let second = app.buttons["vault-Second"]
        XCTAssertTrue(second.waitForExistence(timeout: 30))
        XCTAssertFalse(app.buttons["folder-Second"].exists)
        second.swipeLeft()
        app.buttons["Forget"].tap()
        let folder = app.buttons["folder-Second"]
        XCTAssertTrue(folder.waitForExistence(timeout: 30))
        XCTAssertFalse(second.exists)
        folder.tap()
        XCTAssertTrue(app.navigationBars["Second"].waitForExistence(timeout: 30))
        app.buttons["vaults"].tap()
        XCTAssertTrue(second.waitForExistence(timeout: 30))
    }

    /// The file tree: a folder and a note are made, renamed, the note moved into the
    /// folder, bookmarked and put into the trash; what the core refuses is said.
    func testTheTreeMakesRenamesMovesBookmarksAndTrashes() {
        let app = launched()
        createVault(app)

        app.buttons["new-folder"].tap()
        menu(app, "tree-Untitled folder", "Rename…")
        answer(app, "Box")
        XCTAssertTrue(app.buttons["tree-Box"].waitForExistence(timeout: 30))

        app.buttons["new-note"].tap()
        shows(app, "Untitled")
        showTree(app)
        menu(app, "tree-Untitled.md", "Rename…")
        answer(app, "Plan")
        menu(app, "tree-Plan.md", "Move file to…")
        pick(app, "bo", "Box")
        let moved = app.buttons["tree-Box/Plan.md"]
        XCTAssertTrue(moved.waitForExistence(timeout: 30))
        XCTAssertFalse(app.buttons["tree-Plan.md"].exists)

        // a folder closes over its files, and opens again
        app.buttons["tree-Box"].tap()
        XCTAssertTrue(moved.waitForNonExistence(timeout: 30))
        app.buttons["tree-Box"].tap()
        XCTAssertTrue(moved.waitForExistence(timeout: 30))

        menu(app, "tree-Box/Plan.md", "Bookmark")
        let bookmark = app.buttons["bookmark-Box/Plan.md"]
        XCTAssertTrue(bookmark.waitForExistence(timeout: 30))
        XCTAssertEqual(bookmark.label, "Plan")
        menu(app, "tree-Box/Plan.md", "Remove bookmark")
        XCTAssertTrue(bookmark.waitForNonExistence(timeout: 30))

        // a name that is taken: the core says no, and the app says so
        menu(app, "tree-Box/Plan.md", "Move file to…")
        pick(app, "", "/")
        menu(app, "tree-Plan.md", "Rename…")
        answer(app, "Welcome")
        let refused = app.alerts.element(matching: NSPredicate(format: "label CONTAINS %@", "could not be moved"))
        XCTAssertTrue(refused.waitForExistence(timeout: 30))
        refused.buttons["OK"].tap()
        XCTAssertTrue(refused.waitForNonExistence(timeout: 30))

        menu(app, "tree-Plan.md", "Delete")
        let asked = app.alerts["Move “Plan.md” to the vault's trash?"]
        XCTAssertTrue(asked.waitForExistence(timeout: 30))
        asked.buttons["Delete"].tap()
        XCTAssertTrue(app.buttons["tree-Plan.md"].waitForNonExistence(timeout: 30))
        XCTAssertTrue(app.buttons["tree-Welcome.md"].exists)
    }

    /// A note is opened by the quick switcher, the way back and forward is the core's, the
    /// palette runs a command of the core (a new tab) and one the app asks for (the
    /// settings), tabs are taken and closed, the words follow the language, and the quick
    /// switcher makes a note.
    func testTabsTheWayBackThePaletteAndTheSwitcher() {
        let app = launched()
        createVault(app)

        app.buttons["new-note"].tap()
        shows(app, "Untitled")
        XCTAssertFalse(app.buttons["forward"].isEnabled)
        app.buttons["switcher"].tap()
        pick(app, "welc", "Welcome", told: "Welcome.md")
        shows(app, "Welcome")
        app.buttons["back"].tap()
        shows(app, "Untitled")
        app.buttons["forward"].tap()
        shows(app, "Welcome")

        // (the new note came in a tab of its own, beside the one of the vault's first note)
        app.buttons["palette"].tap()
        pick(app, "new tab", "New tab")
        shows(app, "New tab")
        showTabs(app)
        XCTAssertTrue(app.buttons["tab-2"].exists)
        XCTAssertEqual([0, 1, 2].map { app.buttons["tab-\($0)"].label }, ["Welcome", "Untitled", "New tab"])
        app.buttons["tab-1"].tap()
        shows(app, "Untitled")
        showTabs(app)
        app.buttons["tab-close-2"].tap()
        XCTAssertTrue(app.buttons["tab-2"].waitForNonExistence(timeout: 30))
        if app.buttons["Done"].exists {
            app.buttons["Done"].tap()
        }

        app.buttons["palette"].tap()
        pick(app, "settings", "Open settings")
        let done = app.buttons["settings-done"]
        XCTAssertTrue(done.waitForExistence(timeout: 30))
        XCTAssertTrue(app.switches["pref-smart-quotes"].exists)

        // another language: every word is the core's, here and behind the settings
        app.buttons["pref-language"].tap()
        app.buttons["Deutsch"].tap()
        XCTAssertTrue(app.navigationBars["Einstellungen"].waitForExistence(timeout: 30))
        done.tap()
        XCTAssertTrue(app.buttons["palette"].waitForExistence(timeout: 30))
        XCTAssertEqual(app.buttons["palette"].label, "Befehlspalette")

        // Return in the quick switcher makes the note that is not there
        app.buttons["switcher"].tap()
        let field = app.searchFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 30))
        field.tap()
        field.typeText("Fresh idea\n")
        shows(app, "Fresh idea")
    }

    /// A setting is changed and kept; a note is typed into and the app left: the app that
    /// is started next shows the note with what was typed. That it shows that note is the
    /// save made when the app went to the background (the tabs are saved then alone); the
    /// text the core saves shortly after the last keystroke as well, so it does not tell.
    func testASettingAndWhatWasTypedAreKeptWhenTheAppIsLeft() {
        let folders = ownFolders()
        var app = launched(folders: folders)
        createVault(app)

        app.buttons["settings"].tap()
        var quotes = app.switches["pref-smart-quotes"]
        XCTAssertTrue(quotes.waitForExistence(timeout: 30))
        XCTAssertEqual(quotes.value as? String, "0")
        quotes.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.5)).tap()
        XCTAssertEqual(quotes.value as? String, "1")
        app.buttons["settings-done"].tap()

        app.buttons["new-note"].tap()
        shows(app, "Untitled")
        source(app)
        var text = app.textViews["note-text"]
        XCTAssertTrue(text.waitForExistence(timeout: 30))
        text.tap()
        text.typeText("kept when the app was left")
        XCUIDevice.shared.press(.home)
        XCTAssertTrue(app.wait(for: .runningBackground, timeout: 30))
        // (the save is made inside a background task: a moment for it, then the end
        // without another word, as the system ends an app. By then the text would be
        // saved by the core's own timing too; the tab that is shown is not)
        sleep(2)
        app.terminate()

        app = launched(folders: folders)
        shows(app, "Untitled")
        text = app.textViews["note-text"]
        XCTAssertTrue(text.waitForExistence(timeout: 30))
        XCTAssertEqual(text.value as? String, "kept when the app was left")
        showTree(app)
        app.buttons["settings"].tap()
        quotes = app.switches["pref-smart-quotes"]
        XCTAssertTrue(quotes.waitForExistence(timeout: 30))
        XCTAssertEqual(quotes.value as? String, "1")
    }

    /// The pictures of `docs/advanced/iphone.md`, taken where the run names a folder for
    /// them (`NOTESVAULT_SHOTS`; `apple/sim.bash` hands it on).
    func testThePicturesOfTheDocumentation() throws {
        guard let shots = ProcessInfo.processInfo.environment["NOTESVAULT_SHOTS"] else {
            throw XCTSkip("no folder for the pictures is named (NOTESVAULT_SHOTS)")
        }
        let device = onAnIPad ? "ipad" : "iphone"
        let shoot = { (name: String) in
            // (what moves has come to rest)
            sleep(1)
            // (drawn upright, as the device is held, at two pixels a point)
            let seen = XCUIScreen.main.screenshot().image
            let format = UIGraphicsImageRendererFormat()
            format.scale = ProcessInfo.processInfo.environment["NOTESVAULT_SHOTS_WHOLE"] == nil ? 2 : UIScreen.main.scale
            let upright = UIGraphicsImageRenderer(size: seen.size, format: format).pngData { _ in seen.draw(at: .zero) }
            try upright.write(to: URL(fileURLWithPath: shots).appendingPathComponent("ios-\(device)-\(name).png"))
        }
        if onAnIPad {
            XCUIDevice.shared.orientation = .landscapeLeft
        }
        // (a vault as it is copied in with the Files app: a note with something of
        // every kind to read, and a few around it)
        let garden = """
            ---
            tags: [garden, plan]
            status: growing
            ---
            # Garden planner

            What goes where this year. The books are on the [[Reading list]], the rest under #garden.

            ## This week
            - [x] Order the seeds
            - [ ] Build the raised bed
            - [ ] Ask the neighbours about **compost**

            > [!tip] Rule of thumb
            > Sow after the last frost, ==never before==.

            ## Beds
            | Bed | Crop | Sown |
            | --- | --- | --- |
            | North | Beans | May |
            | South | Tomatoes | April |

            ```mermaid
            graph LR
              A[Sow] --> B{Frost?}
              B -->|no| C(Plant out)
            ```

            ![[beds.svg]]

            """
        let beds = """
            <svg xmlns="http://www.w3.org/2000/svg" width="320" height="120">
            <rect width="320" height="120" rx="8" fill="#e8f1e4"/>
            <rect x="16" y="16" width="136" height="88" rx="6" fill="#7fb069"/>
            <rect x="168" y="16" width="136" height="88" rx="6" fill="#d9773c"/>
            <text x="84" y="66" font-size="18" font-family="sans-serif" text-anchor="middle" fill="#fff">North</text>
            <text x="236" y="66" font-size="18" font-family="sans-serif" text-anchor="middle" fill="#fff">South</text>
            </svg>
            """
        let files = [
            "Notes/Welcome.md": "# Welcome\n\nStart with the [[Garden planner]].\n",
            "Notes/Projects/Garden planner.md": garden,
            "Notes/Projects/beds.svg": beds,
            "Notes/Reading list.md": "# Reading list\n\n- [ ] The Well-Tempered Garden\n\nFor the [[Garden planner]].\n",
            "Notes/Journal/2026-12-12.md": "Sowed the beans: [[Garden planner#This week]].\n",
        ]
        let folders = ownFolders()
        var app = launched(folders: folders, files: files)
        openFolder(app, "Notes")
        menu(app, "tree-Projects/Garden planner.md", "Bookmark")
        read(app, "Projects/Garden planner.md", title: "Garden planner")
        // (started anew, the app shows the note it was left in, as it was shown)
        XCUIDevice.shared.press(.home)
        XCTAssertTrue(app.wait(for: .runningBackground, timeout: 30))
        app.terminate()
        app = launched(folders: folders)
        shows(app, "Garden planner")
        XCTAssertTrue(app.scrollViews["reading"].waitForExistence(timeout: 30))
        if onAnIPad {
            try shoot("main")
        } else {
            try shoot("note")
            // (further down: the table, the chart and the picture)
            reach(app, app.images["beds.svg"])
            try shoot("blocks")
        }
        // the note as it is written, with a task begun below the last one and a link in
        // it that is being completed
        app.buttons["reading"].tap()
        // Live Preview: the properties to edit, and the paragraph that was tapped as its Markdown
        let paragraph = app.descendants(matching: .any).matching(identifier: "text-6").firstMatch
        XCTAssertTrue(paragraph.waitForExistence(timeout: 30))
        // (its first words: further on it has a link, which a tap would follow)
        paragraph.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 40, dy: 10)).tap()
        XCTAssertTrue(app.textViews["note-text"].waitForExistence(timeout: 30))
        try shoot("live")
        source(app)
        let text = app.textViews["note-text"]
        XCTAssertTrue(text.waitForExistence(timeout: 30))
        app.buttons["bar-find"].tap()
        let query = app.textFields["find-query"]
        XCTAssertTrue(query.waitForExistence(timeout: 30))
        query.tap()
        query.typeText("compost**")
        app.buttons["find-close"].tap()
        // (the hit is selected: the cursor goes behind it)
        text.typeKey(XCUIKeyboardKey.rightArrow.rawValue, modifierFlags: [])
        text.typeText("\nsee [[rea")
        XCTAssertTrue(app.buttons["offer-0"].waitForExistence(timeout: 30))
        try shoot("source")
        // (and the note as it was)
        text.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 9) + "\n" + XCUIKeyboardKey.delete.rawValue)
        app.buttons["reading"].tap()
        XCTAssertTrue(app.scrollViews["reading"].waitForExistence(timeout: 30))
        if !onAnIPad {
            showTree(app)
            try shoot("files")
        }
        app.buttons["palette"].tap()
        XCTAssertTrue(app.searchFields.firstMatch.waitForExistence(timeout: 30))
        try shoot("palette")
        app.buttons["Cancel"].tap()
        // the search in all files, and what is beside the note
        app.buttons["search"].tap()
        let field = app.searchFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 30))
        field.tap()
        field.typeText("garden")
        XCTAssertTrue(app.buttons["hit-Projects/Garden planner.md"].waitForExistence(timeout: 30))
        try shoot("search")
        app.buttons["hit-Projects/Garden planner.md"].tap()
        shows(app, "Garden planner")
        app.buttons["inspector-toggle"].tap()
        XCTAssertTrue(app.collectionViews["inspector"].waitForExistence(timeout: 30))
        try shoot("inspector")
    }
}
