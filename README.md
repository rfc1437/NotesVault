# Notes Vault

A fast, local-first notes app for Markdown, written in Rust.

Your notes are plain `.md` files in a folder on your disk: the **vault**. Notes Vault reads and
writes those files directly. There is no database, no account and no cloud, so your notes stay
readable with any text editor and work with whatever backup or sync tool you already use.
Notes link to each other with `[[wiki links]]`, so the vault grows into a personal knowledge
base you can browse, search and see as a graph.

![Notes Vault showing a note with the file list](docs/screenshot.png)

## Features

**Writing**
- Three views per tab: **Live Preview** (formatted text; the line you click turns into raw
  Markdown), **Source mode** (plain Markdown with syntax highlighting) and **Reading view**.
  Switch with ⌘E / Ctrl+E or the button in the note header.
- Markdown with headings, bold/italic/strikethrough/highlight, lists, task checkboxes,
  quotes, callouts, code blocks, tables, links and `#tags`.
- `[[` opens link suggestions for notes and attachments.
- **Format** and **Insert** menus: headings, lists, checkboxes, links, tables, callouts,
  code blocks, the current date and time, templates, attachments.
- **Properties**: YAML front matter is shown as a typed editor (text, list, tags, number,
  checkbox, date with a calendar, date-time). You can add, retype or remove properties one
  at a time. Parts the editor doesn't understand are kept as they are.
- Pictures and files dragged into the window or pasted from the clipboard are copied into
  the vault and embedded with `![[…]]`. Embedded notes are shown inline.
- Notes save automatically as you type.

**Organizing and finding**
- A file list with folders; create, rename, delete (into the vault's `.trash` folder) and
  bookmark files. Renaming a note updates the links that point to it.
- Tabs with back/forward history. The open tabs of each vault come back on the next start.
- Full-text search, a quick switcher (⌘O / Ctrl+O) and a command palette (⌘P / Ctrl+P).
- Right sidebar with backlinks (linked and unlinked mentions), outgoing links, all tags and
  the outline of the current note.
- **Graph view** of how notes link to each other.
- **Canvas**: an infinite board with text cards, note cards, pictures and arrows, stored in the
  open [JSON Canvas](https://jsoncanvas.org) format (`.canvas`).
- Daily notes (one note per day) and templates with `{{title}}`, `{{date}}` and `{{time}}`.

**App**
- Several vaults: switch from the button at the bottom left, or manage, create and open vaults
  on the vault screen.
- A native macOS menu bar (File, Edit, Insert, Format, View, Window, Help); on other systems
  the same menus are in the window.
- Dark and light theme, font size, readable line length and default views in the settings.

![Typed properties editor](docs/properties.png)

## Platforms

Notes Vault is built with [eframe/egui](https://github.com/emilk/egui) and runs on macOS,
Windows and Linux. Development and testing happen on macOS; the Windows and Linux builds
are expected to work but are less tested.

## Build and run

You need a recent Rust toolchain (edition 2024).

```sh
cargo run --release        # start the app
cargo test                 # unit tests
cargo run -- --screenshot shots/now.png   # render the sample vault, save a PNG, exit
```

## Release (macOS)

```sh
packaging/release-macos.sh
```

This produces in `dist/`:

| Artifact | What it is |
| --- | --- |
| `NotesVault.app` | app bundle (`de.rfc1437.notesvault`), icon, version from `Cargo.toml` |
| `NotesVault-<version>.dmg` | compressed disk image with the app and an Applications shortcut |

Options (environment variables):

- `SIGN_IDENTITY="Developer ID Application: … (TEAMID)"`: sign for distribution. The
  default is an ad-hoc signature, which runs on the Mac it was built on.
- `NOTARY_PROFILE=<profile>`: notarize and staple the DMG (run `xcrun notarytool store-credentials` first).
- `UNIVERSAL=1`: build for Apple silicon and Intel and merge them (needs
  `rustup target add x86_64-apple-darwin aarch64-apple-darwin`).

The icon artwork is `packaging/icon-source.png`. `python3 packaging/make_icon.py` (needs Pillow)
turns it into the rounded macOS icon `packaging/AppIcon.png` and `AppIcon-512.png`, which is
built into the program so the Dock shows it while the app runs.

## Project layout

| File | Purpose |
| --- | --- |
| `src/main.rs` | app state, actions, settings, start-up |
| `src/view.rs` | window layout: title bar, tabs, sidebars, note area, pickers |
| `src/md.rs` | Markdown parsing, highlighting and rendering |
| `src/complete.rs` | Markdown editor, `[[` completion, Format/Insert actions |
| `src/props.rs` | properties (front matter) parsing, writing and editor |
| `src/canvas.rs` | JSON Canvas board |
| `src/vaults.rs` | vault switcher and vault manager |
| `src/menu.rs` | menu bar |
| `src/icons.rs` | line icons drawn in code |
| `src/demo.rs` | sample vault for the screenshot check |
| `packaging/` | icon and macOS release script |

## License

[MIT](LICENSE)
