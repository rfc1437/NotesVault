import SwiftUI

/// The graph of the notes in its tab: a dot for each note, a line for each link, moved with
/// a finger and zoomed with two. Which dots there are, where they stand, how large they
/// are and when they rest are the core's (`NotesApp.graphStep`): asked a step at a time
/// off the main actor while the graph is shown, the app is in front and the dots move.
/// Which dot a tap hits is worked out here, from the places the core gave: the core has
/// no function for it.
struct GraphPage: View {
    @Bindable var store: Workspace
    @Environment(\.scenePhase) private var phase
    @State private var graph: Graph?
    @State private var size = CGSize.zero
    /// a drag: where the graph was when it began
    @State private var panned: CGSize?
    /// a pinch: how large the graph was when it began
    @State private var pinched: CGFloat?

    private var zoom: CGFloat { store.graphZoom }

    private func onScreen(_ at: Point) -> CGPoint {
        CGPoint(x: size.width / 2 + store.graphPan.width + CGFloat(at.x) * zoom, y: size.height / 2 + store.graphPan.height + CGFloat(at.y) * zoom)
    }

    private func radius(_ node: GraphNode) -> CGFloat {
        CGFloat(node.radius) * zoom.squareRoot()
    }

    var body: some View {
        ZStack(alignment: .topLeading) {
            if let graph {
                drawing(graph)
                // what VoiceOver and a test find: the notes in sight, once nothing moves
                if graph.settled, panned == nil, pinched == nil {
                    let sight = CGRect(origin: .zero, size: size)
                    ForEach(Array(graph.nodes.enumerated()), id: \.offset) { at, node in
                        let place = onScreen(node.at)
                        if sight.contains(place) {
                            Color.clear
                                .frame(width: 2 * radius(node), height: 2 * radius(node))
                                .position(place)
                                .allowsHitTesting(false)
                                .accessibilityElement()
                                .accessibilityLabel(node.name)
                                .accessibilityAddTraits(graph.current == UInt32(at) ? [.isButton, .isSelected] : .isButton)
                                .accessibilityAction { store.open(node.rel) }
                                .accessibilityIdentifier("graph-node-\(node.rel)")
                        }
                    }
                }
            } else {
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .clipped()
        .contentShape(.rect)
        .onGeometryChange(for: CGSize.self, of: \.size) { size = $0 }
        .onTapGesture(coordinateSpace: .local) { at in
            // the nearest dot within a finger's reach
            let near = (graph?.nodes ?? []).map { node -> (GraphNode, CGFloat) in
                let place = onScreen(node.at)
                return (node, hypot(place.x - at.x, place.y - at.y))
            }
            if let hit = near.filter({ $0.1 <= max(radius($0.0), 22) }).min(by: { $0.1 < $1.1 }) {
                store.open(hit.0.rel)
            }
        }
        .gesture(drag.simultaneously(with: pinch))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(graph?.settled == true ? "graph-settled" : "graph-moving")
        // A step each frame until the dots rest, as the window makes them. Begun again
        // when the core was asked again (the notes may be others: `Effect.rescanned`) and
        // when the app comes to the front; ended when the tab is left or the app is.
        .task(id: [store.stamp, phase == .active ? 1 : 0]) {
            guard phase == .active else { return }
            let app = store.app
            while !Task.isCancelled {
                let new = await Task.detached { app.graphStep(steps: 1) }.value
                guard !Task.isCancelled else { return }
                graph = new
                if new.settled { return }
                try? await Task.sleep(for: .milliseconds(16))
            }
        }
    }

    /// The links and the dots that are in sight, and the names from a zoom on, as the
    /// window draws them.
    private func drawing(_ graph: Graph) -> some View {
        Canvas { context, size in
            let sight = CGRect(origin: .zero, size: size)
            let at = graph.nodes.map { onScreen($0.at) }
            var lines = Path()
            for edge in graph.edges {
                let (from, to) = (at[Int(edge.from)], at[Int(edge.to)])
                if CGRect(x: min(from.x, to.x), y: min(from.y, to.y), width: abs(from.x - to.x), height: abs(from.y - to.y)).intersects(sight) {
                    lines.move(to: from)
                    lines.addLine(to: to)
                }
            }
            context.stroke(lines, with: .color(Color(.secondaryLabel).opacity(0.4)), lineWidth: 1)
            var dots = Path()
            for (node, place) in zip(graph.nodes, at) where sight.insetBy(dx: -60, dy: -60).contains(place) {
                let r = radius(node)
                dots.addEllipse(in: CGRect(x: place.x - r, y: place.y - r, width: 2 * r, height: 2 * r))
                if zoom > 0.6 {
                    context.draw(Text(node.name).font(.system(size: 12)).foregroundStyle(Color(.label).opacity(0.85)), at: CGPoint(x: place.x, y: place.y + r + 3), anchor: .top)
                }
            }
            context.fill(dots, with: .color(Color(.secondaryLabel)))
            // the note that was looked at before the graph
            if let current = graph.current.map({ Int($0) }), graph.nodes.indices.contains(current) {
                let r = radius(graph.nodes[current])
                context.fill(Path(ellipseIn: CGRect(x: at[current].x - r, y: at[current].y - r, width: 2 * r, height: 2 * r)), with: .color(.accentColor))
            }
        }
        .accessibilityHidden(true)
    }

    private var drag: some Gesture {
        DragGesture(minimumDistance: 8)
            .onChanged { drag in
                // (two fingers: the pinch moves the graph)
                guard pinched == nil else { return }
                let from = panned ?? store.graphPan
                panned = from
                store.graphPan = CGSize(width: from.width + drag.translation.width, height: from.height + drag.translation.height)
            }
            .onEnded { _ in panned = nil }
    }

    /// Two fingers show the graph larger or smaller, about where they are.
    private var pinch: some Gesture {
        MagnifyGesture()
            .onChanged { pinch in
                let from = pinched ?? zoom
                pinched = from
                let (about, pan, was) = (pinch.startLocation, store.graphPan, zoom)
                let new = min(max(from * pinch.magnification, 0.2), 5)
                // (the place under the fingers stays where it is)
                let held = CGPoint(x: (about.x - size.width / 2 - pan.width) / was, y: (about.y - size.height / 2 - pan.height) / was)
                store.graphZoom = new
                store.graphPan = CGSize(width: about.x - size.width / 2 - held.x * new, height: about.y - size.height / 2 - held.y * new)
            }
            .onEnded { _ in pinched = nil }
    }
}
