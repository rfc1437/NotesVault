import XCTest

/// A canvas (A9 of IPHONEPLAN.md): its cards and arrows in its tab, selected, moved,
/// resized, edited, connected, coloured, deleted and brought back, cards added, the board
/// shown larger and smaller, a new canvas. The vault is one the test puts into the app's
/// own Documents folder.
final class CanvasTests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    /// The cards by their place in the file: the group, the text, the note, the web card.
    private let board = """
        {"nodes":[{"id":"g","type":"group","x":-20,"y":-50,"width":420,"height":150,"label":"Plans"},{"id":"a","type":"text","x":3,"y":7,"width":161,"height":80,"text":"# One"},{"id":"b","type":"file","x":220,"y":0,"width":160,"height":80,"file":"Plan.md"},{"id":"c","type":"link","x":220,"y":140,"width":160,"height":80,"url":"https://example.org"}],"edges":[{"id":"e1","fromNode":"a","toNode":"b","label":"leads to"}]}
        """

    private var files: [String: String] {
        ["Vault/Board.canvas": board, "Vault/Bad.canvas": "{ no canvas", "Vault/Plan.md": "the plan\n", "Vault/Other.md": "# Other\n"]
    }

    private func open(_ app: XCUIApplication, _ rel: String) {
        showTree(app)
        let row = app.buttons["tree-\(rel)"]
        XCTAssertTrue(row.waitForExistence(timeout: 30))
        row.tap()
    }

    /// The app with the vault open and the canvas in its tab.
    private func opened(hooks: Bool = false) -> XCUIApplication {
        let app = launched(hooks: hooks, files: files)
        openFolder(app, "Vault")
        open(app, "Board.canvas")
        XCTAssertTrue(card(app, 1).waitForExistence(timeout: 30))
        return app
    }

    private func card(_ app: XCUIApplication, _ at: Int) -> XCUIElement {
        drawn(app, "canvas-card-\(at)")
    }

    /// `element` comes to be as `format` says (a predicate over it).
    private func comes(_ element: XCUIElement, _ format: String, _ with: String..., file: StaticString = #filePath, line: UInt = #line) {
        let said = NSPredicate(format: format, argumentArray: with)
        XCTAssertEqual(XCTWaiter().wait(for: [XCTNSPredicateExpectation(predicate: said, object: element)], timeout: 30), .completed, "\(element.exists ? "\(element.label) (\(element.value ?? ""))" : "nothing") is not \(format) \(with)", file: file, line: line)
    }

    /// Tap the button `id` of the bar, and then the items of the menu it opens.
    private func bar(_ app: XCUIApplication, _ id: String, _ items: String..., file: StaticString = #filePath, line: UInt = #line) {
        let button = app.buttons[id]
        XCTAssertTrue(button.waitForExistence(timeout: 30), file: file, line: line)
        // (the bar is moved sideways where it is wider than the screen)
        let all = app.scrollViews["canvas-bar"]
        for _ in 0..<6 where !app.frame.contains(button.frame) {
            if button.frame.minX < 0 {
                all.swipeRight(velocity: .slow)
            } else {
                all.swipeLeft(velocity: .slow)
            }
        }
        comes(button, "isEnabled == true", file: file, line: line)
        button.tap()
        for item in items {
            let item = app.buttons[item]
            XCTAssertTrue(item.waitForExistence(timeout: 30), file: file, line: line)
            item.tap()
        }
    }

    /// The file of the canvas holds `part` (asked of the disk, once all is saved), or
    /// does not (`has`).
    private func onDisk(_ app: XCUIApplication, _ part: String, has: Bool = true, file: StaticString = #filePath, line: UInt = #line) {
        app.buttons["disk"].tap()
        let disk = app.staticTexts.matching(NSPredicate(format: "identifier == 'disk' AND \(has ? "" : "NOT ")(label CONTAINS %@)", part)).firstMatch
        XCTAssertTrue(disk.waitForExistence(timeout: 30), "\(app.staticTexts["disk"].exists ? app.staticTexts["disk"].label : "nothing") \(has ? "has no" : "has") \(part)", file: file, line: line)
    }

    /// Drag from the middle of `element` this far.
    private func drag(_ element: XCUIElement, dx: CGFloat, dy: CGFloat) {
        let from = element.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        from.press(forDuration: 0.2, thenDragTo: from.withOffset(CGVector(dx: dx, dy: dy)), withVelocity: .slow, thenHoldForDuration: 0.2)
    }

    /// A canvas shows its cards and the label of an arrow; a tap selects a card; the
    /// buttons show the board larger and smaller; the note of a file card opens; a file
    /// that is no canvas says so.
    func testACanvasShowsItsCardsAndIsZoomed() throws {
        let app = opened()
        comes(card(app, 0), "label == %@", "Plans")
        comes(card(app, 1), "label == %@", "# One")
        comes(card(app, 2), "label == %@", "Plan")
        comes(card(app, 3), "label == %@", "https://example.org")
        XCTAssertTrue(app.staticTexts["leads to"].waitForExistence(timeout: 30))
        // (the Markdown of the text card and the note of the file card are drawn)
        XCTAssertEqual(card(app, 1).value as? String, "3, 7, 161 × 80")
        try shot("canvas")
        // nothing is selected: nothing to do to a card
        XCTAssertFalse(app.buttons["canvas-delete"].isEnabled)
        XCTAssertFalse(app.buttons["canvas-undo"].isEnabled)
        card(app, 3).tap()
        comes(card(app, 3), "isSelected == true")
        XCTAssertTrue(drawn(app, "canvas-resize").waitForExistence(timeout: 30))
        card(app, 1).tap()
        comes(card(app, 1), "isSelected == true")
        comes(card(app, 3), "isSelected == false")
        // larger, smaller, and all of it in sight again
        let zoom = app.staticTexts["canvas-zoom"]
        let fitted = zoom.label
        let wide = card(app, 1).frame.width
        bar(app, "canvas-zoom-in")
        comes(zoom, "label != %@", fitted)
        XCTAssertGreaterThan(card(app, 1).frame.width, wide * 1.1)
        bar(app, "canvas-zoom-out")
        bar(app, "canvas-zoom-out")
        XCTAssertLessThan(card(app, 1).frame.width, wide * 0.9)
        bar(app, "canvas-fit")
        comes(zoom, "label == %@", fitted)
        // two taps on a file card open its note
        card(app, 2).doubleTap()
        shows(app, "Plan")
        // what is no canvas is not shown, and takes nothing
        open(app, "Bad.canvas")
        XCTAssertTrue(drawn(app, "canvas-unreadable").waitForExistence(timeout: 30))
        XCTAssertFalse(app.buttons["canvas-add"].isEnabled)
    }

    /// A card is dragged, resized by its corner and its text edited: the file has each.
    func testACardIsMovedResizedAndEdited() {
        let app = opened(hooks: true)
        let text = card(app, 1)
        // (to where no other card is: one drawn later would take the taps)
        drag(text, dx: 10, dy: 90)
        comes(text, "NOT (value BEGINSWITH %@)", "3, 7,")
        comes(text, "isSelected == true")
        onDisk(app, "\"y\": 7,", has: false)
        onDisk(app, "\"width\": 161,")
        // its corner
        let corner = drawn(app, "canvas-resize")
        XCTAssertTrue(corner.waitForExistence(timeout: 30))
        drag(corner, dx: 20, dy: 30)
        comes(text, "NOT (value CONTAINS %@)", "161 × 80")
        onDisk(app, "\"width\": 161,", has: false)
        // two taps: its Markdown, typed into
        text.doubleTap()
        let editor = app.textViews["canvas-editor"]
        XCTAssertTrue(editor.waitForExistence(timeout: 30))
        editor.typeText(" more")
        onDisk(app, "# One more")
        bar(app, "canvas-done")
        comes(text, "label == %@", "# One more")
        XCTAssertFalse(editor.exists)
        // each is taken back
        bar(app, "canvas-undo")
        comes(text, "label == %@", "# One")
        bar(app, "canvas-undo")
        comes(text, "value CONTAINS %@", "161 × 80")
        bar(app, "canvas-undo")
        comes(text, "value == %@", "3, 7, 161 × 80")
        onDisk(app, "\"y\": 7,")
    }

    /// Two cards are connected, a card is coloured and deleted, and undo brings it back.
    func testCardsAreConnectedColouredDeletedAndBroughtBack() {
        let app = opened(hooks: true)
        onDisk(app, "\"fromNode\":\"c\"", has: false)
        card(app, 3).tap()
        comes(card(app, 3), "isSelected == true")
        bar(app, "canvas-card", "canvas-connect")
        XCTAssertTrue(app.staticTexts["canvas-connecting"].waitForExistence(timeout: 30))
        // (a tap while the menu still closes is the menu's: the card is tapped until it took one)
        comes(app.buttons["canvas-connect"], "exists == false")
        let hint = app.staticTexts["canvas-connecting"]
        for _ in 0..<3 where hint.exists {
            card(app, 2).tap()
            _ = XCTWaiter().wait(for: [XCTNSPredicateExpectation(predicate: NSPredicate(format: "exists == false"), object: hint)], timeout: 3)
        }
        onDisk(app, "\"fromNode\": \"c\"")
        onDisk(app, "\"toNode\": \"b\"")
        bar(app, "canvas-card", "canvas-color-2")
        onDisk(app, "\"color\": \"2\"")
        // deleted with its arrow, and back with it
        bar(app, "canvas-delete")
        comes(card(app, 3), "exists == false")
        onDisk(app, "example.org", has: false)
        onDisk(app, "\"fromNode\": \"c\"", has: false)
        bar(app, "canvas-undo")
        comes(card(app, 3), "label == %@", "https://example.org")
        onDisk(app, "\"fromNode\": \"c\"")
        bar(app, "canvas-redo")
        comes(card(app, 3), "exists == false")
        onDisk(app, "example.org", has: false)
    }

    /// Cards are added: a text card that is typed into at once, a web card, a note; the
    /// palette has what the bar does; a new canvas is a file of the vault, shown empty.
    func testCardsAreAddedAndACanvasIsMade() {
        let app = opened(hooks: true)
        bar(app, "canvas-add", "canvas-add-card")
        let editor = app.textViews["canvas-editor"]
        XCTAssertTrue(editor.waitForExistence(timeout: 30))
        editor.typeText("Fresh")
        bar(app, "canvas-done")
        comes(card(app, 4), "label == %@", "Fresh")
        onDisk(app, "\"text\": \"Fresh\"")
        bar(app, "canvas-add", "canvas-add-link")
        answer(app, "https://example.com/new")
        comes(card(app, 5), "label == %@", "https://example.com/new")
        bar(app, "canvas-add", "canvas-add-note")
        pick(app, "Other", "Other")
        comes(card(app, 6), "label == %@", "Other")
        onDisk(app, "\"file\": \"Other.md\"")
        onDisk(app, "\"url\": \"https://example.com/new\"")
        // the palette: a group, asked for by its row
        app.buttons["palette"].tap()
        pick(app, "Canvas: Add group", "Canvas: Add group")
        answer(app, "Later")
        comes(card(app, 7), "label == %@", "Later")
        onDisk(app, "\"label\": \"Later\"")
        // a new canvas
        app.buttons["palette"].tap()
        pick(app, "Create new canvas", "Create new canvas")
        XCTAssertTrue(app.staticTexts["canvas-empty"].waitForExistence(timeout: 30))
        // two taps on the empty board make a card
        drawn(app, "canvas-board").doubleTap()
        XCTAssertTrue(editor.waitForExistence(timeout: 30))
        editor.typeText("First")
        onDisk(app, "\"text\": \"First\"")
        showTree(app)
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'tree-' AND identifier ENDSWITH '.canvas' AND identifier != 'tree-Board.canvas' AND identifier != 'tree-Bad.canvas'")).firstMatch.waitForExistence(timeout: 30))
    }
}
