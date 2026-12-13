import XCTest

/// Git as a user does it (A6 of IPHONEPLAN.md): a repository begun, a commit with who
/// makes it, the colours and letters of what changed, the history and the changes of a
/// file; a clone, a push and a pull against a remote that is a folder of the test's own
/// (no network), with somebody else pushing to it (`Hooks.otherSide` of the app); a merge
/// that stops at a conflict, settled and concluded, and one given up.
final class GitTests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
        // (on its side an iPad has the room to show changes side by side)
        if onAnIPad {
            XCUIDevice.shared.orientation = .landscapeLeft
        }
    }

    override func tearDown() {
        XCUIDevice.shared.orientation = .portrait
    }

    /// The Git panel: a sheet, behind its button (on an iPhone that is with the file tree).
    private func openGit(_ app: XCUIApplication, file: StaticString = #filePath, line: UInt = #line) {
        let panel = app.collectionViews["git"]
        if !panel.exists {
            if !onAnIPad {
                showTree(app)
            }
            let button = app.buttons["git-panel"]
            XCTAssertTrue(button.waitForExistence(timeout: 30), file: file, line: line)
            button.tap()
        }
        XCTAssertTrue(panel.waitForExistence(timeout: 30), file: file, line: line)
    }

    /// The button `id` of the panel, scrolled to where it can be tapped: the panel is a
    /// list, which has only the rows that are in sight.
    private func inPanel(_ app: XCUIApplication, _ id: String, file: StaticString = #filePath, line: UInt = #line) -> XCUIElement {
        let element = app.buttons[id]
        let panel = app.collectionViews["git"]
        // (below what git said, which stands over the top of the list)
        let said = drawn(app, "git-said")
        _ = element.waitForExistence(timeout: 3)
        // (dragged a little at a time, away from the keyboard: a swipe down would put
        // the sheet away)
        let drag = { (from: Double, to: Double) in
            panel.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: from)).press(forDuration: 0.1, thenDragTo: panel.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: to)))
        }
        for turn in 0..<10 {
            let top = said.exists ? said.frame.maxY : panel.frame.minY + 60
            if element.exists, element.frame.minY >= top, element.frame.maxY <= panel.frame.maxY {
                break
            }
            if element.exists ? element.frame.minY < top : turn >= 4 {
                drag(0.25, 0.5)
            } else {
                drag(0.5, 0.2)
            }
        }
        XCTAssertTrue(element.exists, "\(id) is not reached", file: file, line: line)
        return element
    }

    /// Tap the button `id` of the panel, in its middle.
    private func tapIn(_ app: XCUIApplication, _ id: String, file: StaticString = #filePath, line: UInt = #line) {
        inPanel(app, id, file: file, line: line).coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
    }

    /// The panel is put away.
    private func closeGit(_ app: XCUIApplication) {
        let done = app.buttons["git-done"]
        if done.exists {
            done.tap()
            XCTAssertTrue(done.waitForNonExistence(timeout: 30))
        }
    }

    /// What git said last begins with `words`.
    private func said(_ app: XCUIApplication, _ words: String, file: StaticString = #filePath, line: UInt = #line) {
        let said = drawn(app, "git-said")
        let arrived = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label BEGINSWITH %@", words), object: said)
        if XCTWaiter().wait(for: [arrived], timeout: 60) != .completed {
            let alert = app.alerts.firstMatch
            XCTFail("git said “\(said.exists ? said.label : "nothing")”, not “\(words)…”\(alert.exists ? "; asked: \(alert.label)" : "")", file: file, line: line)
        }
    }

    /// The label of `element` has `words` in it, once what was done has arrived.
    private func tells(_ element: XCUIElement, _ words: String, file: StaticString = #filePath, line: UInt = #line) {
        let arrived = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label CONTAINS %@", words), object: element)
        if XCTWaiter().wait(for: [arrived], timeout: 60) != .completed {
            XCTFail("“\(element.exists ? element.label : "nothing")” has no “\(words)”", file: file, line: line)
        }
    }

    /// Commit all of the vault with this message from the panel; the first time git asks
    /// who commits (`identity`).
    private func commit(_ app: XCUIApplication, _ message: String, identity: Bool = false) {
        openGit(app)
        if !message.isEmpty {
            _ = inPanel(app, "git-commit")
            let field = app.textFields["git-message"].exists ? app.textFields["git-message"] : app.textViews["git-message"]
            XCTAssertTrue(field.waitForExistence(timeout: 30))
            field.tap()
            field.typeText(message)
            // (the keyboard, which may lie over the button, goes when the list is moved)
            let panel = app.collectionViews["git"]
            panel.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.2)).press(forDuration: 0.1, thenDragTo: panel.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.14)))
        }
        tapIn(app, "git-commit")
        if identity {
            let asked = app.alerts.firstMatch
            XCTAssertTrue(asked.waitForExistence(timeout: 30))
            XCTAssertTrue(asked.label.contains("Git does not know your name"), asked.label)
            asked.textFields.element(boundBy: 0).typeText("Ann")
            asked.textFields.element(boundBy: 1).tap()
            asked.textFields.element(boundBy: 1).typeText("ann@example.invalid")
            asked.buttons["Save and commit"].tap()
        }
        said(app, "Committed ")
    }

    /// The note `Welcome.md` as its Markdown, with `text` typed into it where a tap puts
    /// the cursor.
    private func type(_ app: XCUIApplication, _ typed: String) {
        closeGit(app)
        showTree(app)
        app.buttons["tree-Welcome.md"].tap()
        shows(app, "Welcome")
        source(app)
        let text = app.textViews["note-text"]
        text.tap()
        text.typeText(typed)
    }

    /// Somebody else pushes to the remote (the hook of the app): for the `turn`th time
    /// after the first, which makes the remote. The address of the remote.
    private func otherSide(_ app: XCUIApplication, _ turn: Int) -> String {
        let button = app.buttons["other-side"]
        XCTAssertTrue(button.waitForExistence(timeout: 30))
        button.tap()
        let other = app.staticTexts["other"]
        XCTAssertTrue(other.waitForExistence(timeout: 30))
        let pushed = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label == %@", "pushed \(turn)"), object: other)
        if XCTWaiter().wait(for: [pushed], timeout: 60) != .completed {
            XCTFail("the other side: \(other.label)")
        }
        return app.staticTexts["remote"].label
    }

    /// Clone the repository at `url` into a vault `name`, from the list of the vaults.
    private func clone(_ app: XCUIApplication, _ url: String, _ name: String) {
        app.buttons["vaults"].tap()
        let clone = app.buttons["clone"]
        XCTAssertTrue(clone.waitForExistence(timeout: 30))
        clone.tap()
        let asked = app.alerts["Clone a repository"]
        XCTAssertTrue(asked.waitForExistence(timeout: 30))
        asked.textFields.element(boundBy: 0).typeText(url)
        asked.textFields.element(boundBy: 1).tap()
        asked.textFields.element(boundBy: 1).typeText(name)
        asked.buttons["Clone"].tap()
        XCTAssertTrue(app.navigationBars[name].waitForExistence(timeout: 60))
        XCTAssertTrue(app.buttons["tree-Welcome.md"].waitForExistence(timeout: 30))
    }

    /// A vault becomes a repository; its note is told as added, in the tree and in the
    /// panel; the commit asks who makes it; a change is told as one, and shown line by
    /// line; the history lists the commit, and shows what it changed. With the pictures
    /// of the documentation, where the run names a folder for them.
    func testAVaultIsInitialisedCommittedAndCompared() throws {
        let app = launched(files: ["Notes/Welcome.md": "# Welcome\n\nThe first line.\nThe second line.\n", "Notes/Plan.md": "A plan.\n"])
        openFolder(app, "Notes")
        XCTAssertFalse(app.buttons["tree-Welcome.md"].label.contains("Added"))

        openGit(app)
        XCTAssertEqual(drawn(app, "git-summary").label, "This vault is not a git repository.")
        app.buttons["git-init"].tap()
        said(app, "The vault is a git repository now.")
        let change = app.buttons["git-change-Welcome.md"]
        XCTAssertTrue(change.waitForExistence(timeout: 30))
        tells(change, "Added")
        commit(app, "First version", identity: true)
        XCTAssertTrue(change.waitForNonExistence(timeout: 30))
        // the remote: an address git speaks to here, and none it does not
        for (address, answer) in [("git@example.invalid:notes.git", "The remote could not be set."), ("https://example.invalid/notes.git", "")] {
            tapIn(app, "git-set-remote")
            let asked = app.alerts["Set remote"]
            XCTAssertTrue(asked.waitForExistence(timeout: 30))
            asked.textFields.firstMatch.typeText(address)
            asked.buttons["Set remote"].tap()
            if !answer.isEmpty {
                let refused = app.alerts[answer]
                XCTAssertTrue(refused.waitForExistence(timeout: 30))
                refused.buttons["OK"].tap()
            }
        }
        said(app, "The remote is set.")
        _ = inPanel(app, "git-fetch")
        XCTAssertEqual(drawn(app, "git-remote").label, "https://example.invalid/notes.git")
        closeGit(app)

        // a change: a letter in the tree, a row in the panel, its lines in a tab
        type(app, "XYZZY ")
        showTree(app)
        tells(app.buttons["tree-Welcome.md"], "Changes")
        XCTAssertFalse(app.buttons["tree-Plan.md"].label.contains("Changes"))
        openGit(app)
        tells(inPanel(app, "git-change-Welcome.md"), "Changes")
        try shot("git")
        tapIn(app, "git-change-Welcome.md")
        let added = drawn(app, "diff-added")
        XCTAssertTrue(added.waitForExistence(timeout: 30))
        XCTAssertTrue(added.label.hasPrefix("Added: ") && added.label.contains("XYZZY"), added.label)
        XCTAssertTrue(drawn(app, "diff-removed").label.hasPrefix("Deleted: "))
        if onAnIPad {
            // (side by side, where the tab is wide)
            let layout = app.buttons["diff-layout"]
            XCTAssertTrue(layout.waitForExistence(timeout: 30))
            XCTAssertEqual(layout.label, "Side by side")
            layout.tap()
            tells(layout, "One column")
            XCTAssertTrue(added.label.contains("XYZZY"))
        } else {
            XCTAssertFalse(app.buttons["diff-layout"].exists)
        }
        try shot("diff")

        // the history of the file: the commit, and what it changed
        commit(app, "Second version")
        tapIn(app, "git-history")
        let newest = app.buttons["commit-0"]
        XCTAssertTrue(newest.waitForExistence(timeout: 30))
        tells(newest, "Second version")
        tells(app.buttons["commit-1"], "First version")
        XCTAssertTrue(newest.label.contains("Ann"))
        newest.tap()
        XCTAssertTrue(added.waitForExistence(timeout: 30))
        XCTAssertTrue(added.label.contains("XYZZY"), added.label)
        // (back in the file itself)
        app.buttons["diff-open"].tap()
        shows(app, "Welcome")
        XCTAssertTrue(app.buttons["reading"].waitForExistence(timeout: 30))
    }

    /// A repository is cloned into a new vault; a commit is pushed; what somebody else
    /// pushed is pulled, and the note that is open shows it.
    func testAVaultIsClonedPushedAndPulled() {
        let app = launched(hooks: true)
        let remote = otherSide(app, 0)
        clone(app, remote, "Shared")

        type(app, "mine ")
        commit(app, "Mine", identity: true)
        let push = inPanel(app, "git-push")
        tells(push, "↑1")
        push.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        said(app, "Pushed to origin/")
        closeGit(app)

        // somebody else pulls that, writes the note anew and pushes
        _ = otherSide(app, 1)
        if onAnIPad {
            // (the panel is a sheet over the editor of the note, which holds what was typed)
            let text = app.textViews["note-text"]
            XCTAssertTrue(text.waitForExistence(timeout: 30))
            XCTAssertTrue((text.value as? String ?? "").contains("mine "))
            openGit(app)
            tapIn(app, "git-pull")
            said(app, "Updated to ")
            closeGit(app)
            let pulled = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value == %@", "from the other side 1\n"), object: text)
            if XCTWaiter().wait(for: [pulled], timeout: 60) != .completed {
                XCTFail("the note holds \(String(reflecting: text.value as? String ?? ""))")
            }
        } else {
            // (the panel lies over the file tree there: the note is read, and the pull
            // asked for from the palette)
            app.buttons["tree-Welcome.md"].tap()
            app.buttons["reading"].tap()
            XCTAssertTrue(app.scrollViews["reading"].waitForExistence(timeout: 30))
            let was = app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS 'mine '")).firstMatch
            XCTAssertTrue(was.waitForExistence(timeout: 30))
            app.buttons["palette"].tap()
            pick(app, "Git: Pull", "Git: Pull")
            let pulled = app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS 'from the other side 1'")).firstMatch
            XCTAssertTrue(pulled.waitForExistence(timeout: 60))
            XCTAssertFalse(was.exists)
        }
        openGit(app)
        said(app, "Updated to ")
    }

    /// A pull that stops at a conflict lists the file; with the marks of both sides in it
    /// the file is not taken as settled; edited, it is, and a commit concludes the merge.
    /// Another merge that stops is given up, after a question.
    func testAConflictIsSettledAndAMergeAborted() {
        let app = launched(hooks: true)
        let remote = otherSide(app, 0)
        clone(app, remote, "Shared")

        // both sides change the note
        type(app, "mine ")
        commit(app, "Mine", identity: true)
        closeGit(app)
        _ = otherSide(app, 1)
        openGit(app)
        tapIn(app, "git-pull")
        said(app, "The merge stopped: 1 files conflict.")
        let conflict = app.buttons["git-conflict-Welcome.md"]
        XCTAssertTrue(conflict.waitForExistence(timeout: 30))
        XCTAssertTrue(inPanel(app, "git-change-Welcome.md").label.contains("Conflicts"))
        tapIn(app, "git-resolve-Welcome.md")
        let refused = app.alerts["The file was not marked as resolved."]
        XCTAssertTrue(refused.waitForExistence(timeout: 30))
        refused.buttons["OK"].tap()

        // settled by hand: the text of both sides and the marks go, one line stays
        tapIn(app, "git-conflict-Welcome.md")
        shows(app, "Welcome")
        source(app)
        let text = app.textViews["note-text"]
        let held = text.value as? String ?? ""
        XCTAssertTrue(held.contains("<<<<<<<") && held.contains("mine ") && held.contains("from the other side 1"), held)
        // (a tap below the text puts the cursor at its end)
        text.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.9)).tap()
        text.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: held.count) + "settled\n")
        // (the tap may have put the cursor before the last line end)
        // (what was typed arrives key by key: the text is asked for once all of it is there)
        let settled = app.textViews.matching(NSPredicate(format: "identifier == 'note-text' AND value BEGINSWITH 'settled'")).firstMatch
        XCTAssertTrue(settled.waitForExistence(timeout: 30), "\(text.value ?? "")")
        XCTAssertEqual((text.value as? String)?.trimmingCharacters(in: .newlines), "settled")
        openGit(app)
        tapIn(app, "git-resolve-Welcome.md")
        said(app, "“Welcome.md” is marked as resolved.")
        XCTAssertTrue(conflict.waitForNonExistence(timeout: 30))
        commit(app, "")
        let abort = app.buttons["git-abort"]
        XCTAssertTrue(abort.waitForNonExistence(timeout: 30))

        // once more, and this merge is given up
        type(app, "again ")
        commit(app, "Mine again")
        closeGit(app)
        _ = otherSide(app, 2)
        openGit(app)
        tapIn(app, "git-pull")
        said(app, "The merge stopped: 1 files conflict.")
        tapIn(app, "git-abort")
        let asked = app.alerts["Abort the merge?"]
        XCTAssertTrue(asked.waitForExistence(timeout: 30))
        asked.buttons["Abort merge"].tap()
        said(app, "The merge was aborted.")
        XCTAssertTrue(abort.waitForNonExistence(timeout: 30))
        XCTAssertFalse(app.buttons["git-change-Welcome.md"].exists)
    }
}
