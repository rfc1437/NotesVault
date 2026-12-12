import XCTest

/// The files of a vault that are no notes (A7 of IPHONEPLAN.md): each kind in its tab,
/// the preview of the system and the share sheet for the rest, and a file from outside
/// that becomes an attachment by the vault's rules. The vault is one the test puts into
/// the app's own Documents folder before the app starts.
final class FileTests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    private var files: [String: String] {
        let base64 = { (data: Data) in "base64:" + data.base64EncodedString() }
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let png = UIGraphicsImageRenderer(size: CGSize(width: 480, height: 320), format: format).pngData { context in
            UIColor.systemTeal.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 480, height: 320))
            UIColor.systemYellow.setFill()
            context.cgContext.fillEllipse(in: CGRect(x: 300, y: 40, width: 120, height: 120))
            UIColor.systemGreen.setFill()
            context.fill(CGRect(x: 0, y: 230, width: 480, height: 90))
        }
        let pdf = UIGraphicsPDFRenderer(bounds: CGRect(x: 0, y: 0, width: 200, height: 200)).pdfData { context in
            context.beginPage()
            ("A page" as NSString).draw(at: CGPoint(x: 20, y: 20))
        }
        // (two seconds of silence: 8000 samples a second, one byte each)
        let samples = 16000
        var wav = Data("RIFF".utf8)
        let number = { (n: Int, bytes: Int) in Data((0..<bytes).map { UInt8(n >> (8 * $0) & 0xff) }) }
        wav += number(36 + samples, 4) + Data("WAVEfmt ".utf8) + number(16, 4) + number(1, 2) + number(1, 2)
        wav += number(8000, 4) + number(8000, 4) + number(1, 2) + number(8, 2) + Data("data".utf8) + number(samples, 4)
        wav += Data(repeating: 128, count: samples)
        let cities = ["London", "New York", "Rome", "Kyoto", "Lagos", "Lima"]
        let rows = (1...40).map { "\($0),Person \($0),\(cities[$0 % cities.count]),\($0 * 37 % 90 + 10)" }
        return [
            "Vault/Note.md": "# Note\n",
            "Vault/pic.png": base64(png),
            "Vault/assets/Photo.png": base64(png),
            "Vault/doc.pdf": base64(pdf),
            "Vault/tone.wav": base64(wav),
            "Vault/draw.svg": "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"80\" height=\"40\"><rect width=\"80\" height=\"40\" fill=\"#cc3300\"/></svg>\n",
            "Vault/data.json": "{\"a\":1,\"b\":[true,null]}\n",
            "Vault/people.csv": "id,name,city,points\n" + rows.joined(separator: "\n") + "\n",
            "Vault/thing.bin": base64(Data([0, 1, 2, 3, 250, 251])),
        ]
    }

    /// Show the file `rel` of the open vault in its tab.
    private func open(_ app: XCUIApplication, _ rel: String) {
        showTree(app)
        let row = app.buttons["tree-\(rel)"]
        XCTAssertTrue(row.waitForExistence(timeout: 30))
        row.tap()
    }

    /// A picture and an SVG are shown in their tabs, and two taps zoom into one.
    func testAPictureAndAnSVGAreShownAndZoomed() throws {
        let app = launched(files: files)
        openFolder(app, "Vault")
        open(app, "pic.png")
        let picture = app.images["picture-tab"]
        XCTAssertTrue(picture.waitForExistence(timeout: 30))
        XCTAssertEqual(picture.label, "pic.png")
        try shot("picture")
        let before = picture.frame.width
        picture.doubleTap()
        XCTAssertTrue(NSPredicate { _, _ in picture.frame.width > before * 2 }.evaluate(with: nil) || {
            sleep(2)
            return picture.frame.width > before * 2
        }(), "\(picture.frame.width) is not wider than \(before)")
        XCTAssertTrue(app.buttons["share"].exists)
        open(app, "draw.svg")
        XCTAssertTrue(app.images["picture-tab"].waitForExistence(timeout: 30))
        XCTAssertEqual(app.images["picture-tab"].label, "draw.svg")
    }

    /// A PDF is shown by PDFKit in its tab, and a sound has a player.
    func testAPDFAndASoundHaveTheirTabs() {
        let app = launched(files: files)
        openFolder(app, "Vault")
        open(app, "doc.pdf")
        XCTAssertTrue(drawn(app, "pdf-tab").waitForExistence(timeout: 30))
        open(app, "tone.wav")
        let play = app.buttons["audio-play"]
        XCTAssertTrue(play.waitForExistence(timeout: 30))
        XCTAssertEqual(play.label, "Play")
        XCTAssertTrue(drawn(app, "audio-position").exists)
        let length = app.staticTexts["audio-length"]
        XCTAssertTrue(NSPredicate(format: "label == '0:02'").evaluate(with: length) || {
            sleep(3)
            return length.label == "0:02"
        }(), length.label)
        play.tap()
        XCTAssertEqual(play.label, "Pause")
    }

    /// A data file is shown formatted and as it is in the file; a CSV file as a table
    /// and as its text.
    func testATextFileIsFormattedAndACSVFileIsATable() throws {
        let app = launched(files: files)
        openFolder(app, "Vault")
        open(app, "data.json")
        let summary = app.staticTexts["text-summary"]
        XCTAssertTrue(summary.waitForExistence(timeout: 30))
        XCTAssertTrue(summary.label.hasPrefix("JSON"), summary.label)
        let page = app.textViews["text-page"]
        XCTAssertTrue(page.waitForExistence(timeout: 30))
        XCTAssertTrue((page.value as? String ?? "").contains("\"a\": 1"), "\(page.value ?? "")")
        app.segmentedControls["text-view"].buttons["As in file"].tap()
        XCTAssertTrue(app.textViews.matching(NSPredicate(format: "value CONTAINS %@", "{\"a\":1,")).firstMatch.waitForExistence(timeout: 30))

        open(app, "people.csv")
        let head = drawn(app, "table-head")
        XCTAssertTrue(head.waitForExistence(timeout: 30))
        XCTAssertTrue(head.label.contains("name") && head.label.contains("city"), head.label)
        XCTAssertTrue(drawn(app, "row-0").label.contains("Person 1"), drawn(app, "row-0").label)
        XCTAssertTrue(app.staticTexts["text-summary"].label.contains("40"), app.staticTexts["text-summary"].label)
        try shot("table")
        app.segmentedControls["text-view"].buttons["As in file"].tap()
        XCTAssertTrue(app.textViews.matching(NSPredicate(format: "value CONTAINS %@", "1,Person 1,New York")).firstMatch.waitForExistence(timeout: 30))
    }

    /// Of a long file its first megabytes are shown, as the preference says, and all of
    /// it when that is asked for.
    func testALongFileIsCutAndLoadedWhole() {
        let app = launched(fileHooks: true, files: files)
        openFolder(app, "Vault")
        app.buttons["files-setup"].tap()
        open(app, "big.csv")
        let notice = app.staticTexts.matching(NSPredicate(format: "identifier == 'text-notice' AND label CONTAINS '1 MB'")).firstMatch
        XCTAssertTrue(notice.waitForExistence(timeout: 60))
        XCTAssertFalse(app.staticTexts["text-summary"].label.contains("60000"))
        app.buttons["text-whole"].tap()
        XCTAssertTrue(app.staticTexts.matching(NSPredicate(format: "identifier == 'text-summary' AND label CONTAINS '60000'")).firstMatch.waitForExistence(timeout: 60))
        XCTAssertFalse(app.buttons["text-whole"].exists)
        XCTAssertFalse(notice.exists)
    }

    /// Any other file has the preview of the system and the share sheet.
    func testAnyOtherFileIsPreviewedAndShared() {
        let app = launched(files: files)
        openFolder(app, "Vault")
        open(app, "thing.bin")
        XCTAssertTrue(app.buttons["file-quicklook"].waitForExistence(timeout: 30))
        XCTAssertTrue(app.buttons["file-share"].exists)
        app.buttons["share"].tap()
        // (the sheet of the system: it names the file it shares)
        let shared = app.otherElements["ActivityListView"]
        XCTAssertTrue(shared.waitForExistence(timeout: 30), app.debugDescription)
        // (put away: drawn down, or by its button)
        let close = app.buttons["header.closeButton"]
        if close.exists {
            close.tap()
        } else {
            shared.swipeDown(velocity: .fast)
        }
        XCTAssertTrue(app.buttons["file-quicklook"].waitForExistence(timeout: 30))
        // (the palette has both)
        app.buttons["palette"].tap()
        pick(app, "Quick Look", "Quick Look")
        XCTAssertTrue(app.buttons["QLOverlayDoneButtonAccessibilityIdentifier"].waitForExistence(timeout: 30) || app.buttons["Done"].exists, app.debugDescription)
    }

    /// A file from outside becomes an attachment: copied into the folder the vault names
    /// for them, under a name that is free there, and embedded in the note at the cursor.
    /// A picture on the pasteboard is pasted as one.
    func testAnAttachmentGoesWhereTheVaultSays() {
        let app = launched(fileHooks: true, files: files)
        openFolder(app, "Vault")
        app.buttons["files-setup"].tap()
        open(app, "Note.md")
        source(app)
        let text = app.textViews["note-text"]
        text.tap()
        let holds = { (part: String) in
            app.textViews.matching(NSPredicate(format: "identifier == 'note-text' AND value CONTAINS %@", part)).firstMatch.waitForExistence(timeout: 30)
        }
        // (the way of the pickers and of a drop)
        app.buttons["attach"].tap()
        XCTAssertTrue(holds("![[Photo 1.png]]"), "\(text.value ?? "")")
        app.buttons["paste"].tap()
        XCTAssertTrue(holds("![[Pasted image "), "\(text.value ?? "")")
        // (the commands are in the bar and in the palette)
        app.buttons["bar-insert"].tap()
        XCTAssertTrue(app.buttons["Insert Attachment…"].waitForExistence(timeout: 30))
        XCTAssertTrue(app.buttons["Insert Photo…"].exists)
        app.buttons["Insert Attachment…"].tap()
        // (the picker of the system for a file: it can be given up)
        let cancel = app.buttons["Cancel"]
        XCTAssertTrue(cancel.waitForExistence(timeout: 30), app.debugDescription)
        cancel.tap()
        // (both files are in the folder for attachments)
        showTree(app)
        if !app.buttons["tree-assets/Photo.png"].exists {
            app.buttons["tree-assets"].tap()
        }
        XCTAssertTrue(app.buttons["tree-assets/Photo 1.png"].waitForExistence(timeout: 30))
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'tree-assets/Pasted image '")).firstMatch.exists)
    }
}
