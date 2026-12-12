import AVFoundation
import ImageIO
import PDFKit
import SwiftUI

/// The longer side of a picture as it is decoded, in pixels: a column of a note at three
/// pixels a point.
private let column = 2048

/// A picture of the vault inside a note: read by the system from its file (ImageIO), or
/// handed over as pixels by the core where the system has no reader (`qoi`, `pnm`, SVG:
/// `NotesApp.picture`); of a PDF its first page, drawn by the system (PDFKit). Read and
/// decoded off the main actor, no larger than it is shown.
struct PictureView: View {
    let store: Workspace
    let rel: String
    /// what VoiceOver calls it: the target of the embed
    let name: String
    /// what reads it: the system a picture or a PDF, the core any other
    let kind: FileKind?
    /// the width the embed asks for
    let width: Float?
    /// counted up when the picture was read: it is drawn from where it is kept
    @State private var read = 0

    /// What came of reading the picture: it, and how wide it is by itself, or why not.
    enum Held {
        case picture(UIImage, CGFloat)
        case problem(String)
    }

    /// what the picture is kept by: its file, in its vault
    private var key: NSString {
        "\(store.vault?.dir ?? "")/\(rel)" as NSString
    }

    /// The pictures that were read, by their vault and file: one that comes in sight again (the
    /// stack of the note makes its view anew) is there at once and as large as it was,
    /// so nothing below it moves. The system drops them when memory is short; the app,
    /// when the files may be others (`Workspace.heard`).
    static let kept = NSCache<NSString, Kept>()

    final class Kept {
        let held: Held
        init(_ held: Held) { self.held = held }
    }

    var body: some View {
        // (asked for again whenever the core was: the file may be another now)
        let _ = (read, store.stamp)
        Group {
            switch Self.kept.object(forKey: key)?.held {
            case .picture(let image, let natural):
                Image(uiImage: image)
                    .resizable()
                    .scaledToFit()
                    .frame(maxWidth: width.map { CGFloat($0) } ?? natural)
                    .clipShape(.rect(cornerRadius: 4))
                    .accessibilityLabel(name)
            case .problem(let why):
                Text(why)
                    .italic()
                    .foregroundStyle(.secondary)
            case nil:
                ProgressView()
            }
        }
        .task(id: [key as String, String(store.stamp)]) {
            // (the vault it is of now: another may be open once it is read)
            let key = key
            guard Self.kept.object(forKey: key) == nil else { return }
            let (app, rel, kind) = (store.app, rel, kind)
            let path = app.filePath(rel: rel)
            let held = await Task.detached { Self.decode(app, rel, path, kind) }.value ?? .problem(tr("This picture could not be read."))
            Self.kept.setObject(Kept(held), forKey: key)
            read += 1
        }
    }

    /// `most`: the longer side of what is made of it, in pixels (in its tab, more than in a note).
    nonisolated static func decode(_ app: NotesApp, _ rel: String, _ path: String?, _ kind: FileKind?, most: Int = column) -> Held? {
        if kind == .pdf {
            guard let path, let page = PDFDocument(url: URL(fileURLWithPath: path))?.page(at: 0) else { return nil }
            let size = page.bounds(for: .mediaBox).size
            let scale = min(2, CGFloat(most) / max(size.width, size.height, 1))
            return .picture(page.thumbnail(of: CGSize(width: size.width * scale, height: size.height * scale), for: .mediaBox), size.width)
        }
        if kind == .picture {
            guard let path, let source = CGImageSourceCreateWithURL(URL(fileURLWithPath: path) as CFURL, nil) else { return nil }
            let options: [CFString: Any] = [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: most,
            ]
            guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else { return nil }
            let said = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any]
            return .picture(UIImage(cgImage: image), said?[kCGImagePropertyPixelWidth] as? CGFloat ?? CGFloat(image.width))
        }
        switch app.picture(rel: rel, maxPx: UInt32(most)) {
        case .pixels(let width, let height, let natural, _, let rgba):
            // (red, green, blue, alpha, the colours multiplied with the alpha already)
            guard let bytes = CGDataProvider(data: rgba as CFData), let space = CGColorSpace(name: CGColorSpace.sRGB),
                  let image = CGImage(
                      width: Int(width), height: Int(height), bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: Int(width) * 4, space: space,
                      bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue), provider: bytes, decode: nil,
                      shouldInterpolate: true, intent: .defaultIntent)
            else { return nil }
            return .picture(UIImage(cgImage: image), CGFloat(natural))
        case .unreadable(let why):
            return .problem(why)
        case nil:
            return nil
        }
    }
}

/// A sound of the vault inside a note: its name, played and paused by a tap (AVFoundation).
struct Sound: View {
    let name: String
    let path: String
    @State private var player: AVPlayer?
    @State private var playing = false

    var body: some View {
        Button {
            let player = player ?? AVPlayer(url: URL(fileURLWithPath: path))
            self.player = player
            if playing {
                player.pause()
            } else {
                player.play()
            }
            playing.toggle()
        } label: {
            Label(name, systemImage: playing ? "pause.circle" : "play.circle")
        }
        .accessibilityHint(tr(playing ? "Pause" : "Play"))
        .onReceive(NotificationCenter.default.publisher(for: .AVPlayerItemDidPlayToEndTime)) { ended in
            // (this sound's end, not another's)
            guard let item = player?.currentItem, ended.object as? AVPlayerItem === item else { return }
            playing = false
            player?.seek(to: .zero)
        }
        .onDisappear {
            player?.pause()
            playing = false
        }
    }
}

/// A Mermaid flowchart: the core reads it and lays it out (`mermaidChart`,
/// `mermaidLayout`) from the sizes its labels take here, in the text size of the system.
/// One wider than the note is drawn as it is, to scroll sideways.
struct MermaidView: View {
    let source: String
    @Environment(\.dynamicTypeSize) private var textSize

    var body: some View {
        // (measured again when the text size of the system changes)
        let _ = textSize
        let font = UIFont.preferredFont(forTextStyle: .subheadline)
        // (a label is broken into lines from this width on)
        let wrap = font.pointSize * 13
        let chart = mermaidChart(source: source)
        let sizes = (chart?.nodes ?? []).map { node in
            let box = (node.label as NSString).boundingRect(
                with: CGSize(width: wrap, height: .greatestFiniteMagnitude), options: .usesLineFragmentOrigin, attributes: [.font: font], context: nil)
            return Size(width: Float(box.width.rounded(.up)), height: Float(box.height.rounded(.up)))
        }
        if let chart, let layout = mermaidLayout(source: source, sizes: sizes) {
            let drawn = Canvas { context, _ in
                Self.draw(chart, layout, wrap, &context)
            }
            .frame(width: CGFloat(layout.size.width), height: CGFloat(layout.size.height))
            .accessibilityElement()
            .accessibilityLabel(tr("diagram") + ": " + chart.nodes.map(\.label).joined(separator: ", "))
            .accessibilityAddTraits(.isImage)
            ViewThatFits(in: .horizontal) {
                drawn
                ScrollView(.horizontal) { drawn }
            }
            .padding(10)
            .frame(maxWidth: .infinity)
            .overlay(RoundedRectangle(cornerRadius: 6).stroke(Color(.separator)))
        }
    }

    private static func draw(_ chart: MermaidChart, _ layout: MermaidLayout, _ wrap: CGFloat, _ context: inout GraphicsContext) {
        let at = { (p: Point) in CGPoint(x: CGFloat(p.x), y: CGFloat(p.y)) }
        for (edge, line) in zip(chart.edges, layout.lines) {
            let (from, to) = (at(line.from), at(line.to))
            var path = Path()
            path.move(to: from)
            path.addLine(to: to)
            context.stroke(path, with: .color(.secondary), style: StrokeStyle(lineWidth: edge.thick ? 2.5 : 1.5, dash: edge.dashed ? [6, 4] : []))
            if edge.arrow, layout.boxes.indices.contains(Int(edge.from)), layout.boxes.indices.contains(Int(edge.to)) {
                // (it points the way from box to box)
                let (a, b) = (at(layout.boxes[Int(edge.from)].center), at(layout.boxes[Int(edge.to)].center))
                let length = max(hypot(b.x - a.x, b.y - a.y), 1)
                let (dx, dy) = ((b.x - a.x) / length, (b.y - a.y) / length)
                var head = Path()
                head.move(to: to)
                head.addLine(to: CGPoint(x: to.x - dx * 9 - dy * 4.5, y: to.y - dy * 9 + dx * 4.5))
                head.addLine(to: CGPoint(x: to.x - dx * 9 + dy * 4.5, y: to.y - dy * 9 - dx * 4.5))
                head.closeSubpath()
                context.fill(head, with: .color(.secondary))
            }
            if !edge.label.isEmpty {
                let text = context.resolve(Text(edge.label).font(.caption))
                let size = text.measure(in: CGSize(width: wrap, height: .greatestFiniteMagnitude))
                let middle = CGPoint(x: (from.x + to.x) / 2, y: (from.y + to.y) / 2)
                let back = CGRect(x: middle.x - size.width / 2 - 3, y: middle.y - size.height / 2 - 3, width: size.width + 6, height: size.height + 6)
                context.fill(Path(roundedRect: back, cornerRadius: 4), with: .color(Color(.systemBackground)))
                context.draw(text, at: middle)
            }
        }
        for (node, box) in zip(chart.nodes, layout.boxes) {
            let middle = at(box.center)
            let (width, height) = (CGFloat(box.size.width), CGFloat(box.size.height))
            let rect = CGRect(x: middle.x - width / 2, y: middle.y - height / 2, width: width, height: height)
            var outline = Path()
            switch node.shape {
            case .rect:
                outline = Path(roundedRect: rect, cornerRadius: 2)
            case .round:
                outline = Path(roundedRect: rect, cornerRadius: height / 2)
            case .circle:
                outline = Path(ellipseIn: CGRect(x: middle.x - width / 2, y: middle.y - width / 2, width: width, height: width))
            case .diamond:
                outline.addLines([CGPoint(x: rect.midX, y: rect.minY), CGPoint(x: rect.maxX, y: rect.midY), CGPoint(x: rect.midX, y: rect.maxY), CGPoint(x: rect.minX, y: rect.midY)])
                outline.closeSubpath()
            case .flag:
                outline.addLines([CGPoint(x: rect.minX, y: rect.minY), CGPoint(x: rect.maxX, y: rect.minY), CGPoint(x: rect.maxX, y: rect.maxY), CGPoint(x: rect.minX, y: rect.maxY), CGPoint(x: rect.minX + 10, y: rect.midY)])
                outline.closeSubpath()
            }
            context.fill(outline, with: .color(Color(.secondarySystemBackground)))
            context.stroke(outline, with: .color(.accentColor), lineWidth: 1.5)
            let text = context.resolve(Text(node.label).font(.subheadline))
            let size = text.measure(in: CGSize(width: wrap, height: .greatestFiniteMagnitude))
            context.draw(text, in: CGRect(x: middle.x - size.width / 2, y: middle.y - size.height / 2, width: size.width, height: size.height))
        }
    }
}
