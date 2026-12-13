import XCTest

/// The reading view of a note (A2 of IPHONEPLAN.md): every kind of block is drawn, and a
/// tap does what the core makes of it. The vault is one the test puts into the app's own
/// Documents folder before the app starts.
final class ReadingTests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    /// A note with every kind of block, line by line: a block is found by the line it
    /// starts on (`at`).
    private let all = [
        "---",
        "kind: sample",
        "---",
        "# Every block",
        "",
        "Plain with **bold**, *italic*, `code`, ==mark==, ~~gone~~, #tag, $x^2$, a note[^1], one^[in place], [[Nowhere]] and [web](https://example.org).",
        "Go to [[Other]].",
        "",
        "- bullet",
        "  - nested",
        "1. first",
        "- [ ] open task",
        "- [x] done task",
        "",
        "> quoted",
        "",
        "> [!tip] Hint",
        "> callout body",
        "",
        "```rust",
        "fn main() {}",
        "```",
        "",
        "| A | B |",
        "| --- | --- |",
        "| 1 | 2 |",
        "",
        "$$",
        "y = x",
        "$$",
        "",
        "```mermaid",
        "graph TD",
        "  A[Start] --> B{Choice}",
        "  B -->|yes| C(Done)",
        "```",
        "",
        "![[pic.png|120]]",
        "![[draw.svg]]",
        "![[doc.pdf]]",
        "![[tone.wav]]",
        "![[Part#Section]]",
        "![[Rows.base]]",
        "![[nothing.png]]",
        "",
        "---",
        "",
        "## Folded",
        "under the fold",
        "",
        "## After",
        "[^1]: The footnote.",
    ]

    /// A long note, with a heading far down.
    private let long = ["# Top", ""] + (1...120).flatMap { ["Line \($0)", ""] } + ["## Far away", "the end"]

    /// The line of `all` that is `text`.
    private func at(_ text: String) -> Int {
        all.firstIndex(of: text)!
    }

    /// The vault of these tests: the note of every block, what it embeds, and a note that
    /// links to it.
    private var files: [String: String] {
        let base64 = { (data: Data) in "base64:" + data.base64EncodedString() }
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let png = UIGraphicsImageRenderer(size: CGSize(width: 240, height: 160), format: format).pngData { context in
            UIColor.systemTeal.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 240, height: 160))
        }
        let pdf = UIGraphicsPDFRenderer(bounds: CGRect(x: 0, y: 0, width: 200, height: 200)).pdfData { context in
            context.beginPage()
            ("A page" as NSString).draw(at: CGPoint(x: 20, y: 20))
        }
        // (a tenth of a second of silence: 8000 samples a second, one byte each)
        let samples = 800
        var wav = Data("RIFF".utf8)
        let number = { (n: Int, bytes: Int) in Data((0..<bytes).map { UInt8(n >> (8 * $0) & 0xff) }) }
        wav += number(36 + samples, 4) + Data("WAVEfmt ".utf8) + number(16, 4) + number(1, 2) + number(1, 2)
        wav += number(8000, 4) + number(8000, 4) + number(1, 2) + number(8, 2) + Data("data".utf8) + number(samples, 4)
        wav += Data(repeating: 128, count: samples)
        return [
            "Vault/All.md": all.joined(separator: "\n") + "\n",
            "Vault/Other.md": "see [[All]] here\n\nand [[Long#Far away]]\n",
            "Vault/Part.md": "intro\n\n## Section\ninside the section\n\n## Rest\nnot shown\n",
            "Vault/Long.md": long.joined(separator: "\n") + "\n",
            "Vault/Rows.base": "views:\n  - type: table\n    name: Table\n    limit: 3\n",
            "Vault/pic.png": base64(png),
            "Vault/doc.pdf": base64(pdf),
            "Vault/tone.wav": base64(wav),
            "Vault/draw.svg": "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"80\" height=\"40\"><rect width=\"80\" height=\"40\" fill=\"#cc3300\"/></svg>\n",
        ]
    }

    /// Every kind of block of the note is drawn: found by its kind and its line, and
    /// saying what the note holds there.
    func testEveryKindOfBlockIsDrawn() {
        let app = launched(files: files)
        openFolder(app, "Vault")
        read(app, "All.md", title: "All")

        let block = { (kind: String, line: String) in self.drawn(app, "\(kind)-\(self.at(line))") }
        let says = { (element: XCUIElement, text: String) in
            self.reach(app, element)
            XCTAssertTrue(element.label.contains(text), "“\(element.label)” does not say “\(text)”")
        }
        XCTAssertTrue(drawn(app, "properties-0").exists)
        XCTAssertTrue(app.staticTexts["sample"].exists)
        says(block("heading", "# Every block"), "Every block")
        // (inline: the marks are gone, math is drawn as text, footnotes are numbered)
        says(drawn(app, "text-\(at("# Every block") + 2)"), "Plain with bold, italic, code, mark, gone, #tag, x², a note[1], one[2], Nowhere and web.")
        says(block("item", "- bullet"), "bullet")
        says(block("item", "  - nested"), "nested")
        says(block("item", "1. first"), "first")
        XCTAssertEqual(block("task", "- [ ] open task").value as? String, "0")
        XCTAssertEqual(block("task", "- [x] done task").value as? String, "1")
        says(block("quote", "> quoted"), "quoted")
        reach(app, app.staticTexts["callout body"])
        XCTAssertTrue(app.staticTexts["Hint"].exists)
        says(block("code", "```rust"), "fn main() {}")
        reach(app, block("table", "| A | B |"))
        XCTAssertTrue(app.staticTexts["B"].exists && app.staticTexts["2"].exists)
        says(block("math", "$$"), "y = x")
        // (the chart is the core's: its boxes are named)
        says(app.images["mermaid-\(at("```mermaid"))"], "Start, Choice, Done")

        // the embeds: a picture the system reads, one the core draws, a PDF, a sound, a
        // section of a note, a base by its name, and a file that is not there
        let embed = { (line: String) in "embed-\(self.at(line))" }
        reach(app, app.images[embed("![[pic.png|120]]")])
        XCTAssertEqual(app.images[embed("![[pic.png|120]]")].frame.width, 120, accuracy: 1)
        reach(app, app.images[embed("![[draw.svg]]")])
        XCTAssertEqual(app.images[embed("![[draw.svg]]")].frame.width, 80, accuracy: 1)
        reach(app, drawn(app, embed("![[doc.pdf]]")))
        says(app.buttons[embed("![[tone.wav]]")], "tone.wav")
        reach(app, app.buttons["Part > Section"])
        XCTAssertTrue(app.staticTexts["inside the section"].exists)
        XCTAssertFalse(app.staticTexts["not shown"].exists)
        reach(app, app.buttons["base-open"])
        says(app.buttons["base-open"], "Rows.base")
        XCTAssertTrue(drawn(app, "base-table").exists)
        says(drawn(app, embed("![[nothing.png]]")), "“nothing.png” could not be found.")
        says(block("heading", "## Folded"), "Folded")
        says(block("footnote", "[^1]: The footnote."), "The footnote.")

        // under the note: the notes that link to it
        says(app.staticTexts["backlinks"], "Linked mentions  1")
        XCTAssertTrue(app.staticTexts["see [[All]] here"].exists)
        reach(app, app.buttons["backlink-Other.md"])
        // (clear of the edge of the screen, where a tap is the system's)
        app.scrollViews["reading"].swipeUp(velocity: .slow)
        app.buttons["backlink-Other.md"].tap()
        shows(app, "Other")
    }

    /// A tap is the core's to act on: a task is ticked in the text of the note, a fold
    /// hides what is under its heading, a link opens its note.
    func testATaskAFoldAndALink() {
        let app = launched(files: files)
        openFolder(app, "Vault")
        read(app, "All.md", title: "All")

        let task = drawn(app, "task-\(at("- [ ] open task"))")
        reach(app, task)
        task.tap()
        let ticked = app.switches.matching(NSPredicate(format: "identifier == %@ AND value == '1'", task.identifier)).firstMatch
        XCTAssertTrue(ticked.waitForExistence(timeout: 30))
        app.buttons["reading"].tap()
        source(app)
        let text = app.textViews["note-text"]
        XCTAssertTrue(text.waitForExistence(timeout: 30))
        XCTAssertTrue((text.value as? String ?? "").contains("- [x] open task\n- [x] done task"))
        app.buttons["reading"].tap()

        let fold = app.buttons["fold-\(at("## Folded"))"]
        let under = drawn(app, "text-\(at("under the fold"))")
        reach(app, under)
        XCTAssertEqual(fold.label, "Fold")
        fold.tap()
        XCTAssertTrue(under.waitForNonExistence(timeout: 30))
        XCTAssertTrue(drawn(app, "heading-\(at("## After"))").exists)
        XCTAssertEqual(fold.label, "Unfold")
        fold.tap()
        XCTAssertTrue(under.waitForExistence(timeout: 30))
        // all that folds, by the palette
        app.buttons["palette"].tap()
        pick(app, "fold all", "Fold all headings and lists")
        XCTAssertTrue(under.waitForNonExistence(timeout: 30))
        app.buttons["palette"].tap()
        pick(app, "unfold all", "Unfold all headings and lists")
        reach(app, under)

        app.scrollViews["reading"].swipeDown(velocity: .fast)
        app.scrollViews["reading"].swipeDown(velocity: .fast)
        let link = app.links["Other"]
        reach(app, link)
        link.tap()
        shows(app, "Other")
        XCTAssertTrue(app.staticTexts["text-0"].waitForExistence(timeout: 30))
    }

    /// A heading far down a long note is brought in sight when the outline is asked for
    /// it, and when a link leads to it from another note (`Effect.showLine`).
    func testTheOutlineAndALinkScrollToAHeading() {
        let app = launched(files: files)
        openFolder(app, "Vault")
        read(app, "Long.md", title: "Long")

        let line = long.firstIndex(of: "## Far away")!
        let far = drawn(app, "heading-\(line)")
        XCTAssertFalse(far.isHittable)
        app.buttons["outline"].tap()
        let entry = app.buttons["outline-\(line)"]
        XCTAssertTrue(entry.waitForExistence(timeout: 30))
        entry.tap()
        XCTAssertTrue(far.waitForExistence(timeout: 30))
        XCTAssertTrue(far.isHittable)
        XCTAssertEqual(far.label, "Far away")

        read(app, "Other.md", title: "Other")
        let link = app.links["Long > Far away"]
        XCTAssertTrue(link.waitForExistence(timeout: 30))
        link.tap()
        shows(app, "Long")
        XCTAssertTrue(far.waitForExistence(timeout: 30))
        XCTAssertTrue(far.isHittable)

        // the outline is a command of the palette too
        let top = drawn(app, "heading-0")
        XCTAssertFalse(top.isHittable)
        app.buttons["palette"].tap()
        pick(app, "outline", "Outline")
        pick(app, "top", "Top")
        XCTAssertTrue(top.waitForExistence(timeout: 30))
        XCTAssertTrue(top.isHittable)
    }
}
