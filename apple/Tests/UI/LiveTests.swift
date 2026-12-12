import XCTest

/// Live Preview (A4 of IPHONEPLAN.md): a tap on a block opens its lines as Markdown with the
/// cursor where the tap was, a tap elsewhere draws it again, writing goes on at the end of
/// the note, the arrows of a keyboard cross from block to block and a selection runs over
/// them, the properties are edited above the text, what is in sight stays where it is while
/// a block grows, and a note read again under the editor of a block is shown.
///
/// A new tab shows a note in Live Preview (the setting of the core). The keys are typed as
/// a keyboard that is attached types them.
final class LiveTests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    /// A note line by line: a block is found by the line it starts on.
    private let note = [
        "---",
        "kind: sample",
        "done: false",
        "---",
        "# Title",
        "",
        "**ab** cdefgh tail",
        "second paragraph",
        "",
        "Go to [[Other]].",
        "",
        "alpha",
        "beta",
        "gamma",
    ]

    private var files: [String: String] {
        [
            "Vault/Note.md": note.joined(separator: "\n"),
            "Vault/Other.md": "# Other\n",
            "Vault/Tap.md": "**ab** cdefgh tail\nsecond paragraph\n\nGo to [[Other]].\n",
            "Vault/Find.md": "one two\none three\n",
            "Vault/Alike.md": "same\n\nsame!\n",
            "Vault/Long.md": (["# Top", ""] + (1...80).flatMap { ["Line \($0)", ""] }).joined(separator: "\n"),
        ]
    }

    private func at(_ line: String) -> Int {
        note.firstIndex(of: line)!
    }

    /// The note `rel` of the open vault, in Live Preview.
    private func open(_ app: XCUIApplication, _ rel: String, title: String) {
        showTree(app)
        let row = app.buttons["tree-\(rel)"]
        XCTAssertTrue(row.waitForExistence(timeout: 30))
        row.tap()
        shows(app, title)
        XCTAssertTrue(app.scrollViews["live"].waitForExistence(timeout: 30))
    }

    /// The editor of the block that is open.
    private func editor(_ app: XCUIApplication) -> XCUIElement {
        let text = app.textViews["note-text"]
        XCTAssertTrue(text.waitForExistence(timeout: 30))
        return text
    }

    /// The element's `value` (or its `label`) is `held`, once what was done has arrived.
    private func holds(_ element: XCUIElement, _ held: String, label: Bool = false, file: StaticString = #filePath, line: UInt = #line) {
        let arrived = XCTNSPredicateExpectation(predicate: NSPredicate(format: label ? "label == %@" : "value == %@", held), object: element)
        if XCTWaiter().wait(for: [arrived], timeout: 30) != .completed {
            let found = label ? element.label : element.value as? String ?? ""
            XCTFail("it holds \(String(reflecting: found)), not \(String(reflecting: held))", file: file, line: line)
        }
    }

    /// The file of the note shown holds `held` (asked of the disk, once all is saved).
    private func onDisk(_ app: XCUIApplication, _ held: String, file: StaticString = #filePath, line: UInt = #line) {
        app.buttons["disk"].tap()
        let disk = app.staticTexts["disk"]
        XCTAssertTrue(disk.waitForExistence(timeout: 30), file: file, line: line)
        holds(disk, held, label: true, file: file, line: line)
    }

    /// **Done** in the bar of the editor: no block is open.
    private func leave(_ app: XCUIApplication, _ text: XCUIElement) {
        app.buttons["bar-done"].tap()
        XCTAssertTrue(text.waitForNonExistence(timeout: 30))
    }

    /// The note with `new` in place of its line `old`.
    private func with(_ changes: [String: String]) -> String {
        note.map { changes[$0] ?? $0 }.joined(separator: "\n")
    }

    /// A tap on drawn text opens its block with the cursor where the tap was, in the
    /// Markdown: behind the stars of bold text. A tap on another block opens that one and
    /// the first is drawn again; a tap on nothing of the note leaves the editor; a link
    /// and a task are still what a tap on them does.
    func testATapOpensABlockWhereItHitAndATapElsewhereLeavesIt() {
        let app = launched(hooks: true, files: files)
        openFolder(app, "Vault")
        open(app, "Tap.md", title: "Tap")

        let first = drawn(app, "text-0")
        XCTAssertTrue(first.waitForExistence(timeout: 30))
        XCTAssertEqual(first.label, "ab cdefgh tail")
        // (its left edge: before the "a", which is written behind two stars)
        first.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.5)).withOffset(CGVector(dx: 1, dy: 0)).tap()
        let text = editor(app)
        holds(text, "**ab** cdefgh tail")
        text.typeText("X")
        holds(text, "**Xab** cdefgh tail")

        // the end of the next block: that one opens, the first is drawn as it is now
        let second = drawn(app, "text-1")
        second.coordinate(withNormalizedOffset: CGVector(dx: 1, dy: 0.5)).withOffset(CGVector(dx: -1, dy: 0)).tap()
        holds(text, "second paragraph")
        text.typeText("!")
        holds(text, "second paragraph!")
        holds(first, "Xab cdefgh tail", label: true)
        // into the first, a few letters behind the bold ones: the cursor is in "cdefgh",
        // behind the closing stars
        first.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.5)).withOffset(CGVector(dx: 66, dy: 0)).tap()
        holds(text, "**Xab** cdefgh tail")
        text.typeText("|")
        let landed = text.value as? String ?? ""
        XCTAssertTrue(landed.hasPrefix("**Xab** c") && landed.hasSuffix("h tail") && landed.contains("|"), landed)

        // Done: no block is open, each is drawn. So with a tap on nothing of the note
        // (beside the text, on an iPhone: on an iPad a tap there goes to the block beside it)
        leave(app, text)
        if !onAnIPad {
            second.tap()
            holds(text, "second paragraph!")
            text.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.5)).withOffset(CGVector(dx: -8, dy: 0)).tap()
            XCTAssertTrue(text.waitForNonExistence(timeout: 30))
        }
        holds(second, "second paragraph!", label: true)
        app.buttons["disk"].tap()
        XCTAssertTrue(app.staticTexts["disk"].waitForExistence(timeout: 30))
        XCTAssertTrue(app.staticTexts["disk"].label.hasSuffix("\nsecond paragraph!\n\nGo to [[Other]].\n"), app.staticTexts["disk"].label)

        // a link is followed, not opened as text
        app.links["Other"].tap()
        shows(app, "Other")
    }

    /// What was typed into a block is not taken back in the block that is opened next,
    /// though that holds the same text.
    func testUndoIsOfTheBlockThatIsOpen() {
        let app = launched(hooks: true, files: files)
        openFolder(app, "Vault")
        open(app, "Alike.md", title: "Alike")

        let first = drawn(app, "text-0")
        XCTAssertTrue(first.waitForExistence(timeout: 30))
        first.coordinate(withNormalizedOffset: CGVector(dx: 1, dy: 0.5)).withOffset(CGVector(dx: -1, dy: 0)).tap()
        let text = editor(app)
        holds(text, "same")
        text.typeText("!")
        holds(text, "same!")
        drawn(app, "text-2").tap()
        holds(first, "same!", label: true)
        app.buttons["bar-undo"].tap()
        holds(text, "same!")
        leave(app, text)
        onDisk(app, "same!\n\nsame!\n")
    }

    /// A tap below the text opens the end of the note; Return continues a list there.
    func testWritingGoesOnAtTheEndAndAListContinues() {
        let app = launched(hooks: true, files: files)
        openFolder(app, "Vault")
        open(app, "Note.md", title: "Note")

        app.descendants(matching: .any).matching(identifier: "live-below").firstMatch.tap()
        let text = editor(app)
        holds(text, "")
        text.typeText("- one\n")
        holds(text, "- one\n- ")
        text.typeText("two")
        holds(text, "- one\n- two")
        leave(app, text)
        XCTAssertEqual(drawn(app, "item-\(note.count + 1)").label, "two")
        onDisk(app, note.joined(separator: "\n") + "\n- one\n- two")
    }

    /// An arrow at the edge of a block leads into the block beside it, and with ⇧ the
    /// editor takes that block in: what is selected runs over both, and typing replaces it.
    func testArrowsCrossBlocksAndASelectionRunsOverThem() {
        let app = launched(hooks: true, files: files)
        openFolder(app, "Vault")
        open(app, "Note.md", title: "Note")

        let alpha = drawn(app, "text-\(at("alpha"))")
        XCTAssertTrue(alpha.waitForExistence(timeout: 30))
        alpha.coordinate(withNormalizedOffset: CGVector(dx: 1, dy: 0.5)).withOffset(CGVector(dx: -1, dy: 0)).tap()
        let text = editor(app)
        holds(text, "alpha")
        // → at its end: the block below, at its start
        text.typeKey(XCUIKeyboardKey.rightArrow.rawValue, modifierFlags: [])
        holds(text, "beta")
        text.typeText("1")
        holds(text, "1beta")
        // ← twice: before the 1, then the block above, at its end
        text.typeKey(XCUIKeyboardKey.leftArrow.rawValue, modifierFlags: [])
        holds(text, "1beta")
        text.typeKey(XCUIKeyboardKey.leftArrow.rawValue, modifierFlags: [])
        holds(text, "alpha")
        text.typeText("2")
        holds(text, "alpha2")
        // ↑: the empty line above; ↓: back, at the start, the cursor as far left as it was
        text.typeKey(XCUIKeyboardKey.upArrow.rawValue, modifierFlags: [])
        holds(text, "")
        text.typeKey(XCUIKeyboardKey.downArrow.rawValue, modifierFlags: [])
        holds(text, "alpha2")
        text.typeText("0")
        holds(text, "0alpha2")
        // (to its end, and ↓ from there: the end of the shorter line below)
        for _ in 0..<6 {
            text.typeKey(XCUIKeyboardKey.rightArrow.rawValue, modifierFlags: [])
        }
        holds(text, "0alpha2")
        text.typeKey(XCUIKeyboardKey.downArrow.rawValue, modifierFlags: [])
        holds(text, "1beta")
        // ⇧→ at its end: the block below is taken in, the line break selected. (The
        // simulator now and then lets go of ⇧ before the key is down: the arrow then leads
        // into the block below, and ← leads back to where it was.)
        for _ in 0..<3 where text.value as? String != "1beta\ngamma" {
            text.typeKey(XCUIKeyboardKey.rightArrow.rawValue, modifierFlags: .shift)
            let grown = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value == %@", "1beta\ngamma"), object: text)
            if XCTWaiter().wait(for: [grown], timeout: 5) != .completed, text.value as? String == "gamma" {
                text.typeKey(XCUIKeyboardKey.leftArrow.rawValue, modifierFlags: [])
                holds(text, "1beta")
            }
        }
        holds(text, "1beta\ngamma")
        text.typeText("+")
        holds(text, "1beta+gamma")
        // the delete key at the start of the editor's text takes the line break before it:
        // the block above is taken in for it
        for _ in 0..<6 {
            text.typeKey(XCUIKeyboardKey.leftArrow.rawValue, modifierFlags: [])
        }
        text.typeText(XCUIKeyboardKey.delete.rawValue)
        holds(text, "0alpha21beta+gamma")
        onDisk(app, note.dropLast(3).joined(separator: "\n") + "\n0alpha21beta+gamma")
    }

    /// The properties are edited above the text: a value typed, a box ticked and a
    /// property added are the front matter of the file.
    func testAPropertyEditedAboveTheTextIsTheFrontMatter() {
        let app = launched(hooks: true, files: files)
        openFolder(app, "Vault")
        open(app, "Note.md", title: "Note")

        let kind = app.textFields["property-kind"]
        XCTAssertTrue(kind.waitForExistence(timeout: 30))
        XCTAssertEqual(kind.value as? String, "sample")
        kind.tap()
        kind.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 6) + "draft\n")
        let done = app.switches["property-done"]
        XCTAssertEqual(done.value as? String, "0")
        done.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.5)).tap()
        holds(done, "1")
        app.buttons["property-add"].tap()
        answer(app, "due")
        XCTAssertTrue(app.textFields["property-due"].waitForExistence(timeout: 30))
        onDisk(app, with(["kind: sample": "kind: draft", "done: false": "done: true\ndue:"]))

        // a value that is being typed when the app is left is told before all is saved
        kind.tap()
        kind.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 5) + "drafts")
        holds(kind, "drafts")
        XCUIDevice.shared.press(.home)
        XCTAssertTrue(app.wait(for: .runningBackground, timeout: 30))
        sleep(2)
        app.activate()
        // (back in front, and at rest: a tap that comes while it comes back finds nothing)
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 30))
        sleep(2)
        onDisk(app, with(["kind: sample": "kind: drafts", "done: false": "done: true\ndue:"]))
    }

    /// What is in sight above a block stays where it is when the block is opened, when the
    /// keyboard comes, and while the block grows line by line as it is typed into.
    func testWhatIsInSightStaysWhileABlockGrows() {
        let app = launched(hooks: true, files: files)
        openFolder(app, "Vault")
        open(app, "Long.md", title: "Long")
        app.scrollViews["live"].swipeUp(velocity: .slow)

        // (what was set in motion has come to rest)
        sleep(2)
        // the first two lines in sight below the bars above the note
        let bar = max(app.navigationBars.firstMatch.frame.maxY, app.scrollViews["live"].frame.minY)
        let lines = (1...80).map { (number: $0, element: self.drawn(app, "text-\($0 * 2)")) }
        guard let found = lines.first(where: { $0.element.exists && $0.element.frame.minY > bar + 4 }), found.number < 78 else {
            return XCTFail("no line is in sight")
        }
        let (above, line, below) = (found.element, drawn(app, "text-\((found.number + 1) * 2)"), drawn(app, "text-\((found.number + 2) * 2)"))
        let (before, gap) = (above.frame, below.frame.minY - line.frame.maxY)
        line.tap()
        let text = editor(app)
        holds(text, "Line \(found.number + 1)")
        // (the keyboard is up, where the simulator shows one)
        sleep(2)
        XCTAssertEqual(above.frame.minY, before.minY, accuracy: 2, "the block was opened")
        text.typeText("\nmore\nand more")
        holds(text, "Line \(found.number + 1)\nmore\nand more")
        XCTAssertEqual(above.frame.minY, before.minY, accuracy: 2, "the block grew")
        XCTAssertGreaterThan(text.frame.height, before.height * 2)
        // (what is below it went down by what was typed: it is where the editor ends)
        let moved = drawn(app, "text-\((found.number + 2) * 2 + 2)")
        XCTAssertTrue(moved.waitForExistence(timeout: 30))
        XCTAssertEqual(moved.frame.minY - text.frame.maxY, gap, accuracy: 8)
    }

    /// A note whose file was changed while a block of it is open is asked about, and read
    /// again the editor shows what stands in the place of its lines (`Effect.noteReloaded`).
    func testANoteReloadedUnderTheEditorOfABlockIsShown() {
        let app = launched(hooks: true, files: files)
        openFolder(app, "Vault")
        open(app, "Find.md", title: "Find")
        drawn(app, "text-0").tap()
        let text = editor(app)
        holds(text, "one two")
        text.typeText("x")

        app.buttons["elsewhere"].tap()
        holds(text, "typed here")
        let asked = app.alerts["File changed on disk"]
        XCTAssertTrue(asked.waitForExistence(timeout: 30))
        asked.buttons["Reload"].tap()
        holds(text, "written elsewhere")
        // and it is typed into on
        text.tap()
        text.typeText("y")
        XCTAssertTrue((text.value as? String ?? "").contains("y"))
        leave(app, text)
        XCTAssertTrue(drawn(app, "text-0").label.contains("y"))
    }
}
