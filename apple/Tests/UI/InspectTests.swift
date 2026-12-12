import XCTest

/// The search and what is beside a note (A5 of IPHONEPLAN.md): the search in all files
/// opens a note at a line, a tag searches, the inspector lists what the core knows about
/// a note, a snapshot is put back, a template goes in, the daily, the unique and a random
/// note are shown, and the note composer extracts and merges.
final class InspectTests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    /// A long note: its last heading and line are out of sight at first.
    private let long = ["# Top", ""] + (1...120).flatMap { ["Line \($0)", ""] } + ["## Far away", "needle in the haystack"]

    private var files: [String: String] {
        [
            "Vault/Home.md": "---\nstatus: draft\n---\n# Home\n\nSee [[Plan]] and [[Nowhere]] under #garden.\n\n## Later\nthe end\n",
            "Vault/Plan.md": "# Plan\n\nBack to [[Home]].\n",
            "Vault/Diary.md": "Went home early.\n",
            "Vault/Long.md": long.joined(separator: "\n") + "\n",
            "Vault/Note.md": "",
            // (the tag in its properties alone, and another that begins alike)
            "Vault/Seeds.md": "---\ntags: [garden]\n---\nfor the #gardening season\n",
            "Vault/Templates/Meeting.md": "## Agenda for {{title}}\n",
        ]
    }

    /// Show the file `rel` of the open vault.
    private func open(_ app: XCUIApplication, _ rel: String, title: String) {
        showTree(app)
        let row = app.buttons["tree-\(rel)"]
        XCTAssertTrue(row.waitForExistence(timeout: 30))
        row.tap()
        shows(app, title)
    }

    /// `element` is on the screen, where a tap reaches it.
    private func inSight(_ element: XCUIElement, file: StaticString = #filePath, line: UInt = #line) {
        let there = XCTNSPredicateExpectation(predicate: NSPredicate(format: "exists == true AND hittable == true"), object: element)
        XCTAssertEqual(XCTWaiter().wait(for: [there], timeout: 30), .completed, "\(element) is not in sight", file: file, line: line)
    }

    /// The text view holds `held`, once what was done has arrived.
    private func holds(_ text: XCUIElement, _ held: String, file: StaticString = #filePath, line: UInt = #line) {
        let arrived = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value == %@", held), object: text)
        if XCTWaiter().wait(for: [arrived], timeout: 30) != .completed {
            XCTFail("the text is \(String(reflecting: text.value as? String ?? "")), not \(String(reflecting: held))", file: file, line: line)
        }
    }

    /// Run the command `name` of the palette, found by `query`. `text`: the editor the
    /// cursor is in, where the bar of the shell is under the keyboard (⌘P opens the
    /// palette then; the simulator now and then drops the modifier, so it is asked again).
    private func command(_ app: XCUIApplication, _ query: String, _ name: String, from text: XCUIElement? = nil) {
        if let text {
            for _ in 0..<3 where !app.searchFields.firstMatch.exists {
                text.typeKey("p", modifierFlags: .command)
                _ = app.searchFields.firstMatch.waitForExistence(timeout: 5)
            }
        } else {
            app.buttons["palette"].tap()
        }
        pick(app, query, name)
    }

    /// The inspector, and its row `id` scrolled to where a tap reaches it.
    private func inspected(_ app: XCUIApplication, _ id: String, file: StaticString = #filePath, line: UInt = #line) -> XCUIElement {
        let list = app.collectionViews["inspector"]
        // (it may be on its way in: a command of the palette showed it)
        if !list.waitForExistence(timeout: 3) {
            app.buttons["inspector-toggle"].tap()
        }
        XCTAssertTrue(list.waitForExistence(timeout: 30), file: file, line: line)
        let row = list.descendants(matching: .any).matching(identifier: id).firstMatch
        for _ in 0..<8 where !(row.exists && row.isHittable) {
            list.swipeUp(velocity: .slow)
        }
        XCTAssertTrue(row.exists && row.isHittable, "\(id) is not listed", file: file, line: line)
        return row
    }

    /// The search finds a line of a note and opens the note there, in Live Preview and in
    /// the reading view; a tap on a tag of a note searches for the tag.
    func testTheSearchOpensALineAndATagSearches() {
        let app = launched(files: files)
        openFolder(app, "Vault")
        let needle = long.count - 1

        app.buttons["search"].tap()
        let field = app.searchFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 30))
        field.tap()
        field.typeText("needle")
        let hit = app.buttons["hit-Long.md-\(needle)"]
        XCTAssertTrue(hit.waitForExistence(timeout: 30))
        XCTAssertTrue(hit.label.contains("needle in the haystack"), hit.label)
        hit.tap()
        // (a new tab shows a note in Live Preview: its last line is scrolled to)
        shows(app, "Long")
        XCTAssertTrue(app.scrollViews["live"].waitForExistence(timeout: 30))
        inSight(drawn(app, "text-\(needle)"))

        // the same from the reading view of another note
        read(app, "Home.md", title: "Home")
        app.buttons["search"].tap()
        XCTAssertTrue(field.waitForExistence(timeout: 30))
        // (what was searched for is there still)
        XCTAssertEqual(field.value as? String, "needle")
        XCTAssertTrue(hit.waitForExistence(timeout: 30))
        hit.tap()
        // (the tab shows its notes in the reading view now)
        shows(app, "Long")
        XCTAssertTrue(app.scrollViews["reading"].waitForExistence(timeout: 30))
        inSight(drawn(app, "text-\(needle)"))

        // a tag of a note lists the notes that carry it: in their text, or in their
        // properties alone; not one whose tag only begins alike
        read(app, "Home.md", title: "Home")
        let tag = app.links["#garden"]
        XCTAssertTrue(tag.waitForExistence(timeout: 30))
        tag.tap()
        tagged(app)
    }

    /// The notes of the tag `#garden` are listed.
    private func tagged(_ app: XCUIApplication, file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertTrue(app.navigationBars["#garden"].waitForExistence(timeout: 30), file: file, line: line)
        XCTAssertTrue(app.buttons["hit-Home.md-5"].waitForExistence(timeout: 30), file: file, line: line)
        XCTAssertTrue(app.buttons["hit-Seeds.md"].exists, file: file, line: line)
        XCTAssertFalse(app.buttons["hit-Seeds.md-3"].exists, file: file, line: line)
        XCTAssertFalse(app.searchFields.firstMatch.exists, file: file, line: line)
    }

    /// The inspector lists the note as it is typed: asked again when it is opened, and
    /// while it is beside the note (iPad) once what was typed is saved.
    func testTheInspectorFollowsWhatIsTyped() {
        if onAnIPad {
            // (beside the file tree and the inspector the note has room in landscape alone)
            XCUIDevice.shared.orientation = .landscapeLeft
            addTeardownBlock { XCUIDevice.shared.orientation = .portrait }
        }
        let app = launched(files: files)
        openFolder(app, "Vault")
        open(app, "Note.md", title: "Note")
        source(app)
        let text = app.textViews["note-text"]
        text.tap()
        text.typeText("# Fresh")
        holds(text, "# Fresh")
        // (the keyboard is over the bar of the shell: the palette opens the inspector)
        command(app, "right sidebar", "Toggle right sidebar", from: text)
        let heading = inspected(app, "inspector-heading-0")
        // (⌘P that arrived without its modifier is a letter of the heading)
        XCTAssertEqual(heading.label, String((text.value as? String ?? "").dropFirst(2)))
        if onAnIPad {
            text.tap()
            text.typeText(" start")
            let followed = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label CONTAINS %@", "start"), object: heading)
            XCTAssertEqual(XCTWaiter().wait(for: [followed], timeout: 30), .completed, heading.label)
        }
    }

    /// The inspector lists the notes that link to the note and one that only names it, the
    /// note's own links, its headings and properties and the tags of the vault; a link
    /// opens its note, a heading is scrolled to, a tag is searched.
    func testTheInspectorListsWhatIsBesideANote() {
        let app = launched(files: files)
        openFolder(app, "Vault")
        read(app, "Home.md", title: "Home")

        XCTAssertTrue(inspected(app, "inspector-backlink-Plan.md").label.contains("Back to [[Home]]."))
        XCTAssertTrue(inspected(app, "inspector-mention-Diary.md").label.contains("Diary"))
        XCTAssertTrue(inspected(app, "inspector-outgoing-Nowhere").label.contains("not created yet"))
        XCTAssertTrue(inspected(app, "inspector-heading-7").label.contains("Later"))
        XCTAssertTrue(inspected(app, "inspector-property-status").label.contains("draft"))
        XCTAssertTrue(inspected(app, "inspector-tag-#garden").label.contains("2"))
        // a link of the note opens what it leads to
        app.collectionViews["inspector"].swipeDown()
        inspected(app, "inspector-outgoing-Plan").tap()
        shows(app, "Plan")
        // (and that note links back)
        XCTAssertTrue(inspected(app, "inspector-outgoing-Home").exists)

        // a heading far down is scrolled to
        if app.buttons["inspector-done"].exists {
            app.buttons["inspector-done"].tap()
        }
        read(app, "Long.md", title: "Long")
        let far = long.count - 2
        XCTAssertFalse(drawn(app, "heading-\(far)").isHittable)
        inspected(app, "inspector-heading-\(far)").tap()
        // (beside a narrow file the inspector lies over it, and the file is dimmed: put away)
        if onAnIPad {
            app.buttons["inspector-toggle"].tap()
        }
        inSight(drawn(app, "heading-\(far)"))

        // a tag of the vault lists its notes
        inspected(app, "inspector-tag-#garden").tap()
        tagged(app)
    }

    /// A save keeps a snapshot of the note; after more was typed, the file recovery lists
    /// it, shows its text and puts it back.
    func testASnapshotIsPutBack() {
        let app = launched(hooks: true, files: files)
        openFolder(app, "Vault")
        open(app, "Note.md", title: "Note")
        source(app)
        let text = app.textViews["note-text"]
        text.tap()
        text.typeText("first")
        holds(text, "first")
        // (saved at once: the first save of a note keeps a snapshot)
        app.buttons["disk"].tap()
        XCTAssertTrue(app.staticTexts["disk"].waitForExistence(timeout: 30))
        text.typeText(" second")
        holds(text, "first second")

        command(app, "recovery", "File recovery: Open saved snapshots", from: text)
        let snapshot = app.buttons["snapshot-0"]
        XCTAssertTrue(snapshot.waitForExistence(timeout: 30))
        snapshot.tap()
        let kept = app.staticTexts["snapshot-text"]
        XCTAssertTrue(kept.waitForExistence(timeout: 30))
        XCTAssertEqual(kept.label, "first")
        app.buttons["snapshot-restore"].tap()
        holds(text, "first")
    }

    /// A template is put into the note with its placeholders filled in; the daily note is
    /// made, a unique note is made, and a random note is another one.
    func testATemplateAndTheDailyUniqueAndRandomNotes() {
        let app = launched(files: files)
        openFolder(app, "Vault")
        open(app, "Note.md", title: "Note")
        source(app)
        let text = app.textViews["note-text"]

        command(app, "template", "Insert template")
        pick(app, "meet", "Meeting")
        let filled = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value CONTAINS %@", "## Agenda for Note"), object: text)
        XCTAssertEqual(XCTWaiter().wait(for: [filled], timeout: 30), .completed, String(reflecting: text.value))

        command(app, "daily", "Open today's daily note")
        let day = DateFormatter()
        day.dateFormat = "yyyy-MM-dd"
        day.locale = Locale(identifier: "en_US_POSIX")
        let today = day.string(from: Date())
        shows(app, today)

        command(app, "unique", "Create new unique note")
        let unique = app.navigationBars.matching(NSPredicate(format: "identifier MATCHES %@", "[0-9]{12}")).firstMatch
        XCTAssertTrue(unique.waitForExistence(timeout: 30))

        command(app, "random", "Open random note")
        XCTAssertTrue(unique.waitForNonExistence(timeout: 30))
        showTree(app)
        XCTAssertTrue(app.buttons["tree-\(today).md"].waitForExistence(timeout: 30))
    }

    /// The note composer: what is selected becomes a note of its own with a link left
    /// behind, and a note is merged into another.
    func testTheComposerExtractsASelectionAndMerges() {
        let app = launched(files: files)
        openFolder(app, "Vault")
        open(app, "Note.md", title: "Note")
        source(app)
        let text = app.textViews["note-text"]
        text.tap()
        text.typeText("Apart keep")
        holds(text, "Apart keep")
        // (the first word is selected, as a finger selects it)
        // (⌘P that arrives without its modifier is typed over the word: taken back, and asked again)
        for _ in 0..<3 where !app.searchFields.firstMatch.exists {
            text.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 30, dy: 18)).doubleTap()
            text.typeKey("p", modifierFlags: .command)
            if !app.searchFields.firstMatch.waitForExistence(timeout: 5), text.value as? String != "Apart keep" {
                app.buttons["bar-undo"].tap()
                holds(text, "Apart keep")
            }
        }
        command(app, "extract", "Note composer: Extract current selection", from: text)
        holds(text, "[[Apart]] keep")
        open(app, "Apart.md", title: "Apart")
        holds(text, "Apart")

        command(app, "merge", "Note composer: Merge current file with another file…")
        pick(app, "note", "Note")
        shows(app, "Note")
        showTree(app)
        XCTAssertTrue(app.buttons["tree-Apart.md"].waitForNonExistence(timeout: 30))
    }
}
