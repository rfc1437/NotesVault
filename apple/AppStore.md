# App Store Connect: what goes into the record

The texts and choices for the app's record, kept here so they can be pasted and reviewed.
Screenshots are taken by `apple/sim.bash` in the sizes the store takes:

```
IPHONE_SIM="iPhone 17 Pro Max" IPAD_SIM="iPad Pro 13-inch (M5)" \
TEST_RUNNER_NOTESVAULT_SHOTS="$PWD/apple/build/store" TEST_RUNNER_NOTESVAULT_SHOTS_WHOLE=1 \
apple/sim.bash
```

(1320 × 2868 for the 6.9" iPhone, 2064 × 2752 for the 13" iPad; landscape ones the other
way round.)

## The record

| Field | Value |
| --- | --- |
| Platform | iOS |
| Name | Notes Vault: Markdown Notes ("Notes Vault" and "NotesVault" were taken) |
| Apple ID | 6846827845 |
| Primary language | English (U.S.) |
| Bundle ID | `de.rfc1437.notesvault` |
| SKU | `notesvault` |
| User access | Full access |

## App information

| Field | Value |
| --- | --- |
| Subtitle | Plain files, links and git |
| Category | Productivity |
| Secondary category | Utilities |
| Content rights | Does not contain third-party content |
| Age rating | 4+ (every question "none"; no web access without limits: links open in the system's browser) |
| License agreement | Apple's standard |
| Price | Free |

## Privacy

Data collection: **none**. The app has no account, no analytics, no advertising and no
server of its own. Notes stay in the app's Documents folder. The only network traffic is
git to a remote the user enters (clone, fetch, pull, push over https), with a sign-in the
user enters, kept in the Keychain of the device.

The privacy policy is `PRIVACY.md`:
<https://git.rfc1437.de/hugo/NotesVault/src/branch/main/PRIVACY.md>.

Export compliance: the app uses only the encryption of the system (https through
SecureTransport, the Keychain): exempt; `ITSAppUsesNonExemptEncryption` is `false` in the
Info.plist.

## Version 0.4.2

**Promotional text** (170)

Your notes as plain Markdown files, on your device. Links, tags, search, a graph, bases,
canvases and git, with no account and no cloud.

**Description** (4000)

Notes Vault is a fast, local-first notes app for Markdown.

Your notes are plain .md files in a folder: the vault. Notes Vault reads and writes those
files directly. There is no database, no account and no cloud, so your notes stay readable
with any text editor, and a vault made by Obsidian opens as it is. Vaults live in the Files
app, so you can copy them in and out.

Notes link to each other with [[wiki links]], so the vault grows into a personal knowledge
base that you can browse, search and see as a graph.

WRITING
• Live Preview: the note as it is drawn; the block you tap turns into its Markdown.
• Source mode with syntax marks, and a reading view.
• Headings, lists, tasks, quotes, callouts, code, tables, footnotes, math and Mermaid
  flowcharts.
• Completion for [[links]], #tags and /slash commands; lists that continue by themselves.
• Format and Insert commands above the keyboard, undo and redo, find and replace.
• Properties of a note, edited above the text.
• What you type is saved by itself.

FINDING
• Search over all files, opening a note at the line found.
• Quick switcher and a command palette with every command.
• Backlinks, unlinked mentions, outgoing links, outline and tags beside the note.
• The graph of the vault.
• Bookmarks, tabs, back and forward.

MORE THAN NOTES
• Bases: your notes as a table, cards, a list, a board or a map, with filters, sorting
  and grouping, and cells you edit in place.
• Canvas: cards for text, notes and links on a board, with arrows and groups, in the
  JSON Canvas format.
• Pictures, SVG, PDF, sound, text and data files open in tabs; photos and files are
  added as attachments by the rules of the vault.
• Templates, daily notes, file recovery from snapshots.

GIT
• Init, commit, history and diffs for a vault.
• Clone, fetch, pull and push over https, with merge and conflicts.
• Sign-ins are kept in the Keychain.

IPAD
• The file tree and the inspector beside the note.
• The keys of the desktop app with a keyboard attached.
• Side-by-side diffs.

Notes Vault is also a desktop app for macOS, Windows and Linux and a terminal app, all
over the same core and the same files. It is open source under the MIT license.

**Keywords** (100)

markdown,notes,wiki,vault,git,zettelkasten,knowledge,canvas,backlinks,plain text,local,journal

**What's New**

The first version for iPhone and iPad.

**Support URL**: <https://git.rfc1437.de/hugo/NotesVault/issues>

**Marketing URL**: <https://git.rfc1437.de/hugo/NotesVault>

**Copyright**

2026 Chili Palmer

## Screenshots

iPhone 6.9" (in this order): `ios-iphone-live`, `ios-iphone-files`, `ios-iphone-search`,
`ios-iphone-base`, `ios-iphone-canvas`, `ios-iphone-graph`, `ios-iphone-git`,
`ios-iphone-palette`.

iPad 13": `ios-ipad-main`, `ios-ipad-live`, `ios-ipad-inspector`, `ios-ipad-base`,
`ios-ipad-canvas`, `ios-ipad-graph`, `ios-ipad-diff`, `ios-ipad-search`. One set must be
all portrait or all landscape; take the landscape ones and leave the portrait ones out, or
the other way round.

## TestFlight

**Beta app description**

Notes Vault keeps your notes as plain Markdown files in a folder on the device, with wiki
links, search, a graph, bases, canvases and git. This is the first build for iPhone and
iPad; it has been tested in the simulator only.

**What to test**

- Make a vault, write notes in Live Preview and Source mode with the software keyboard,
  link them, search.
- Leave the app while writing and come back: nothing typed may be lost.
- Copy a vault from Obsidian into the app's folder in Files and open it.
- Clone a repository over https, commit, pull and push.
- Add a photo and a file as attachments; open a PDF and a picture.
- A base and a canvas: edit, undo.
- On iPad: a keyboard, a pointer, Split View, Pencil on a canvas.
- VoiceOver and large text.

**Feedback e-mail / contact**: to be entered by the owner.

**Review notes (for a public test group)**

No sign-in is needed. Tap "Create vault" to start; everything works without a network. Git
is optional and talks only to a remote the tester enters.
