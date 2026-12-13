import SwiftUI

extension Rgb {
    var color: Color {
        Color(red: Double(r) / 255, green: Double(g) / 255, blue: Double(b) / 255)
    }
}

/// What a canvas asks before it adds a card: the address of a web card, the label of a group.
private enum CanvasAsks: String, Identifiable {
    case link, group

    var id: String { rawValue }
}

/// A canvas in its tab: the board with its cards and arrows, moved and zoomed, and the bar
/// of what is done to it. What is on the board, what a touch hits and what a change does
/// are the core's (`NotesApp.canvas`, `canvasCardAt`, `canvasDo`): asked off the main
/// actor, one thing after the other, and never while a finger moves. Where the board is
/// looked at (`pan`, `zoom`) is the view's own, as in the window.
struct CanvasPage: View {
    @Bindable var store: Workspace
    let rel: String
    @State private var view: CanvasView?
    @State private var zoom: CGFloat = 1
    /// where the origin of the board is, from the middle of the view
    @State private var pan = CGSize.zero
    @State private var size = CGSize.zero
    /// the cards were brought in sight once
    @State private var fitted = false
    /// a card that is dragged, and how far: shown there until the core has moved it
    @State private var moving: (card: Int, by: CGSize)?
    @State private var resizing: (card: Int, by: CGSize)?
    /// a drag that moves the board: where the board was when it began
    @State private var panned: CGSize?
    /// a drag that began on nothing that moves
    @State private var idle = false
    /// a pinch: how large the board was when it began
    @State private var pinched: CGFloat?
    /// the arrow that is selected (the core selects cards alone)
    @State private var arrow: String?
    /// the card an arrow is drawn from, to the one tapped next
    @State private var connecting: String?
    /// the card whose text is edited here, and the text as it is typed
    @State private var typing: String?
    @State private var typed = ""
    @FocusState private var focused: Bool
    @State private var asks: CanvasAsks?
    @State private var answer = ""
    @State private var picking = false
    /// what is being asked of the core: the next thing waits for it
    @State private var doing: Task<Void, Never>?
    /// the canvas is asked for again after what was typed: once for all that is typed until then
    @State private var asked = false

    private static let colors = canvasColors()
    /// how small the core makes a card
    private static let least = canvasMinSize()

    var body: some View {
        VStack(spacing: 0) {
            if let view {
                bar(view)
                    .disabled(view.unreadable)
                Divider()
                if view.unreadable {
                    ContentUnavailableView(tr("This canvas could not be read. It is left as it is."), systemImage: "exclamationmark.triangle")
                        .accessibilityIdentifier("canvas-unreadable")
                } else {
                    board(view)
                }
            } else {
                ProgressView()
                    .frame(maxHeight: .infinity)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("canvas-tab")
        // (asked again whenever the core was asked for what is shown: `Effect.docReloaded`)
        .onChange(of: store.stamp, initial: true) { act([]) }
        .onChange(of: store.canvasWish, initial: true) { _, wish in
            if let wish {
                store.canvasWish = nil
                does(wish)
            }
        }
        // (what comes for a tab that is gone is dropped)
        .onDisappear { doing?.cancel() }
        .alert(tr(asks == .link ? "Add link" : "Add group"), isPresented: Binding(get: { asks != nil }, set: { if !$0 { asks = nil } }), presenting: asks) { asks in
            TextField(tr(asks == .link ? "Web address" : "Name"), text: $answer)
                .textInputAutocapitalization(asks == .link ? .never : .sentences)
                .autocorrectionDisabled(asks == .link)
            Button(tr("Cancel"), role: .cancel) {}
            Button("OK") {
                act([.add(card: asks == .link ? .link(url: answer) : .group(label: answer), center: middle)])
            }
        }
        .sheet(isPresented: $picking) {
            Pick(title: tr("Add note"), prompt: tr("Find or create a note…")) { query in
                store.app.candidates(pool: .files, query: query).filter { $0.rel != rel }.map { file in
                    (file.name, file.rel, {
                        picking = false
                        act([.add(card: .file(file: file.rel, subpath: ""), center: middle)])
                    })
                }
            }
        }
    }

    // ---------- the core ----------

    /// Do this once all that was asked before is done; not for a tab that is gone.
    private func next(_ work: @escaping @MainActor () async -> Void) {
        let (before, shown) = (doing, store.shownIn)
        doing = Task {
            await before?.value
            guard !Task.isCancelled, store.shownIn == shown else {
                asked = false
                return
            }
            await work()
        }
    }

    /// Make these changes, and show the canvas as it is after them.
    private func send(_ ops: [CanvasOp]) async {
        let (app, rel, zoom) = (store.app, rel, Float(zoom))
        let new = await Task.detached { () -> CanvasView? in
            for op in ops {
                _ = app.canvasDo(rel: rel, op: op)
            }
            return app.canvas(rel: rel, zoom: zoom)
        }.value
        guard !Task.isCancelled else { return }
        show(new)
    }

    private func act(_ ops: [CanvasOp]) {
        next { await send(ops) }
    }

    private func show(_ new: CanvasView?) {
        view = new
        guard let new else { return }
        // (one thing is selected: a card, or an arrow)
        if arrow != nil, new.selected != nil || !new.arrows.contains(where: { $0.id == arrow }) {
            arrow = nil
        }
        if connecting != nil, connecting != new.selected {
            connecting = nil
        }
        // (the editor holds what is typed: it takes the text of the card when it opens alone)
        if new.editing != typing {
            typing = new.editing
            if let card = new.cards.first(where: { $0.id == typing }), case .text(let text) = card.card {
                typed = text
            }
            focused = typing != nil
        }
        if !fitted, size != .zero {
            fitted = true
            fit()
        }
    }

    // ---------- where the board is looked at ----------

    private var origin: CGPoint {
        CGPoint(x: size.width / 2 + pan.width, y: size.height / 2 + pan.height)
    }

    /// The place of the board at this place of the view.
    private func onBoard(_ at: CGPoint) -> Point {
        Point(x: Float((at.x - origin.x) / zoom), y: Float((at.y - origin.y) / zoom))
    }

    private func onScreen(_ at: Point) -> CGPoint {
        CGPoint(x: origin.x + CGFloat(at.x) * zoom, y: origin.y + CGFloat(at.y) * zoom)
    }

    /// the place of the board in the middle of the view: where a new card goes
    private var middle: Point {
        onBoard(CGPoint(x: size.width / 2, y: size.height / 2))
    }

    /// Show the board this large, the place of it at `about` staying where it is; the
    /// arrows are asked for again, which bend by how large they are shown.
    private func zoomed(_ to: CGFloat, about: CGPoint? = nil) {
        let about = about ?? CGPoint(x: size.width / 2, y: size.height / 2)
        let held = onBoard(about)
        zoom = min(max(to, 0.1), 4)
        pan = CGSize(width: about.x - size.width / 2 - CGFloat(held.x) * zoom, height: about.y - size.height / 2 - CGFloat(held.y) * zoom)
    }

    /// All cards in sight, as the window frames them.
    private func fit() {
        if let all = view?.bounds, size != .zero {
            zoom = min(max(min(size.width / CGFloat(all.width + 120), size.height / CGFloat(all.height + 160)), 0.1), 1)
            pan = CGSize(width: -CGFloat(all.x + all.width / 2) * zoom, height: -CGFloat(all.y + all.height / 2) * zoom)
        } else {
            zoom = 1
            pan = .zero
        }
        act([])
    }

    /// The frame of a card on the board, as it is shown while it is dragged or resized.
    private func placed(_ at: Int, _ card: CanvasCard) -> CGRect {
        var frame = CGRect(x: CGFloat(card.frame.x), y: CGFloat(card.frame.y), width: CGFloat(card.frame.width), height: CGFloat(card.frame.height))
        if let moving, moving.card == at {
            frame = frame.offsetBy(dx: moving.by.width / zoom, dy: moving.by.height / zoom)
        }
        if let resizing, resizing.card == at {
            frame.size = CGSize(width: max(frame.width + resizing.by.width / zoom, CGFloat(Self.least.x)), height: max(frame.height + resizing.by.height / zoom, CGFloat(Self.least.y)))
        }
        return frame
    }

    private func screen(_ frame: CGRect) -> CGRect {
        CGRect(x: origin.x + frame.minX * zoom, y: origin.y + frame.minY * zoom, width: frame.width * zoom, height: frame.height * zoom)
    }

    // ---------- what is done ----------

    private func selected(_ view: CanvasView) -> (at: Int, card: CanvasCard)? {
        view.cards.firstIndex { $0.id == view.selected }.map { ($0, view.cards[$0]) }
    }

    /// What the bar, the palette and the menu of a card do (`CanvasAct`).
    private func does(_ wish: CanvasAct) {
        guard let view, !view.unreadable else { return }
        let chosen = selected(view)
        switch wish {
        case .addCard: act([.add(card: .text(text: ""), center: middle)])
        case .addNote: picking = true
        case .addLink:
            answer = "https://"
            asks = .link
        case .addGroup:
            answer = ""
            asks = .group
        case .undo: act([.undo(redo: false)])
        case .redo: act([.undo(redo: true)])
        case .zoomIn, .zoomOut:
            zoomed(wish == .zoomIn ? zoom * 1.25 : zoom / 1.25)
            act([])
        case .zoomToFit: fit()
        case .edit:
            if let chosen {
                act([.edit(id: chosen.card.id)])
            }
        case .connect: connecting = chosen?.card.id
        case .disconnect:
            if let chosen {
                act([.disconnect(id: chosen.card.id)])
            }
        case .delete:
            if let arrow {
                act([.deleteArrow(id: arrow)])
            } else if let chosen {
                act([.delete(id: chosen.card.id)])
            }
        case .color(let color):
            if let chosen {
                act([.color(card: UInt32(chosen.at), color: color)])
            }
        }
    }

    /// A tap, or two: what it hit is the core's to say, once all before it is done.
    private func tapped(_ at: CGPoint, twice: Bool) {
        let (app, rel, place, zoom) = (store.app, rel, onBoard(at), Float(zoom))
        next {
            // (an arrow within a finger's reach of the tap)
            let (hit, line) = await Task.detached {
                let hit = app.canvasCardAt(rel: rel, at: place)
                return (hit, hit == nil ? app.canvasArrowAt(rel: rel, at: place, zoom: zoom, within: 16 / zoom) : nil)
            }.value
            guard let view, !view.unreadable, !Task.isCancelled else { return }
            let card = hit.flatMap { view.cards.indices.contains(Int($0)) ? view.cards[Int($0)] : nil }
            if twice {
                switch card?.card {
                case .text?: await send([.select(id: card?.id), .edit(id: card?.id ?? "")])
                case .file(let file, _)?: store.open(file)
                case .link(let url)?:
                    if let url = URL(string: url) {
                        await UIApplication.shared.open(url)
                    }
                case nil: await send([.add(card: .text(text: ""), center: place)])
                default: break
                }
                return
            }
            arrow = card == nil ? line : nil
            if let card, let from = connecting, from != card.id {
                connecting = nil
                await send([.connect(from: from, fromSide: nil, to: card.id, toSide: nil)])
            } else {
                connecting = nil
                await send([.select(id: card?.id)])
            }
        }
    }

    /// What is typed into the card being edited: its text, and how high the card must be
    /// for it. Told to the core at once and in the order it is typed, as the text of a
    /// note is (`Workspace.typed`): it waits for nothing that is asked, and is the core's
    /// before the page is left or the app is. The core takes it for the card it edits alone.
    private func type(_ text: String) {
        guard let view, !view.unreadable, let at = view.cards.firstIndex(where: { $0.id == typing }) else { return }
        let wide = CGFloat(view.cards[at].frame.width) - 24
        let high = (text as NSString).boundingRect(with: CGSize(width: wide, height: .greatestFiniteMagnitude), options: .usesLineFragmentOrigin, attributes: [.font: UIFont.preferredFont(forTextStyle: .body)], context: nil).height
        _ = store.app.canvasDo(rel: rel, op: .text(card: UInt32(at), text: text, needs: Float(high + 40)))
        // (the card may be higher now, and there is a change to take back)
        if !asked {
            asked = true
            next {
                asked = false
                await send([])
            }
        }
    }

    /// The head of an arrow at `at`, pointing the way from `from`.
    private func head(_ at: CGPoint, from: CGPoint, _ long: CGFloat) -> Path {
        let (dx, dy) = (at.x - from.x, at.y - from.y)
        let far = max((dx * dx + dy * dy).squareRoot(), 0.001)
        let (ux, uy) = (dx / far, dy / far)
        var tip = Path()
        tip.move(to: at)
        tip.addLine(to: CGPoint(x: at.x - ux * long * 1.6 - uy * long * 0.8, y: at.y - uy * long * 1.6 + ux * long * 0.8))
        tip.addLine(to: CGPoint(x: at.x - ux * long * 1.6 + uy * long * 0.8, y: at.y - uy * long * 1.6 - ux * long * 0.8))
        tip.closeSubpath()
        return tip
    }

    // ---------- the bar ----------

    private func button(_ name: String, _ image: String, _ id: String, _ wish: CanvasAct) -> some View {
        Button { does(wish) } label: {
            Label(tr(name), systemImage: image)
        }
        .accessibilityIdentifier(id)
    }

    private func bar(_ view: CanvasView) -> some View {
        let chosen = selected(view)
        return ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 16) {
                Menu {
                    button("Add card", "note.text", "canvas-add-card", .addCard)
                    button("Add note", "doc", "canvas-add-note", .addNote)
                    button("Add link", "link", "canvas-add-link", .addLink)
                    button("Add group", "rectangle.dashed", "canvas-add-group", .addGroup)
                } label: {
                    Label(tr("Add card"), systemImage: "plus")
                }
                .accessibilityIdentifier("canvas-add")
                button("Undo", "arrow.uturn.backward", "canvas-undo", .undo)
                    .disabled(!view.canUndo)
                button("Redo", "arrow.uturn.forward", "canvas-redo", .redo)
                    .disabled(!view.canRedo)
                Menu {
                    if case .text? = chosen?.card.card {
                        button("Edit", "pencil", "canvas-edit", .edit)
                    }
                    if case .group? = chosen?.card.card {} else {
                        button("Connect", "arrow.right", "canvas-connect", .connect)
                    }
                    button("Remove connections", "scissors", "canvas-disconnect", .disconnect)
                    Divider()
                    ForEach(Array(Self.colors.enumerated()), id: \.offset) { at, color in
                        Button { does(.color(color: String(at + 1))) } label: {
                            Label {
                                Text("\(tr("Color")) \(at + 1)")
                            } icon: {
                                Image(uiImage: UIImage(systemName: "circle.fill")?.withTintColor(UIColor(color.color), renderingMode: .alwaysOriginal) ?? UIImage())
                            }
                        }
                        .accessibilityIdentifier("canvas-color-\(at + 1)")
                    }
                    button("Remove color", "circle.slash", "canvas-color-none", .color(color: nil))
                } label: {
                    Label(tr("Card"), systemImage: "rectangle.and.pencil.and.ellipsis")
                }
                .disabled(chosen == nil)
                .accessibilityIdentifier("canvas-card")
                button("Delete", "trash", "canvas-delete", .delete)
                    .disabled(chosen == nil && arrow == nil)
                if view.editing != nil {
                    Button(tr("Done")) { act([.endEdit]) }
                        .accessibilityIdentifier("canvas-done")
                }
                if connecting != nil {
                    Text(tr("Tap the card to connect to"))
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .accessibilityIdentifier("canvas-connecting")
                }
                Divider().frame(height: 20)
                button("Zoom out", "minus.magnifyingglass", "canvas-zoom-out", .zoomOut)
                Text("\(Int((zoom * 100).rounded()))%")
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("canvas-zoom")
                button("Zoom in", "plus.magnifyingglass", "canvas-zoom-in", .zoomIn)
                button("Zoom to fit", "arrow.up.left.and.arrow.down.right", "canvas-fit", .zoomToFit)
            }
            .labelStyle(.iconOnly)
            .padding(.horizontal)
            .padding(.vertical, 8)
        }
        .accessibilityIdentifier("canvas-bar")
    }

    // ---------- the board ----------

    private func board(_ view: CanvasView) -> some View {
        // (the groups lie behind the cards: `CanvasView.cards`)
        let cards = Array(view.cards.enumerated())
        let order = cards.filter { if case .group = $0.element.card { true } else { false } } + cards.filter { if case .group = $0.element.card { false } else { true } }
        let sight = CGRect(origin: .zero, size: size)
        return ZStack(alignment: .topLeading) {
            // the dots of the board and the arrows, drawn as they are shown
            Canvas { context, size in
                let step = 20 * zoom * (zoom < 0.5 ? 4 : 1)
                var dots = Path()
                var x = origin.x.truncatingRemainder(dividingBy: step)
                while x < size.width {
                    var y = origin.y.truncatingRemainder(dividingBy: step)
                    while y < size.height {
                        dots.addEllipse(in: CGRect(x: x - 1, y: y - 1, width: 2, height: 2))
                        y += step
                    }
                    x += step
                }
                context.fill(dots, with: .color(Color(.separator)))
                for line in view.arrows where line.curve.count == 4 {
                    let at = line.curve.map(onScreen)
                    var path = Path()
                    path.move(to: at[0])
                    path.addCurve(to: at[3], control1: at[1], control2: at[2])
                    guard path.boundingRect.insetBy(dx: -20, dy: -20).intersects(sight) else { continue }
                    let color = line.id == arrow ? Color.accentColor : line.color?.color ?? Color(.secondaryLabel)
                    let wide = 2 * zoom.squareRoot() * (line.id == arrow ? 2 : 1)
                    context.stroke(path, with: .color(color), lineWidth: wide)
                    // its heads, as the file has them: along the way it arrives, and leaves
                    if line.toEnd {
                        context.fill(head(at[3], from: at[2], 6 + wide * 2), with: .color(color))
                    }
                    if line.fromEnd {
                        context.fill(head(at[0], from: at[1], 6 + wide * 2), with: .color(color))
                    }
                }
            }
            .accessibilityHidden(true)
            ForEach(order, id: \.offset) { at, card in
                let frame = placed(at, card)
                // (only what is in sight is made; a group has its label above it)
                if screen(frame).insetBy(dx: 0, dy: -30).intersects(sight) {
                    if card.id == typing, view.editing == typing {
                        TextEditor(text: $typed)
                            .font(.body)
                            .scrollContentBackground(.hidden)
                            .focused($focused)
                            .padding(6)
                            .frame(width: frame.width, height: frame.height)
                            .background(Color(.secondarySystemBackground), in: .rect(cornerRadius: 8))
                            .overlay(RoundedRectangle(cornerRadius: 8).stroke(Color.accentColor, lineWidth: 2))
                            .scaleEffect(zoom, anchor: .topLeading)
                            .offset(x: origin.x + frame.minX * zoom, y: origin.y + frame.minY * zoom)
                            .accessibilityIdentifier("canvas-editor")
                            .onAppear { focused = true }
                            .onChange(of: typed) { _, text in type(text) }
                            // (the keyboard is put away: the card is edited no more, as in the window)
                            .onChange(of: focused) { _, focused in
                                if !focused, typing != nil {
                                    act([.endEdit])
                                }
                            }
                    } else {
                        CanvasCardView(store: store, rel: rel, card: card, selected: card.id == view.selected, from: card.id == connecting)
                            .frame(width: frame.width, height: frame.height)
                            .scaleEffect(zoom, anchor: .topLeading)
                            .offset(x: origin.x + frame.minX * zoom, y: origin.y + frame.minY * zoom)
                            // (a touch is the board's: what it hits is the core's to say)
                            .allowsHitTesting(false)
                            .accessibilityElement(children: .ignore)
                            .accessibilityLabel(said(card))
                            .accessibilityValue("\(Int(card.frame.x)), \(Int(card.frame.y)), \(Int(card.frame.width)) × \(Int(card.frame.height))")
                            .accessibilityAddTraits(card.id == view.selected ? [.isButton, .isSelected] : .isButton)
                            .accessibilityIdentifier("canvas-card-\(at)")
                    }
                }
            }
            // the labels of the arrows, each in the middle between its ends
            ForEach(view.arrows.filter { $0.label != nil && $0.curve.count == 4 }, id: \.id) { line in
                let (from, to) = (onScreen(line.curve[0]), onScreen(line.curve[3]))
                let at = CGPoint(x: (from.x + to.x) / 2, y: (from.y + to.y) / 2)
                if sight.contains(at) {
                    Text(line.label ?? "")
                        .font(.system(size: 13 * zoom))
                        .padding(3 * zoom)
                        .background(Color(.systemBackground), in: .rect(cornerRadius: 4))
                        .fixedSize()
                        .position(at)
                        .allowsHitTesting(false)
                        .accessibilityIdentifier("canvas-arrow-\(line.id)")
                }
            }
            if view.cards.isEmpty {
                Text(tr("Tap twice to add a card"))
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .allowsHitTesting(false)
                    .accessibilityIdentifier("canvas-empty")
            }
            // the corner the selected card is resized by
            if let chosen = selected(view), view.editing == nil {
                let frame = screen(placed(chosen.at, chosen.card))
                Image(systemName: "arrow.up.left.and.arrow.down.right.circle.fill")
                    .font(.title2)
                    .symbolRenderingMode(.hierarchical)
                    .frame(width: 44, height: 44)
                    .contentShape(.rect)
                    .position(x: frame.maxX, y: frame.maxY)
                    .gesture(
                        DragGesture(minimumDistance: 1)
                            .onChanged { resizing = (chosen.at, $0.translation) }
                            .onEnded { drag in
                                // (shown as large as it was let go, until the core says how large it is)
                                resizing = (chosen.at, drag.translation)
                                let size = placed(chosen.at, chosen.card).size
                                self.view?.cards[chosen.at].frame.width = Float(size.width)
                                self.view?.cards[chosen.at].frame.height = Float(size.height)
                                resizing = nil
                                act([.resize(card: UInt32(chosen.at), by: Point(x: Float(drag.translation.width / zoom), y: Float(drag.translation.height / zoom)))])
                            }
                    )
                    .accessibilityLabel(tr("Card size"))
                    .accessibilityIdentifier("canvas-resize")
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .clipped()
        .contentShape(.rect)
        .onGeometryChange(for: CGSize.self, of: \.size) { new in
            size = new
            if !fitted, self.view != nil {
                fitted = true
                fit()
            }
        }
        .onTapGesture(count: 2, coordinateSpace: .local) { tapped($0, twice: true) }
        .onTapGesture(coordinateSpace: .local) { tapped($0, twice: false) }
        .gesture(drag.simultaneously(with: pinch))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("canvas-board")
    }

    /// What VoiceOver says of a card: all of its text, the name of its file, its address,
    /// its label.
    private func said(_ card: CanvasCard) -> String {
        if case .text(let text) = card.card, !text.isEmpty {
            return text
        }
        return card.name
    }

    /// A finger moves the card it began on, or the board. What it began on is asked of the
    /// core once, as the drag begins.
    private var drag: some Gesture {
        DragGesture(minimumDistance: 8)
            .onChanged(dragged)
            .onEnded { drag in
                // (a short drag may be told at its end alone)
                dragged(drag)
                if let card = moving?.card {
                    // (shown where it was let go, until the core says where it is; the next
                    // drag is another card's)
                    let by = Point(x: Float(drag.translation.width / zoom), y: Float(drag.translation.height / zoom))
                    if view?.cards.indices.contains(card) == true {
                        view?.cards[card].frame.x += by.x
                        view?.cards[card].frame.y += by.y
                    }
                    moving = nil
                    act([.move(card: UInt32(card), by: by)])
                }
                panned = nil
                idle = false
            }
    }

    private func dragged(_ drag: DragGesture.Value) {
        // (two fingers: the pinch moves the board)
        guard pinched == nil else {
            moving = nil
            panned = nil
            idle = true
            return
        }
        if moving == nil, panned == nil, !idle {
            let hit = store.app.canvasCardAt(rel: rel, at: onBoard(drag.startLocation)).map { Int($0) }
            if let hit, let view, view.cards.indices.contains(hit) {
                // (the card being edited stays where it is)
                if view.cards[hit].id == view.editing {
                    idle = true
                } else {
                    moving = (hit, drag.translation)
                    arrow = nil
                    if view.selected != view.cards[hit].id {
                        act([.select(id: view.cards[hit].id)])
                    }
                }
            } else {
                panned = pan
            }
        }
        if let from = panned {
            pan = CGSize(width: from.width + drag.translation.width, height: from.height + drag.translation.height)
        } else if let card = moving?.card {
            moving = (card, drag.translation)
        }
    }

    /// Two fingers show the board larger or smaller, about where they are.
    private var pinch: some Gesture {
        MagnifyGesture()
            .onChanged { pinch in
                let from = pinched ?? zoom
                pinched = from
                zoomed(from * pinch.magnification, about: pinch.startLocation)
            }
            .onEnded { _ in
                pinched = nil
                act([])
            }
    }
}

/// A card of a canvas, in the units of the board (it is shown larger or smaller as a
/// whole): the Markdown of a text card and the note of a file card as the reading view
/// draws them, a picture, a file by its name, a web card by its address, a group as a
/// frame with its label above.
struct CanvasCardView: View {
    let store: Workspace
    /// the canvas
    let rel: String
    let card: CanvasCard
    let selected: Bool
    /// an arrow is drawn from it
    let from: Bool

    var body: some View {
        let tint = card.color?.color
        let edge = selected ? Color.accentColor : tint ?? Color(.separator)
        if case .group(let label) = card.card {
            RoundedRectangle(cornerRadius: 8)
                .fill((tint ?? Color(.secondaryLabel)).opacity(0.08))
                .stroke(edge, style: StrokeStyle(lineWidth: selected ? 2 : 1.5, dash: from ? [6, 4] : []))
                .overlay(alignment: .topLeading) {
                    Text(label)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .fixedSize()
                        .offset(y: -22)
                }
        } else {
            content
                .padding(12)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                .background(Color(.secondarySystemBackground))
                .background((tint ?? .clear).opacity(0.12))
                .clipShape(.rect(cornerRadius: 8))
                .overlay(RoundedRectangle(cornerRadius: 8).stroke(edge, style: StrokeStyle(lineWidth: selected ? 2 : 1.5, dash: from ? [6, 4] : [])))
        }
    }

    @ViewBuilder private var content: some View {
        switch card.card {
        case .text:
            blocks(of: rel)
        case .file(let file, _):
            switch card.shows {
            case .note?:
                VStack(alignment: .leading, spacing: 0) {
                    Text(card.name)
                        .font(.headline)
                    blocks(of: file)
                }
            case .picture?, .pixels?, .svg?:
                PictureView(store: store, rel: file, name: card.name, kind: card.shows, width: nil)
            case nil:
                Text(tr("File not found"))
                    .foregroundStyle(.secondary)
            default:
                Label(card.name, systemImage: "doc")
                    .font(.headline)
            }
        case .link(let url):
            Label(url, systemImage: "link")
                .foregroundStyle(.tint)
        case .group, .other:
            EmptyView()
        }
    }

    /// The blocks the core read of the card's Markdown, or of its note (`of`).
    private func blocks(of rel: String) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(card.blocks, id: \.line) { block in
                BlockView(store: store, rel: rel, block: block, inner: true)
            }
        }
    }
}
