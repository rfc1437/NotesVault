import XCTest

/// The editor of a note (A3 of IPHONEPLAN.md): what is typed lands in the file, the core's
/// editing aids act on the keys, what it offers is taken, the commands of the bar, the
/// palette and the keys change the text, undo takes them back, the find steps and
/// replaces, and a note read again under the editor is shown.
///
/// A new tab shows a note in Live Preview: the tests switch to Source mode (`source`).
/// The bar of the editor stands below the text whether the simulator shows a keyboard or
/// not; the keys are typed as a keyboard that is attached types them.
final class EditingTests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    private let files = [
        "Vault/Note.md": "",
        "Vault/Other.md": "# Other\n\nfiled under #idea\n",
        "Vault/Find.md": "one two\none three\n",
    ]

    /// The editor of the note `rel` of the open vault, with the cursor in it.
    private func edit(_ app: XCUIApplication, _ rel: String, title: String) -> XCUIElement {
        showTree(app)
        let row = app.buttons["tree-\(rel)"]
        XCTAssertTrue(row.waitForExistence(timeout: 30))
        row.tap()
        shows(app, title)
        source(app)
        let text = app.textViews["note-text"]
        XCTAssertTrue(text.waitForExistence(timeout: 30))
        text.tap()
        return text
    }

    /// The text view holds `text`, once what was done has arrived.
    private func holds(_ text: XCUIElement, _ held: String, file: StaticString = #filePath, line: UInt = #line) {
        let arrived = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value == %@", held), object: text)
        if XCTWaiter().wait(for: [arrived], timeout: 30) != .completed {
            XCTFail("the text is \(String(reflecting: text.value as? String ?? "")), not \(String(reflecting: held))", file: file, line: line)
        }
    }

    /// Press `key` with `flags` on a keyboard that is attached, until the text view holds
    /// `held`: the simulator now and then lets go of the modifiers before the key is down,
    /// and the key arrives as a letter or an arrow of its own (it is asked again then).
    /// `undo`: what takes back what the key did without its modifiers, where it did something.
    private func press(_ text: XCUIElement, _ key: String, _ flags: XCUIElement.KeyModifierFlags, makes held: String, undo: (() -> Void)? = nil, file: StaticString = #filePath, line: UInt = #line) {
        for _ in 0..<3 {
            let before = text.value as? String ?? ""
            text.typeKey(key, modifierFlags: flags)
            let arrived = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value == %@", held), object: text)
            if XCTWaiter().wait(for: [arrived], timeout: 5) == .completed { return }
            if let undo, text.value as? String != before {
                undo()
                holds(text, before, file: file, line: line)
            }
        }
        holds(text, held, file: file, line: line)
    }

    /// The element says `label`, once what was done has arrived.
    private func says(_ element: XCUIElement, _ label: String, file: StaticString = #filePath, line: UInt = #line) {
        let arrived = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label == %@", label), object: element)
        if XCTWaiter().wait(for: [arrived], timeout: 30) != .completed {
            XCTFail("it says \(String(reflecting: element.label)), not \(String(reflecting: label))", file: file, line: line)
        }
    }

    /// The file of the note shown holds `held` (asked of the disk, once all is saved).
    private func onDisk(_ app: XCUIApplication, _ held: String, file: StaticString = #filePath, line: UInt = #line) {
        app.buttons["disk"].tap()
        let disk = app.staticTexts["disk"]
        XCTAssertTrue(disk.waitForExistence(timeout: 30), file: file, line: line)
        says(disk, held, file: file, line: line)
    }

    /// Typing lands in the file. Return continues a list and ends it on an empty item, the
    /// tabulator moves an item in and the bar moves it out again; a link after `[[`, a tag
    /// after `#` and a command after `/` are offered and taken.
    func testTypingListsAndCompletion() {
        let app = launched(hooks: true, files: files)
        openFolder(app, "Vault")
        let text = edit(app, "Note.md", title: "Note")

        text.typeText("- one\n")
        holds(text, "- one\n- ")
        text.typeText("two\t")
        holds(text, "- one\n\t- two")
        app.buttons["bar-outdent"].tap()
        holds(text, "- one\n- two")
        app.buttons["bar-indent"].tap()
        holds(text, "- one\n\t- two")
        // (the tabulator alone moves the item in once more: the bar moves it out again)
        press(text, XCUIKeyboardKey.tab.rawValue, .shift, makes: "- one\n- two", undo: { app.buttons["bar-outdent"].tap() })
        text.typeText("\n\n")
        holds(text, "- one\n- two\n")

        text.typeText("see [[oth")
        let first = app.buttons["offer-0"]
        XCTAssertTrue(first.waitForExistence(timeout: 30))
        XCTAssertEqual(first.label, "Other")
        first.tap()
        holds(text, "- one\n- two\nsee [[Other]]")
        XCTAssertTrue(first.waitForNonExistence(timeout: 30))

        text.typeText(" #id")
        XCTAssertTrue(first.waitForExistence(timeout: 30))
        XCTAssertEqual(first.label, "#idea")
        // (Return takes the row that is chosen, as a tap does)
        text.typeText("\n")
        holds(text, "- one\n- two\nsee [[Other]] #idea")

        text.typeText("\n/quo")
        XCTAssertTrue(first.waitForExistence(timeout: 30))
        XCTAssertEqual(first.label, "Quote")
        first.tap()
        holds(text, "- one\n- two\nsee [[Other]] #idea\n> ")

        // closed, nothing is offered until another thing is typed
        text.typeText("[[o")
        XCTAssertTrue(first.waitForExistence(timeout: 30))
        app.buttons["offer-close"].tap()
        XCTAssertTrue(first.waitForNonExistence(timeout: 30))
        text.typeText("t")
        XCTAssertTrue(first.waitForExistence(timeout: 30))
        text.typeText("her]]")
        holds(text, "- one\n- two\nsee [[Other]] #idea\n> [[other]]")
        onDisk(app, "- one\n- two\nsee [[Other]] #idea\n> [[other]]")
    }

    /// A Format command of the bar wraps what is selected, and undo and redo of the bar
    /// take it back and make it again; a key does its command (⌘I, ⌘Z), and the palette
    /// lists the commands of the editor and runs them.
    func testTheBarTheKeysAndThePaletteFormat() {
        let app = launched(hooks: true, files: files)
        openFolder(app, "Vault")
        let text = edit(app, "Note.md", title: "Note")

        text.typeText("emphasis")
        holds(text, "emphasis")
        // (the word is selected, as a finger selects it)
        text.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 30, dy: 18)).doubleTap()
        app.buttons["bar-format"].tap()
        let bold = app.buttons["Bold"]
        XCTAssertTrue(bold.waitForExistence(timeout: 30))
        bold.tap()
        holds(text, "**emphasis**")
        // the word is selected still, inside its marks: a key does its command
        press(text, "i", .command, makes: "***emphasis***")
        app.buttons["bar-undo"].tap()
        holds(text, "**emphasis**")
        app.buttons["bar-redo"].tap()
        holds(text, "***emphasis***")
        press(text, "z", .command, makes: "**emphasis**")
        press(text, "z", [.command, .shift], makes: "***emphasis***")

        // (the cursor to the end of the text, wherever undo and redo left it)
        text.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.6)).tap()
        text.typeText("!")
        holds(text, "***emphasis***!")
        app.buttons["bar-insert"].tap()
        let footnote = app.buttons["Footnote"]
        XCTAssertTrue(footnote.waitForExistence(timeout: 30))
        footnote.tap()
        holds(text, "***emphasis***![^1]\n\n[^1]: ")
        app.buttons["bar-undo"].tap()
        holds(text, "***emphasis***!")

        text.typeText("?")
        holds(text, "***emphasis***!?")
        app.buttons["bar-find"].tap()
        XCTAssertTrue(app.textFields["find-query"].waitForExistence(timeout: 30))
        app.buttons["find-close"].tap()
        // (the bar of the shell is under the keyboard where the simulator shows one)
        for _ in 0..<3 where !app.searchFields.firstMatch.exists {
            text.typeKey("p", modifierFlags: .command)
            _ = app.searchFields.firstMatch.waitForExistence(timeout: 5)
        }
        pick(app, "highlight", "Format: Highlight")
        holds(text, "***emphasis***!?====")
        onDisk(app, "***emphasis***!?====")
    }

    /// The find tells how many hits there are and which it is at, steps through them and
    /// replaces the one it is at, or all: the file holds what the editor shows. ⌘F opens it.
    func testFindStepsAndReplaceChangesTheFile() {
        let app = launched(hooks: true, files: files)
        openFolder(app, "Vault")
        let text = edit(app, "Find.md", title: "Find")

        let query = app.textFields["find-query"]
        for _ in 0..<3 where !query.exists {
            text.typeKey("f", modifierFlags: .command)
            _ = query.waitForExistence(timeout: 5)
        }
        XCTAssertTrue(query.exists)
        query.tap()
        query.typeText("ONE")
        let count = app.staticTexts["find-count"]
        says(count, "1 of 2")
        app.buttons["find-next"].tap()
        says(count, "2 of 2")
        app.buttons["find-next"].tap()
        says(count, "1 of 2")
        app.buttons["find-previous"].tap()
        says(count, "2 of 2")

        app.buttons["find-replacing"].tap()
        let with = app.textFields["find-with"]
        XCTAssertTrue(with.waitForExistence(timeout: 30))
        with.tap()
        with.typeText("four")
        app.buttons["find-replace"].tap()
        holds(text, "one two\nfour three\n")
        says(count, "1 of 1")
        query.tap()
        query.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 3) + "t")
        says(count, "1 of 2")
        app.buttons["find-replace-all"].tap()
        holds(text, "one fourwo\nfour fourhree\n")
        says(count, "No results")
        onDisk(app, "one fourwo\nfour fourhree\n")

        // undo takes back a replacement as one step
        app.buttons["find-close"].tap()
        XCTAssertTrue(query.waitForNonExistence(timeout: 30))
        app.buttons["bar-undo"].tap()
        holds(text, "one two\nfour three\n")
    }

    /// A note whose file was changed while its editor is open is asked about, and read
    /// again it is what the editor shows (`Effect.noteReloaded`).
    func testANoteReloadedUnderTheEditorIsShown() {
        let app = launched(hooks: true, files: files)
        openFolder(app, "Vault")
        let text = edit(app, "Find.md", title: "Find")
        text.typeText("x")

        app.buttons["elsewhere"].tap()
        holds(text, "typed here\n")
        let asked = app.alerts["File changed on disk"]
        XCTAssertTrue(asked.waitForExistence(timeout: 30))
        asked.buttons["Reload"].tap()
        holds(text, "written elsewhere\n")
        // and it is typed into on
        text.tap()
        text.typeText("y")
        XCTAssertTrue((text.value as? String ?? "").contains("y"))
    }
}
