import XCTest

/// The graph (A10 of IPHONEPLAN.md): a dot for each note of the vault, which come to
/// rest; a tap on a dot opens its note, and the note that was looked at is marked; a new
/// note has its dot. The vault is one the test puts into the app's own Documents folder.
final class GraphTests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    private let files = [
        "Vault/Hub.md": "[[Plan]], [[Ideas]], [[People]] and [[sub/Deep]]\n",
        "Vault/Plan.md": "[[Ideas]] and [[Tasks]]\n",
        "Vault/Ideas.md": "[[Tasks]]\n",
        "Vault/Tasks.md": "to do\n",
        "Vault/People.md": "[[Hub]]\n",
        "Vault/sub/Deep.md": "[[Plan]]\n",
        "Vault/Lonely.md": "alone\n",
    ]

    private func node(_ app: XCUIApplication, _ rel: String) -> XCUIElement {
        drawn(app, "graph-node-\(rel)")
    }

    /// The graph is shown and its dots have come to rest.
    private func settled(_ app: XCUIApplication, file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertTrue(drawn(app, "graph-settled").waitForExistence(timeout: 120), "the graph does not come to rest", file: file, line: line)
    }

    func testTheGraphShowsTheNotesAndOpensOne() throws {
        let app = launched(files: files)
        openFolder(app, "Vault")
        read(app, "Hub.md", title: "Hub")
        app.buttons["palette"].tap()
        pick(app, "Open graph view", "Open graph view")
        // it moves, and then it rests: a dot for each note, the one looked at marked
        settled(app)
        XCTAssertFalse(drawn(app, "graph-moving").exists)
        for rel in files.keys.map({ String($0.dropFirst("Vault/".count)) }) {
            XCTAssertTrue(node(app, rel).waitForExistence(timeout: 30), rel)
        }
        XCTAssertEqual(app.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH 'graph-node-'")).count, files.count)
        XCTAssertEqual(node(app, "sub/Deep.md").label, "Deep")
        XCTAssertTrue(node(app, "Hub.md").isSelected)
        XCTAssertFalse(node(app, "Plan.md").isSelected)
        try shot("graph")
        // a tap on a dot opens its note; Back shows the graph again
        node(app, "Lonely.md").tap()
        shows(app, "Lonely")
        app.buttons["back"].tap()
        settled(app)
        XCTAssertTrue(node(app, "Lonely.md").waitForExistence(timeout: 30))
        // a new note has its dot
        app.buttons["palette"].tap()
        pick(app, "Create new note", "Create new note")
        shows(app, "Untitled")
        app.buttons["back"].tap()
        settled(app)
        XCTAssertTrue(node(app, "Untitled.md").waitForExistence(timeout: 30))
        XCTAssertTrue(node(app, "Hub.md").exists)
    }
}
