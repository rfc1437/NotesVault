import XCTest

extension XCTestCase {
    /// A name for folders of one test's own, new for each run.
    func ownFolders() -> String {
        "uitest-\(UUID().uuidString)"
    }

    /// The app with a data folder and a Documents folder of this test's own, inside its
    /// container: never a vault of a user's. `hooks`: with what the tests of the core
    /// drive (`Hooks` of the app). `folders`: those of an earlier launch, as it left them.
    /// `files`: put into its Documents folder before it looks there, as the Files app
    /// would copy them in: each by its path (its first part the folder that becomes a
    /// vault), with its text, or its bytes in Base64 after `base64:`.
    /// `fileHooks`: with the hooks of the attachments in their place.
    func launched(hooks: Bool = false, fileHooks: Bool = false, folders: String? = nil, files: [String: String] = [:]) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchEnvironment["NOTESVAULT_TEST_FOLDERS"] = folders ?? ownFolders()
        if !files.isEmpty, let said = try? JSONEncoder().encode(files) {
            app.launchEnvironment["NOTESVAULT_TEST_FILES"] = String(decoding: said, as: UTF8.self)
        }
        if hooks || fileHooks {
            app.launchEnvironment["NOTESVAULT_TEST_HOOKS"] = fileHooks ? "files" : "1"
        }
        app.launch()
        return app
    }

    var onAnIPad: Bool {
        UIDevice.current.userInterfaceIdiom == .pad
    }

    /// Make a vault of this name, by the button that is in sight (the greeting's, or the
    /// one of the vault list), and wait for its files.
    func createVault(_ app: XCUIApplication, _ name: String = "Notes") {
        let create = app.buttons["create-vault"]
        XCTAssertTrue(create.waitForExistence(timeout: 30))
        create.tap()
        answer(app, name)
        XCTAssertTrue(app.navigationBars[name].waitForExistence(timeout: 30))
        XCTAssertTrue(app.buttons["tree-Welcome.md"].waitForExistence(timeout: 30))
    }

    /// Open the folder `name` of Documents as a vault (one a test put there: `launched`).
    func openFolder(_ app: XCUIApplication, _ name: String) {
        let vaults = app.buttons["vaults"]
        XCTAssertTrue(vaults.waitForExistence(timeout: 30))
        vaults.tap()
        let folder = app.buttons["folder-\(name)"]
        XCTAssertTrue(folder.waitForExistence(timeout: 30))
        folder.tap()
        XCTAssertTrue(app.navigationBars[name].waitForExistence(timeout: 30))
    }

    /// Show the note `rel` of the open vault in the reading view.
    func read(_ app: XCUIApplication, _ rel: String, title: String) {
        showTree(app)
        let row = app.buttons["tree-\(rel)"]
        XCTAssertTrue(row.waitForExistence(timeout: 30))
        row.tap()
        shows(app, title)
        if !app.scrollViews["reading"].exists {
            app.buttons["reading"].tap()
        }
        XCTAssertTrue(app.scrollViews["reading"].waitForExistence(timeout: 30))
    }

    /// The note shown is edited as its Markdown (Source mode), where it was in Live Preview.
    func source(_ app: XCUIApplication, file: StaticString = #filePath, line: UInt = #line) {
        let mode = app.buttons["source"]
        XCTAssertTrue(mode.waitForExistence(timeout: 30), file: file, line: line)
        if mode.value as? String == "0" {
            mode.tap()
        }
        XCTAssertTrue(app.textViews["note-text"].waitForExistence(timeout: 30), file: file, line: line)
    }

    /// What the reading view draws under this identifier, whatever kind of element it is.
    func drawn(_ app: XCUIApplication, _ id: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: id).firstMatch
    }

    /// Scroll the note down until `element` can be tapped.
    func reach(_ app: XCUIApplication, _ element: XCUIElement, file: StaticString = #filePath, line: UInt = #line) {
        for _ in 0..<25 where !(element.exists && element.isHittable) {
            app.scrollViews["reading"].swipeUp(velocity: .slow)
        }
        XCTAssertTrue(element.exists && element.isHittable, "\(element) is not reached", file: file, line: line)
    }

    /// Type `text` in place of what the question that is asked holds, and say OK.
    func answer(_ app: XCUIApplication, _ text: String) {
        let field = app.alerts.textFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 30))
        let held = field.value as? String ?? ""
        field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: held.count) + text)
        app.alerts.buttons["OK"].tap()
    }

    /// The file tree, where the file shown lies over it (iPhone).
    func showTree(_ app: XCUIApplication) {
        if !app.buttons["vaults"].exists {
            app.navigationBars.buttons.element(boundBy: 0).tap()
        }
        XCTAssertTrue(app.buttons["vaults"].waitForExistence(timeout: 30))
    }

    /// Take `item` of the menu of the row `row` of the file tree (a long press).
    func menu(_ app: XCUIApplication, _ row: String, _ item: String) {
        let row = app.buttons[row]
        XCTAssertTrue(row.waitForExistence(timeout: 30))
        row.press(forDuration: 1)
        // (by its name, as the menu shows it; not the button of the bar above the file
        // that has the same name where the file is in sight beside the tree)
        let item = app.buttons.element(matching: NSPredicate(format: "label == %@ AND identifier != 'bookmark'", item))
        XCTAssertTrue(item.waitForExistence(timeout: 30))
        item.tap()
    }

    /// Type `query` into the list that is shown over the app (the palette, the quick
    /// switcher, the folders) and take its row `name`.
    /// `told`: what the row says beside its name (the path of a file).
    func pick(_ app: XCUIApplication, _ query: String, _ name: String, told: String? = nil) {
        let field = app.searchFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 30))
        field.tap()
        field.typeText(query)
        let row = app.buttons["pick-\(name)"]
        XCTAssertTrue(row.waitForExistence(timeout: 30))
        if let told {
            XCTAssertTrue(row.label.contains(name) && row.label.contains(told), row.label)
        }
        row.tap()
    }

    /// The tabs: above the file on an iPad, behind their button on an iPhone.
    func showTabs(_ app: XCUIApplication) {
        let tabs = app.buttons["tabs"]
        if tabs.exists {
            tabs.tap()
        }
        XCTAssertTrue(app.buttons["tab-0"].waitForExistence(timeout: 30))
    }

    /// A picture of the screen for `docs/advanced/iphone.md`, where the run names a
    /// folder for them (`NOTESVAULT_SHOTS`; `apple/sim.bash` hands it on): nothing else.
    func shot(_ name: String) throws {
        guard let shots = ProcessInfo.processInfo.environment["NOTESVAULT_SHOTS"] else { return }
        // (what moves has come to rest)
        sleep(1)
        // (drawn upright, as the device is held, at two pixels a point; at the pixels of the
        // screen for the App Store, which takes no other size: NOTESVAULT_SHOTS_WHOLE)
        let seen = XCUIScreen.main.screenshot().image
        let format = UIGraphicsImageRendererFormat()
        format.scale = ProcessInfo.processInfo.environment["NOTESVAULT_SHOTS_WHOLE"] == nil ? 2 : UIScreen.main.scale
        let upright = UIGraphicsImageRenderer(size: seen.size, format: format).pngData { _ in seen.draw(at: .zero) }
        try upright.write(to: URL(fileURLWithPath: shots).appendingPathComponent("ios-\(onAnIPad ? "ipad" : "iphone")-\(name).png"))
    }

    /// The file shown is the one of this name.
    func shows(_ app: XCUIApplication, _ title: String, file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertTrue(app.navigationBars[title].waitForExistence(timeout: 30), "“\(title)” is not shown", file: file, line: line)
    }
}
