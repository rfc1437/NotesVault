import SwiftUI

/// The search in all files: the notes the core finds for what is typed (`NotesApp.search`),
/// each with its lines that match; a line opens the note there (`Command.openAt`). The
/// core is asked off the main actor, a moment after the last keystroke. With a tag: the
/// notes that carry it (`NotesApp.tagged`), and nothing to type.
struct Search: View {
    @Bindable var store: Workspace
    var tag: String?
    @State private var hits: [SearchHit] = []
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            if tag == nil {
                list
                    .searchable(text: $store.query, placement: .navigationBarDrawer(displayMode: .always), prompt: tr("Search…"))
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
            } else {
                list
            }
        }
    }

    private var list: some View {
            List(hits, id: \.rel) { hit in
                Section {
                    Button { store.leave { store.open(hit.rel) } } label: {
                        VStack(alignment: .leading) {
                            Text(hit.name)
                                .bold()
                            Text(hit.rel)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                    .accessibilityIdentifier("hit-\(hit.rel)")
                    ForEach(hit.lines, id: \.line) { line in
                        Button { store.go(hit.rel, line: line.line) } label: {
                            HStack(alignment: .firstTextBaseline) {
                                Text(String(line.line + 1))
                                    .font(.caption.monospacedDigit())
                                    .foregroundStyle(.secondary)
                                Text(line.text)
                            }
                        }
                        .accessibilityIdentifier("hit-\(hit.rel)-\(line.line)")
                    }
                }
                .tint(.primary)
            }
            .overlay {
                if hits.isEmpty, tag == nil, !store.query.isEmpty {
                    ContentUnavailableView(tr("No results"), systemImage: "magnifyingglass")
                }
            }
            // (asked again where the vault is another one now: `Workspace.stamp`)
            .task(id: [store.query, String(store.stamp)]) {
                let (app, query, tag) = (store.app, store.query, tag)
                if tag == nil {
                    try? await Task.sleep(for: .milliseconds(150))
                }
                guard !Task.isCancelled else { return }
                let found = await Task.detached { tag.map { app.tagged(tag: $0) } ?? app.search(query: query) }.value
                if !Task.isCancelled {
                    hits = found
                }
            }
            .navigationTitle(tag ?? tr("Search in all files"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(tr("Done")) { dismiss() }
                }
            }
    }
}

/// What is beside a note: the notes that link to it and those that only name it, its own
/// links, its headings and properties, and the tags of the vault. All of it is the core's
/// (`Note`, `NotesApp.mentions`, `NotesApp.tags`); a row opens a note, goes to a heading
/// or lists the notes of a tag.
struct Inspector: View {
    let store: Workspace
    /// the notes that name the note shown: the core reads every note for them, off the
    /// main actor, and only while this is in sight
    @State private var mentions: [Candidate] = []

    var body: some View {
        // (asked again whenever the core was: `Workspace.refresh`)
        let _ = store.stamp
        let tags = store.app.tags()
        let open = { (rel: String) in store.leave { store.open(rel) } }
        List {
            if store.tab?.kind == .note, let note = store.note {
                Section(tr("Linked mentions  {}").replacingOccurrences(of: "{}", with: String(note.backlinks.count))) {
                    ForEach(note.backlinks, id: \.rel) { from in
                        Button { open(from.rel) } label: {
                            VStack(alignment: .leading) {
                                Text(from.name)
                                ForEach(Array(from.lines.prefix(2).enumerated()), id: \.offset) { _, line in
                                    Text(line.trimmingCharacters(in: .whitespaces))
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                            }
                        }
                        .accessibilityIdentifier("inspector-backlink-\(from.rel)")
                    }
                }
                Section(tr("Unlinked mentions  {}").replacingOccurrences(of: "{}", with: String(mentions.count))) {
                    ForEach(mentions, id: \.rel) { from in
                        Button(from.name) { open(from.rel) }
                            .accessibilityIdentifier("inspector-mention-\(from.rel)")
                    }
                }
                Section(tr("Outgoing links")) {
                    ForEach(note.outgoing, id: \.link) { link in
                        outgoing(link)
                            .accessibilityIdentifier("inspector-outgoing-\(link.link)")
                    }
                }
                Section(tr("Outline")) {
                    if note.outline.isEmpty {
                        Text(tr("No headings in this note."))
                            .foregroundStyle(.secondary)
                    }
                    ForEach(note.outline, id: \.line) { heading in
                        Button(heading.text) { store.go(note.rel, line: heading.line) }
                            .padding(.leading, CGFloat(heading.level - 1) * 14)
                            .accessibilityIdentifier("inspector-heading-\(heading.line)")
                    }
                }
                Section(tr("Properties")) {
                    ForEach(note.properties.filter { !$0.key.isEmpty }, id: \.key) { property in
                        LabeledContent(property.key, value: property.text ?? "")
                            .accessibilityElement(children: .combine)
                            .accessibilityIdentifier("inspector-property-\(property.key)")
                    }
                    Button(tr("+  Add property")) { store.leave { store.ask(.property(note.rel)) } }
                        .tint(.accentColor)
                        .accessibilityIdentifier("inspector-property-add")
                }
            }
            Section(tr("Tags")) {
                if tags.isEmpty {
                    Text(tr("No tags yet. Write #tag in a note."))
                        .foregroundStyle(.secondary)
                }
                ForEach(tags, id: \.tag) { tag in
                    Button { store.tagged(tag.tag) } label: {
                        LabeledContent(tag.tag, value: String(tag.count))
                    }
                    .accessibilityIdentifier("inspector-tag-\(tag.tag)")
                }
            }
        }
        .tint(.primary)
        .task(id: [store.tab?.rel ?? "", String(store.stamp)]) {
            let (app, rel) = (store.app, store.tab?.kind == .note ? store.tab?.rel : nil)
            let found = await Task.detached { rel.map { app.mentions(rel: $0) } ?? [] }.value
            if !Task.isCancelled {
                mentions = found
            }
        }
        .accessibilityIdentifier("inspector")
    }

    /// A link of the note: to a file, which it opens; to a note that is not there yet,
    /// which following it makes; to a folder, which is only named.
    @ViewBuilder private func outgoing(_ link: Outgoing) -> some View {
        switch link.to {
        case .file(let rel):
            Button(link.link) { store.leave { store.open(rel) } }
        case .missing:
            Button("\(link.link)  (\(tr("not created yet")))") {
                store.leave {
                    store.run(.openLink(target: link.link))
                    store.column = .detail
                }
            }
            .foregroundStyle(.secondary)
        case .folder:
            Text("\(link.link)  (\(tr("is a folder")))")
                .foregroundStyle(.secondary)
        }
    }
}

/// File recovery: the snapshots of a note, newest first; one is read, and put in place of
/// the note (`Command.restoreSnapshot`).
struct Recovery: View {
    let store: Workspace
    let rel: String
    @State private var snapshots: [Snapshot] = []
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List(Array(snapshots.enumerated()), id: \.element.id) { index, snapshot in
                NavigationLink(snapshot.label) {
                    SnapshotText(store: store, rel: rel, snapshot: snapshot)
                }
                .accessibilityIdentifier("snapshot-\(index)")
            }
            .overlay {
                if snapshots.isEmpty {
                    ContentUnavailableView(tr("No snapshots yet. They are taken while you edit notes."), systemImage: "clock.arrow.circlepath")
                }
            }
            .task { snapshots = store.app.snapshots(rel: rel) }
            .navigationTitle(tr("File recovery"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(tr("Done")) { dismiss() }
                }
            }
        }
    }
}

/// A snapshot of a note, to read and to restore.
struct SnapshotText: View {
    let store: Workspace
    let rel: String
    let snapshot: Snapshot
    @State private var text: String?

    var body: some View {
        ScrollView {
            Text(text ?? "")
                .font(.callout.monospaced())
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding()
                .accessibilityIdentifier("snapshot-text")
        }
        .task { text = store.app.snapshotText(rel: rel, id: snapshot.id) }
        .navigationTitle(snapshot.label)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button(tr("Restore")) {
                    if let text {
                        store.leave { store.run(.restoreSnapshot(rel: rel, text: text)) }
                    }
                }
                .disabled(text == nil)
                .accessibilityIdentifier("snapshot-restore")
            }
        }
    }
}
