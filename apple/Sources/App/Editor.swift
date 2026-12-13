import SwiftUI
import UIKit

/// What is looked for in the text of an editor, and what is put in its place.
struct Finding: Equatable {
    var query = ""
    var with = ""
    /// the line to replace with is shown
    var replacing = false
    /// the hit the find is at, as it stands in `Editor.hits`
    var at = 0
}

/// A text view on Markdown as it is written: a whole note (Source mode), or the lines of
/// one block (Live Preview). The text comes in (`text`), what was typed goes out
/// (`changed`); all between is the `Editor`'s.
struct EditorText: UIViewRepresentable {
    let editor: Editor
    /// the text as the core holds it: shown where it is another than the view was told
    /// or told itself
    let text: String
    /// as tall as its text, inside what scrolls the note (Live Preview); else it scrolls
    /// its text itself
    var grows = false
    let changed: (String) -> Void
    @Environment(\.dynamicTypeSize) private var size

    func makeUIView(context: Context) -> UITextView {
        let view = EditorView(usingTextLayoutManager: true)
        view.editor = editor
        view.backgroundColor = .clear
        if grows {
            view.isScrollEnabled = false
            // (its text stands where the block it is of was drawn)
            view.textContainerInset = .zero
            view.textContainer.lineFragmentPadding = 0
        } else {
            view.alwaysBounceVertical = true
            // (the keyboard goes when the text is drawn down)
            view.keyboardDismissMode = .interactive
        }
        // (curly quotes and dashes are the core's to make, where its preferences say so)
        view.smartQuotesType = .no
        view.smartDashesType = .no
        view.smartInsertDeleteType = .no
        view.accessibilityIdentifier = "note-text"
        editor.attach(view)
        return view
    }

    func updateUIView(_ view: UITextView, context: Context) {
        editor.changed = changed
        editor.show(text)
        editor.sized(size)
        editor.settle()
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView: UITextView, context: Context) -> CGSize? {
        guard grows, let width = proposal.width, width.isFinite else { return nil }
        return CGSize(width: width, height: uiView.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height)
    }

    static func dismantleUIView(_ view: UITextView, coordinator: ()) {
        view.delegate = nil
        view.textStorage.delegate = nil
    }
}

/// The text view of an editor: the keys of a keyboard that is attached, as the core lists
/// them (`editCommands`), and the keys that go through what is offered.
final class EditorView: UITextView {
    weak var editor: Editor?

    override var keyCommands: [UIKeyCommand]? {
        // (Escape is a command of the system's: it does not come as a key that went down)
        let escape = UIKeyCommand(action: #selector(escape), input: UIKeyCommand.inputEscape)
        escape.wantsPriorityOverSystemBehavior = true
        return [escape] + (editor?.commands ?? []).enumerated().compactMap { index, command in
            guard !command.key.isEmpty else { return nil }
            var flags: UIKeyModifierFlags = command.key == "\t" ? [] : .command
            if command.alt { flags.insert(.alternate) }
            if command.shift { flags.insert(.shift) }
            let key = UIKeyCommand(title: command.name, action: #selector(run(_:)), input: command.key, modifierFlags: flags, propertyList: index)
            // (before what the text view does with the key itself: bold, the tabulator)
            key.wantsPriorityOverSystemBehavior = true
            return key
        }
    }

    @objc private func escape() {
        _ = editor?.pressed(.keyboardEscape, [])
    }

    @objc private func run(_ key: UIKeyCommand) {
        guard let editor, let index = key.propertyList as? Int, editor.commands.indices.contains(index) else { return }
        editor.run(editor.commands[index].act)
    }

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        if let key = presses.first?.key, editor?.pressed(key.keyCode, key.modifierFlags) == true { return }
        super.pressesBegan(presses, with: event)
    }

    // (Live Preview: the text before the block's is the note's too)
    override func deleteBackward() {
        if selectedRange == NSRange(location: 0, length: 0) {
            editor?.reach?(.above)
        }
        super.deleteBackward()
    }

    // A picture on the pasteboard, and no text with it, becomes an attachment of the vault.
    // The pasteboard is read where the user said Paste, and not before.
    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        if action == #selector(paste(_:)), UIPasteboard.general.hasImages { return true }
        return super.canPerformAction(action, withSender: sender)
    }

    override func paste(_ sender: Any?) {
        let board = UIPasteboard.general
        if board.hasImages, !board.hasStrings, let pasted = editor?.pasted, let image = board.image {
            pasted(image)
        } else {
            super.paste(sender)
        }
    }

    override func selectAll(_ sender: Any?) {
        editor?.reach?(.all)
        super.selectAll(sender)
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        editor?.settle()
    }
}

/// Where the cursor goes in a text that an editor opens on (Live Preview).
enum Place {
    case start, end
    /// so many UTF-16 units into the text
    case at(Int)
    /// in the first row (or the last) of the text, as far to the right as this
    case row(x: CGFloat, first: Bool)
}

/// What an editor on the lines of a block takes in of the note around them (`liveGrow`).
enum Reach {
    case above, below, all
}

/// An editor of Markdown over one text view: what a key does to a list, what is offered
/// to complete, the Format and Insert commands, what is found and what the text is marked
/// with are all asked of the core (`NotesApp.key`, `typed`, `offer`, `take`, `format`,
/// `sourceMarks`, `find`); here they are put into the text view, each as one step its own
/// undo takes back.
@MainActor
@Observable
final class Editor: NSObject, UITextViewDelegate, NSTextStorageDelegate {
    /// what can be completed at the cursor, and the row of it the keys chose
    private(set) var offer: Offer?
    private(set) var chosen = 0
    /// the find bar, where it is shown
    var finding: Finding?
    /// where what is looked for stands in the text
    private(set) var hits: [TextRange] = []
    /// the commands of the editor, as the core lists them
    private(set) var commands = editCommands()
    private var language: UInt32?

    /// The language of the interface, as the settings have it: where it is another one,
    /// the commands are asked for again by their names in it.
    func speaks(_ language: UInt32) {
        guard language != self.language else { return }
        if self.language != nil {
            commands = editCommands()
        }
        self.language = language
    }
    @ObservationIgnored private let app: NotesApp
    @ObservationIgnored private weak var view: UITextView?
    @ObservationIgnored fileprivate var changed: (String) -> Void = { _ in }
    /// the text as it was last handed in or told: what comes in again is no news
    @ObservationIgnored private var known = ""
    /// what was offered and closed: not offered again until another thing is typed
    @ObservationIgnored private var closed: Offer?
    @ObservationIgnored private var looking = false
    /// the cursor was put into this text
    @ObservationIgnored private var entered = false
    /// the change the text view is about to make is one typed character
    @ObservationIgnored private var typedOne = false
    /// the marks the text carries, moved along with what was typed since
    @ObservationIgnored private var marks: [SourceMark] = []
    /// where the text changed since it was marked
    @ObservationIgnored private var dirty: NSRange?
    @ObservationIgnored private var marking: DispatchWorkItem?
    @ObservationIgnored private var size: DynamicTypeSize?
    /// where the cursor goes once the text view is on the screen (Live Preview)
    @ObservationIgnored private var pending: Place?
    /// Live Preview, where the text is the lines of a block: a key went down that the
    /// editor has no use for (true: it was acted on), and the editor is to hold more of
    /// the note, before the key that asks for it acts
    @ObservationIgnored var key: ((UIKeyboardHIDUsage, UIKeyModifierFlags) -> Bool)?
    @ObservationIgnored var reach: ((Reach) -> Void)?
    /// a picture was pasted into the text: an attachment
    @ObservationIgnored var pasted: ((UIImage) -> Void)?
    /// Insert Attachment and Insert Photo of the bar: the picker for a file, or (true)
    /// for a picture of the photo library
    @ObservationIgnored var picks: ((Bool) -> Void)?
    /// a new base is put into the note, at the cursor (`Command.insertBase`)
    @ObservationIgnored var inserts: (() -> Void)?

    /// A text longer than this (in UTF-16 units) is marked anew a moment after the last
    /// keystroke, not after each.
    private static let large = 50_000

    init(app: NotesApp) {
        self.app = app
    }

    // ---------- the text in and out ----------

    /// This is the text view from now on: nothing is held of the one before.
    fileprivate func attach(_ view: UITextView) {
        self.view?.delegate = nil
        self.view?.textStorage.delegate = nil
        self.view = view
        view.delegate = self
        view.textStorage.delegate = self
        view.typingAttributes = base
        (known, marks, dirty, offer, closed, finding, hits, entered) = ("", [], nil, nil, nil, nil, [], false)
    }

    /// The core holds this text: shown where it is news (the note was read again, a command
    /// changed it), with the cursor where it was in what stayed. Not the user's to undo.
    fileprivate func show(_ text: String) {
        guard text != known else { return }
        known = text
        guard let view, view.text != text else { return }
        defer { view.invalidateIntrinsicContentSize() }
        let (range, with) = Self.difference(from: view.text, to: text)
        let cursor = view.selectedRange
        view.textStorage.replaceCharacters(in: range, with: NSAttributedString(string: with, attributes: base))
        view.undoManager?.removeAllActions()
        let moved = { (at: Int) in at <= range.location ? at : max(at + with.utf16.count - range.length, range.location + with.utf16.count) }
        let start = moved(cursor.location)
        view.selectedRange = NSRange(location: start, length: moved(NSMaxRange(cursor)) - start)
        mark()
        search()
    }

    /// Open on `text`, another run of lines of the note, with the cursor at `place` and the
    /// keyboard up (Live Preview). Where no text view is there yet, once it is.
    func open(_ text: String, at place: Place) {
        pending = place
        show(text)
        // (what was typed into the lines before is not these lines' to undo, alike or not)
        view?.undoManager?.removeAllActions()
        settle()
    }

    /// The cursor goes where it was asked to (`open`), once the text view is on the screen.
    fileprivate func settle() {
        guard let view, view.window != nil, let place = pending else { return }
        pending = nil
        let length = view.textStorage.length
        switch place {
        case .start: view.selectedRange = NSRange(location: 0, length: 0)
        case .end: view.selectedRange = NSRange(location: length, length: 0)
        case .at(let at): view.selectedRange = NSRange(location: min(max(at, 0), length), length: 0)
        case .row(let x, let first):
            view.layoutIfNeeded()
            let edge = view.caretRect(for: first ? view.beginningOfDocument : view.endOfDocument)
            if let at = view.closestPosition(to: CGPoint(x: x, y: edge.midY)) {
                view.selectedTextRange = view.textRange(from: at, to: at)
            }
        }
        view.becomeFirstResponder()
    }

    /// The editor holds more of the note now, `shift` units of it before what it held
    /// (`liveGrow`): what is selected stays what it was.
    func grown(_ text: String, shift: Int) {
        guard let view else { return }
        let selected = view.selectedRange
        show(text)
        view.selectedRange = NSRange(location: selected.location + shift, length: selected.length)
    }

    /// Where the cursor is: what is selected, in UTF-16 units, how far right its start (or
    /// its end) stands, and whether that is in the first and in the last row of the text.
    func caret(atEnd: Bool) -> (selected: NSRange, x: CGFloat, first: Bool, last: Bool)? {
        guard let view, let selected = view.selectedTextRange else { return nil }
        let at = view.caretRect(for: atEnd ? selected.end : selected.start)
        let (top, bottom) = (view.caretRect(for: view.beginningOfDocument), view.caretRect(for: view.endOfDocument))
        return (view.selectedRange, at.midX, abs(at.midY - top.midY) < 1, abs(at.midY - bottom.midY) < 1)
    }

    /// What is selected in the text, in UTF-16 units of it; none where there is no text
    /// view (a note that is read).
    var selected: NSRange? { view?.selectedRange }

    /// The line of the text the cursor is in, from 0; none where the text was never
    /// edited: nothing says where in it the user is.
    var line: Int? {
        guard let view, entered else { return nil }
        return (view.text as NSString).substring(to: view.selectedRange.location).reduce(0) { $1.isNewline ? $0 + 1 : $0 }
    }

    /// The keyboard goes.
    func blur() {
        pending = nil
        view?.resignFirstResponder()
    }

    /// The text size of the system is another: the fonts are made anew.
    fileprivate func sized(_ size: DynamicTypeSize) {
        guard size != self.size, let view else { return }
        self.size = size
        view.typingAttributes = base
        (marks, dirty) = ([], NSRange(location: 0, length: view.textStorage.length))
        mark()
    }

    /// Tell what the text view holds, where that is news, and look at what follows from it.
    private func sync() {
        guard let view else { return }
        let text = view.text ?? ""
        if text != known {
            known = text
            changed(text)
            view.invalidateIntrinsicContentSize()
        }
        look()
        search()
    }

    /// Where two texts differ: the range of the first, in UTF-16 units, and what stands in
    /// the second in its place. No character is cut in two.
    private static func difference(from old: String, to new: String) -> (NSRange, String) {
        let (a, b) = (Array(old.utf16), Array(new.utf16))
        var head = 0
        while head < a.count, head < b.count, a[head] == b[head] { head += 1 }
        if head > 0, UTF16.isLeadSurrogate(a[head - 1]) { head -= 1 }
        var tail = 0
        while tail < a.count - head, tail < b.count - head, a[a.count - 1 - tail] == b[b.count - 1 - tail] { tail += 1 }
        if tail > 0, UTF16.isTrailSurrogate(a[a.count - tail]) { tail -= 1 }
        return (NSRange(location: head, length: a.count - head - tail), String(decoding: b[head..<b.count - tail], as: UTF16.self))
    }

    /// Put what the core made of the text into the text view: the part that differs, as one
    /// change its undo takes back, and the selection.
    private func apply(_ edited: Edited) {
        guard let view else { return }
        let (range, with) = Self.difference(from: view.text, to: edited.text)
        if range.length > 0 || !with.isEmpty,
            let from = view.position(from: view.beginningOfDocument, offset: range.location),
            let to = view.position(from: from, offset: range.length),
            let span = view.textRange(from: from, to: to)
        {
            view.typingAttributes = base
            view.replace(span, withText: with)
        }
        view.selectedRange = NSRange(location: Int(edited.start), length: Int(edited.end) - Int(edited.start))
        view.scrollRangeToVisible(view.selectedRange)
        sync()
    }

    // ---------- typing ----------

    func textView(_ textView: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String) -> Bool {
        typedOne = false
        // (a text that is being composed, as Japanese is, or dictated: the system's)
        guard textView === view, textView.markedTextRange == nil else { return true }
        textView.typingAttributes = base
        // (the tabulator of a keyboard that is attached comes as a key: `EditorView`)
        if text == "\t" {
            run(.key(key: .tab))
            return false
        }
        guard text == "\n" else {
            typedOne = text.utf16.count == 1
            return true
        }
        if offer != nil {
            take(chosen)
            return false
        }
        // (Return over a selection, and a plain line break: the text view's own)
        guard range.length == 0, let edited = app.key(text: textView.text, cursor: UInt32(range.location), key: .enter),
            edited.text.utf16.count != textView.text.utf16.count + 1 || Int(edited.start) != range.location + 1
        else { return true }
        apply(edited)
        return false
    }

    func textViewDidChange(_ textView: UITextView) {
        guard textView === view else { return }
        let one = typedOne
        typedOne = false
        let cursor = textView.selectedRange
        if one, textView.markedTextRange == nil, cursor.length == 0, let fixed = app.typed(text: textView.text, cursor: UInt32(cursor.location)) {
            return apply(fixed)
        }
        sync()
    }

    func textViewDidChangeSelection(_ textView: UITextView) {
        look()
    }

    func textViewDidBeginEditing(_ textView: UITextView) {
        entered = true
    }

    func textViewDidEndEditing(_ textView: UITextView) {
        look()
    }

    // ---------- completion ----------

    /// Ask what can be completed at the cursor, once for all that happens in one turn.
    private func look() {
        guard !looking else { return }
        looking = true
        DispatchQueue.main.async { [weak self] in self?.looked() }
    }

    private func looked() {
        looking = false
        var found: Offer?
        if let view, view.isFirstResponder, view.markedTextRange == nil, view.selectedRange.length == 0 {
            found = app.offer(text: view.text, cursor: UInt32(view.selectedRange.location))
        }
        if found == closed {
            found = nil
        } else {
            closed = nil
        }
        guard found != offer else { return }
        offer = found
        chosen = 0
        // (the list takes room from the text: the cursor stays in sight)
        DispatchQueue.main.async { [weak view] in
            guard let view else { return }
            view.scrollRangeToVisible(view.selectedRange)
        }
    }

    /// Take row `index` of what is offered.
    func take(_ index: Int) {
        guard let view, let edited = app.take(text: view.text, cursor: UInt32(view.selectedRange.location), index: UInt32(index)) else { return }
        apply(edited)
    }

    /// Close what is offered: nothing is offered until another thing is typed.
    func closeOffer() {
        closed = offer
        offer = nil
    }

    /// A key of a keyboard that is attached went down: true where it was the editor's to
    /// act on (the arrows and Escape while something is offered, Escape in the find).
    fileprivate func pressed(_ key: UIKeyboardHIDUsage, _ flags: UIKeyModifierFlags) -> Bool {
        if let offer {
            switch key {
            case .keyboardUpArrow: chosen = max(chosen - 1, 0)
            case .keyboardDownArrow: chosen = min(chosen + 1, offer.items.count - 1)
            case .keyboardEscape: closeOffer()
            default: return false
            }
            return true
        }
        if finding != nil, key == .keyboardEscape {
            closeFind()
            return true
        }
        return self.key?(key, flags) ?? false
    }

    // ---------- commands ----------

    /// Paste what is on the pasteboard at the cursor, as the text view's menu does.
    func paste() {
        view?.paste(nil)
    }

    /// Do a command of the editor (`editCommands`): from the bar, the palette, a key.
    func run(_ act: EditAct) {
        guard let view else { return }
        let selected = view.selectedRange
        switch act {
        case .op(let op):
            apply(app.format(text: view.text, start: UInt32(selected.location), end: UInt32(NSMaxRange(selected)), op: op))
            view.becomeFirstResponder()
        case .key(let key):
            if offer != nil, key == .tab {
                take(chosen)
            } else if selected.length == 0, let edited = app.key(text: view.text, cursor: UInt32(selected.location), key: key) {
                apply(edited)
            } else if key == .tab, view.isFirstResponder, let at = view.selectedTextRange {
                // (not typed: it would come back here)
                view.replace(at, withText: "\t")
                sync()
            }
        case .undo:
            view.undoManager?.undo()
            sync()
        case .redo:
            view.undoManager?.redo()
            sync()
        case .find, .replace:
            var found = finding ?? Finding()
            found.replacing = act == .replace
            finding = found
            search()
        }
    }

    // ---------- find and replace ----------

    /// Look for what the find bar asks for, and paint where it stands.
    func search() {
        guard let view, var found = finding else { return }
        hits = find(text: view.text, query: found.query)
        found.at = Int(findStep(current: UInt32(found.at), count: UInt32(hits.count), step: 0))
        finding = found
        paint()
    }

    /// Go to the next hit (1) or the one before (-1); 0: show the one the find is at.
    func step(_ by: Int32) {
        guard let view, var found = finding, !hits.isEmpty else { return }
        found.at = Int(findStep(current: UInt32(found.at), count: UInt32(hits.count), step: by))
        finding = found
        paint()
        let hit = hits[found.at]
        view.selectedRange = NSRange(location: Int(hit.start), length: Int(hit.end - hit.start))
        view.scrollRangeToVisible(view.selectedRange)
    }

    /// Replace the hit the find is at, or every hit.
    func replace(all: Bool) {
        guard let view, let found = finding, !hits.isEmpty else { return }
        let text = findReplace(text: view.text, query: found.query, replacement: found.with, only: all ? nil : UInt32(found.at))
        let cursor = UInt32(hits[all ? 0 : found.at].start)
        apply(Edited(text: text, start: cursor, end: cursor))
        step(0)
    }

    func closeFind() {
        finding = nil
        hits = []
        paint()
        view?.becomeFirstResponder()
    }

    /// The hits on a ground of their own, the one the find is at on a stronger one.
    private func paint() {
        guard let storage = view?.textStorage else { return }
        storage.beginEditing()
        storage.removeAttribute(.backgroundColor, range: NSRange(location: 0, length: storage.length))
        for (index, hit) in hits.enumerated() where Int(hit.end) <= storage.length {
            let ground = index == finding?.at ? UIColor.systemOrange.withAlphaComponent(0.6) : UIColor.systemYellow.withAlphaComponent(0.35)
            storage.addAttribute(.backgroundColor, value: ground, range: NSRange(location: Int(hit.start), length: Int(hit.end - hit.start)))
        }
        storage.endEditing()
    }

    // ---------- marks ----------
    //
    // The text is marked by its attributes, and never replaced for it. The marks it carries
    // are kept (`marks`) and moved along with every change of the text; marked anew, only
    // what is another mark now, and where the text changed, gets its attributes set.

    /// the look of text that carries no mark: the text style of the system, its colours
    private var base: [NSAttributedString.Key: Any] {
        [.font: UIFont.preferredFont(forTextStyle: .body), .foregroundColor: UIColor.label]
    }

    /// The look of a mark of the core's: a heading bold, code in the font of code, a link
    /// and a tag in the colour of what can be tapped.
    private func look(of kind: MarkKind) -> [NSAttributedString.Key: Any] {
        let body = UIFont.preferredFont(forTextStyle: .body)
        switch kind {
        case .heading:
            let bold = body.fontDescriptor.withSymbolicTraits(.traitBold).map { UIFont(descriptor: $0, size: 0) }
            return [.font: bold ?? body]
        case .code:
            return [.font: UIFont.monospacedSystemFont(ofSize: body.pointSize * 0.9, weight: .regular), .foregroundColor: UIColor.secondaryLabel]
        case .link, .tag:
            return [.foregroundColor: UIColor.tintColor]
        }
    }

    nonisolated func textStorage(_ textStorage: NSTextStorage, didProcessEditing editedMask: NSTextStorage.EditActions, range editedRange: NSRange, changeInLength delta: Int) {
        guard editedMask.contains(.editedCharacters) else { return }
        let length = textStorage.length
        // (a text view is changed on the main thread alone)
        MainActor.assumeIsolated { edited(editedRange, delta, length: length) }
    }

    /// The characters of `range` are new, and the text is `delta` longer for it: the marks
    /// behind it move, the ones it touched are gone, and it is marked anew — at once, or
    /// for a long text once the typing rests.
    private func edited(_ range: NSRange, _ delta: Int, length: Int) {
        let (from, to) = (range.location, NSMaxRange(range) - delta)
        var (first, last) = (range.location, NSMaxRange(range))
        if let dirty {
            first = min(first, dirty.location)
            last = max(last, NSMaxRange(dirty) <= from ? NSMaxRange(dirty) : NSMaxRange(dirty) + delta)
        }
        marks = marks.compactMap { mark in
            if Int(mark.end) <= from { return mark }
            if Int(mark.start) >= to { return SourceMark(start: UInt32(Int(mark.start) + delta), end: UInt32(Int(mark.end) + delta), kind: mark.kind) }
            first = min(first, Int(mark.start))
            last = max(last, Int(mark.end) + delta)
            return nil
        }
        dirty = NSRange(location: first, length: max(last, first) - first)
        marking?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.mark() }
        marking = work
        DispatchQueue.main.asyncAfter(deadline: .now() + (length > Self.large ? 0.3 : 0), execute: work)
    }

    /// Mark the text as the core reads it now (`NotesApp.sourceMarks`).
    private func mark() {
        // (a text that is being composed is left alone: it is marked when it is in)
        guard let view, view.markedTextRange == nil else { return }
        marking?.cancel()
        marking = nil
        let storage = view.textStorage
        let whole = NSRange(location: 0, length: storage.length)
        let new = app.sourceMarks(text: storage.string)
        let (was, now) = (Set(marks), Set(new))
        let span = { (mark: SourceMark) in NSIntersectionRange(NSRange(location: Int(mark.start), length: Int(mark.end - mark.start)), whole) }
        var plain = marks.filter { !now.contains($0) }.map(span)
        if let dirty {
            plain.append(NSIntersectionRange(dirty, whole))
        }
        (marks, dirty) = (new, nil)
        // (where much is another thing now, as below a code block that was opened: all of it)
        let all = plain.count > 64
        storage.beginEditing()
        for range in all ? [whole] : plain {
            storage.setAttributes(base, range: range)
        }
        for mark in new where all || !was.contains(mark) || plain.contains(where: { NSIntersectionRange($0, span(mark)).length > 0 }) {
            storage.addAttributes(look(of: mark.kind), range: span(mark))
        }
        storage.endEditing()
        // (the ground of what is found went with the attributes)
        if finding != nil {
            paint()
        }
    }
}
