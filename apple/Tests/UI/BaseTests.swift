import XCTest

/// Bases (A8 of IPHONEPLAN.md): a base in its tab in each layout, sorted, filtered and
/// grouped, its cells edited and the changes taken back, its views, and a base inside a
/// note. The vault is one the test puts into the app's own Documents folder.
final class BaseTests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    private let base = """
        filters:
          and:
            - file.inFolder("Books")
        views:
          - type: table
            name: Table
            order:
              - file.name
              - note.status
              - note.pages
              - note.done

        """

    private var files: [String: String] {
        [
            "Vault/Books.base": base,
            "Vault/Books/Dune.md": "---\nstatus: reading\npages: 412\ndone: false\nat: 48.85, 2.29\ncover: \"#336699\"\n---\ndune\n",
            "Vault/Books/Emma.md": "---\nstatus: done\npages: 100\ndone: true\ncover: \"#993366\"\n---\nemma\n",
            "Vault/Books/Zen.md": "---\nstatus: reading\npages: 7\ndone: false\n---\nzen\n",
            "Vault/Other.md": "---\nstatus: reading\n---\nnot a book\n",
            "Vault/Note.md": "# Note\n\n![[Books.base]]\n\nBelow the base.\n",
            "Vault/Empty.md": "# Empty\n",
        ]
    }

    /// The app with the vault open and the base in its tab.
    private func opened(hooks: Bool = false) -> XCUIApplication {
        let app = launched(hooks: hooks, files: files)
        openFolder(app, "Vault")
        open(app, "Books.base")
        XCTAssertTrue(cell(app, 0, 0, 0).waitForExistence(timeout: 30))
        return app
    }

    private func open(_ app: XCUIApplication, _ rel: String) {
        showTree(app)
        let row = app.buttons["tree-\(rel)"]
        XCTAssertTrue(row.waitForExistence(timeout: 30))
        row.tap()
    }

    /// A cell of the table: of a group, a row and a column.
    private func cell(_ app: XCUIApplication, _ group: Int, _ row: Int, _ column: Int) -> XCUIElement {
        drawn(app, "base-cell-\(group)-\(row)-\(column)")
    }

    /// Tap a cell of the table, moved sideways to where it is in sight.
    private func tap(_ app: XCUIApplication, _ cell: XCUIElement, file: StaticString = #filePath, line: UInt = #line) {
        let table = drawn(app, "base-table")
        // (asked of its place: what is out of sight sideways has no point to hit)
        let seen = { app.frame.contains(cell.frame) }
        for _ in 0..<3 where !seen() {
            table.swipeLeft(velocity: .slow)
        }
        for _ in 0..<6 where !seen() {
            table.swipeRight(velocity: .slow)
        }
        XCTAssertTrue(seen(), "\(cell) is not in sight", file: file, line: line)
        cell.tap()
    }

    /// `element` comes to say `label` (or to have that value).
    private func comes(_ element: XCUIElement, _ label: String, file: StaticString = #filePath, line: UInt = #line) {
        let said = NSPredicate(format: "label == %@ OR value == %@", label, label)
        XCTAssertEqual(XCTWaiter().wait(for: [XCTNSPredicateExpectation(predicate: said, object: element)], timeout: 30), .completed, "\(element.exists ? element.label : "nothing") is not \(label)", file: file, line: line)
    }

    /// Take `item` of the menu behind the button `id` of the bar.
    private func bar(_ app: XCUIApplication, _ id: String, _ items: String...) {
        let button = app.buttons[id]
        XCTAssertTrue(button.waitForExistence(timeout: 30))
        // (the bar is moved sideways where it is wider than the screen)
        let all = app.scrollViews["base-bar"]
        for _ in 0..<6 where !app.frame.contains(button.frame) {
            if button.frame.minX < 0 {
                all.swipeRight(velocity: .slow)
            } else {
                all.swipeLeft(velocity: .slow)
            }
        }
        button.tap()
        for item in items {
            let item = app.buttons[item]
            XCTAssertTrue(item.waitForExistence(timeout: 30))
            item.tap()
        }
    }

    /// Take `item` of the menu that is open: not what has that name under the sheet (a
    /// head of the table, which has an identifier). The system scrolls a long menu to it.
    private func choose(_ app: XCUIApplication, _ item: String, file: StaticString = #filePath, line: UInt = #line) {
        let named = app.buttons.matching(NSPredicate(format: "label == %@ AND identifier == ''", item)).firstMatch
        XCTAssertTrue(named.waitForExistence(timeout: 30), app.debugDescription, file: file, line: line)
        named.tap()
    }

    /// Type `text` in place of what `field` holds.
    private func retype(_ field: XCUIElement, _ text: String) {
        XCTAssertTrue(field.waitForExistence(timeout: 30))
        field.tap()
        let held = field.value as? String ?? ""
        field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: held.count) + text)
    }

    /// The file of the tab shown holds `part` (asked of the disk, once all is saved).
    private func onDisk(_ app: XCUIApplication, _ part: String, file: StaticString = #filePath, line: UInt = #line) {
        app.buttons["disk"].tap()
        let disk = app.staticTexts.matching(NSPredicate(format: "identifier == 'disk' AND label CONTAINS %@", part)).firstMatch
        XCTAssertTrue(disk.waitForExistence(timeout: 30), "\(app.staticTexts["disk"].exists ? app.staticTexts["disk"].label : "nothing") has no \(part)", file: file, line: line)
    }

    /// A base shows the notes it selects, in each of the five layouts; a row opens its note.
    func testABaseIsShownInItsFiveLayouts() throws {
        let app = opened()
        // the table: a row for each note of the folder, a cell for each property
        XCTAssertTrue(drawn(app, "base-table").exists)
        comes(cell(app, 0, 0, 0), "Dune")
        comes(cell(app, 0, 1, 0), "Emma")
        comes(cell(app, 0, 2, 0), "Zen")
        comes(cell(app, 0, 0, 1), "status: reading")
        comes(cell(app, 0, 0, 2), "pages: 412")
        XCTAssertFalse(cell(app, 0, 3, 0).exists)
        comes(app.staticTexts["base-total"], "3 results")
        if onAnIPad {
            try shot("base")
        }
        // cards, with the colour each note names above its card
        bar(app, "base-layout", "Cards")
        XCTAssertTrue(drawn(app, "base-cards").waitForExistence(timeout: 30))
        comes(app.buttons["base-card-0-1"], "Emma")
        bar(app, "base-views", "View settings")
        let image = app.buttons["base-option-image"]
        XCTAssertTrue(image.waitForExistence(timeout: 30))
        image.tap()
        choose(app, "cover")
        app.buttons["base-done"].tap()
        comes(app.buttons["base-card-0-0"], "Dune")
        if !onAnIPad {
            try shot("base")
        }
        // a list: each note with its other properties behind it
        bar(app, "base-layout", "List")
        XCTAssertTrue(drawn(app, "base-list").waitForExistence(timeout: 30))
        comes(app.staticTexts["base-rest-0-0"], "reading, 412, No")
        // a kanban: a column for each value of what it is grouped by
        bar(app, "base-layout", "Kanban")
        XCTAssertTrue(drawn(app, "base-kanban").waitForExistence(timeout: 30))
        // a map
        bar(app, "base-layout", "Map")
        XCTAssertTrue(drawn(app, "base-map").waitForExistence(timeout: 30))
        // a row opens its note
        bar(app, "base-layout", "List")
        let item = cell(app, 0, 2, 0)
        XCTAssertTrue(item.waitForExistence(timeout: 30))
        comes(item, "Zen")
        item.tap()
        shows(app, "Zen")
    }

    /// A view is sorted by a column, grouped by a property and narrowed by a filter.
    func testABaseIsSortedGroupedAndFiltered() {
        let app = opened()
        // searched: the rows that have the text; the field is the core's, and empty again
        // once the search was closed
        bar(app, "base-search")
        let search = app.textFields["base-search-text"]
        XCTAssertTrue(search.waitForExistence(timeout: 30))
        search.tap()
        search.typeText("Zen")
        comes(app.staticTexts["base-total"], "1 results")
        bar(app, "base-search")
        comes(app.staticTexts["base-total"], "3 results")
        bar(app, "base-search")
        XCTAssertTrue(search.waitForExistence(timeout: 30))
        XCTAssertFalse((search.value as? String ?? "").contains("Zen"), "\(search.value ?? "")")
        bar(app, "base-search")
        // sorted by the pages, upwards and downwards
        bar(app, "base-head-2", "Sort A → Z")
        comes(cell(app, 0, 0, 0), "Zen")
        bar(app, "base-head-2", "Sort Z → A")
        comes(cell(app, 0, 0, 0), "Dune")
        // grouped by the status: a head for each value
        bar(app, "base-group")
        let by = app.buttons["base-group-by"]
        XCTAssertTrue(by.waitForExistence(timeout: 30))
        by.tap()
        choose(app, "status")
        app.buttons["base-done"].tap()
        comes(app.staticTexts["base-group-0"], "done")
        comes(app.staticTexts["base-group-1"], "reading")
        comes(cell(app, 0, 0, 0), "Emma")
        comes(cell(app, 1, 0, 0), "Dune")
        // narrowed by a condition: a property, one of the core's operators, a value
        bar(app, "base-filter")
        let add = app.buttons["base-filter-add"]
        XCTAssertTrue(add.waitForExistence(timeout: 30))
        add.tap()
        XCTAssertTrue(app.buttons["base-filter-prop-0"].waitForExistence(timeout: 30))
        let op = app.buttons["base-filter-op-0"]
        XCTAssertTrue(op.waitForExistence(timeout: 30))
        op.tap()
        choose(app, "contains")
        let value = app.textFields["base-filter-value-0"]
        XCTAssertTrue(value.waitForExistence(timeout: 30))
        value.tap()
        value.typeText("Zen")
        app.buttons["base-filter-save"].tap()
        comes(app.staticTexts["base-total"], "1 results")
        comes(cell(app, 0, 0, 0), "Zen")
        XCTAssertFalse(cell(app, 1, 0, 0).exists)
        // and by one written as a formula, in place of it
        bar(app, "base-filter")
        let first = app.buttons["base-filter-prop-0"]
        XCTAssertTrue(first.waitForExistence(timeout: 30))
        first.swipeLeft()
        app.buttons["Delete"].tap()
        app.buttons["base-filter-formula"].tap()
        let source = app.textFields["base-filter-source-0"]
        XCTAssertTrue(source.waitForExistence(timeout: 30))
        source.tap()
        source.typeText("pages > 50")
        app.buttons["base-filter-save"].tap()
        comes(app.staticTexts["base-total"], "2 results")
        comes(cell(app, 1, 0, 0), "Dune")
        XCTAssertFalse(cell(app, 1, 1, 0).exists)
    }

    /// A cell is edited by its kind and a checkbox ticked: the note has it in its front
    /// matter. Undo takes each change back, and redo makes it again.
    func testCellsAreEditedAndTakenBack() {
        let app = opened(hooks: true)
        XCTAssertFalse(app.buttons["base-undo"].isEnabled)
        // an editor that is given up changes nothing, and leaves nothing to take back
        tap(app, cell(app, 0, 0, 1))
        retype(app.textFields["base-cell-text"], " given up ")
        app.buttons["Cancel"].tap()
        comes(cell(app, 0, 0, 1), "status: reading")
        XCTAssertFalse(app.buttons["base-undo"].isEnabled)
        tap(app, cell(app, 0, 0, 1))
        retype(app.textFields["base-cell-text"], "paused")
        app.buttons["base-cell-save"].tap()
        comes(cell(app, 0, 0, 1), "status: paused")
        comes(cell(app, 0, 0, 3), "0")
        tap(app, cell(app, 0, 0, 3))
        comes(cell(app, 0, 0, 3), "1")
        // undo takes the tick back, redo makes it again; undone twice, the text is back too
        bar(app, "base-undo")
        comes(cell(app, 0, 0, 3), "0")
        bar(app, "base-undo")
        comes(cell(app, 0, 0, 1), "status: reading")
        bar(app, "base-redo")
        comes(cell(app, 0, 0, 1), "status: paused")
        bar(app, "base-redo")
        comes(cell(app, 0, 0, 3), "1")
        // the note has both
        tap(app, cell(app, 0, 0, 0))
        shows(app, "Dune")
        onDisk(app, "status: paused")
        onDisk(app, "done: true")
    }

    /// A view is added and renamed: the file of the base has it.
    func testAViewIsAddedAndRenamed() {
        let app = opened(hooks: true)
        bar(app, "base-views", "Add view", "List")
        XCTAssertTrue(drawn(app, "base-list").waitForExistence(timeout: 30))
        bar(app, "base-views", "View settings")
        retype(app.textFields["base-view-name"], "Shelf")
        app.buttons["base-done"].tap()
        comes(app.buttons["base-views"], "Shelf")
        onDisk(app, "name: Shelf")
        onDisk(app, "type: list")
        // the first view is still there, and shown again
        bar(app, "base-views", "base-view-0")
        XCTAssertTrue(drawn(app, "base-table").waitForExistence(timeout: 30))
    }

    /// A base inside a note is drawn in place; a new base is made, and one is put into a note.
    func testABaseIsEmbeddedMadeAndInserted() {
        let app = launched(hooks: true, files: files)
        openFolder(app, "Vault")
        read(app, "Note.md", title: "Note")
        XCTAssertTrue(app.buttons["base-open"].waitForExistence(timeout: 30))
        comes(cell(app, 0, 0, 0), "Dune")
        comes(cell(app, 0, 2, 0), "Zen")
        XCTAssertTrue(app.staticTexts["Below the base."].exists)
        // (a row opens its note from there too)
        cell(app, 0, 1, 0).tap()
        shows(app, "Emma")
        // a new base: a file of the vault, shown in its tab
        app.buttons["palette"].tap()
        pick(app, "Create new base", "Bases: Create new base")
        XCTAssertTrue(drawn(app, "base-tab").waitForExistence(timeout: 30))
        XCTAssertTrue(app.buttons["base-views"].waitForExistence(timeout: 30))
        showTree(app)
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'tree-' AND identifier ENDSWITH '.base' AND identifier != 'tree-Books.base'")).firstMatch.waitForExistence(timeout: 30))
        // a base put into a note: a block of the note, drawn in place
        read(app, "Empty.md", title: "Empty")
        app.buttons["palette"].tap()
        pick(app, "Insert new base", "Bases: Insert new base")
        XCTAssertTrue(drawn(app, "base-table").waitForExistence(timeout: 30))
        onDisk(app, "```base")
    }
}
