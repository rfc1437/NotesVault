# A web view on Linux — evaluation and plan

Today the Linux window has no web view: the [web viewer](docs/features/web-viewer.md) hands
pages to the browser, an HTML file is shown as source, and the agent's web tools of
[WEBSCRAPEPLAN.md](WEBSCRAPEPLAN.md) have nothing to run on. This plan says why, what the
options are, and how to add one **without making the window heavier or slower**.

**Target: Omarchy (Arch, Hyprland) on Wayland.** That is the main system the app is used
on. Wayland is not a case to fall back from: a way that works on X11 only is no way. X11
must keep working as it does now, and gets what Wayland gets where that costs nothing.

Written for whoever implements it. [AGENTS.md](AGENTS.md) holds for all of it.

**Not run yet.** Everything below is from reading the code, `wry` and what is known of the
programs; nothing was built or measured. Step 0 measures, on Omarchy. Where a point is not
known for sure it says so and step 0 has a line for it.

**What is sure and what is not.** The agent's web tools on Linux (steps 1–2) are a small,
sure piece of work. A page *in a tab* (step 4) is a small remote desktop inside the app: it
is built only if step 0 passes the bars of §3, and its first version is narrower than the
tabs of Windows and macOS. If it fails, web tabs on Linux stay as they are today.

## 1. Where we stand

- The window is eframe on winit. A release is a `tar.gz` of three programs
  (`packaging/release-linux.sh`) that need few system libraries: ALSA, Wayland, xkbcommon,
  fontconfig, the GPU's. **No GTK.**
- `wry` is a dependency on macOS and Windows only (`Cargo.toml`). On Linux `wry` is
  WebKitGTK 4.1 on GTK 3, in the process of the app. Its own documentation: a child view
  inside a foreign window (what `sync_webviews` uses) is **X11 only**; on Wayland the view
  must sit in a GTK window, which a winit window is not.
- Wayland has no protocol by which one client places another's surface inside its own
  window. So on Wayland **no engine of another program can be put into a tab as a native
  view**. A page in a tab can only be *drawn by the app itself* from pictures an engine
  renders unseen (§3).
- **What an Omarchy install has differs from one to the next.** The machine this was
  checked on (2026-12-16, Hyprland on Wayland): no `chromium`, but `google-chrome-stable`
  159; `gtk3`, `gtk4`; and `webkit2gtk-4.1` (159 MiB) only because another app (`aether`)
  pulled it in. `wpewebkit` (154 MiB) is not there. So: **no one browser name and no web
  engine library can be counted on**; a Chromium-family browser of some name is the likely
  case, and its absence must cost the feature and nothing more.
- Neither this plan nor WEBSCRAPEPLAN is implemented: there is no `notes_core::web` and no
  `src/webscrape.rs` yet. How the two fit together is in §8.

## 2. Options

| | Option | Wayland | Cost to the window | Cost to the user | Verdict |
| --- | --- | --- | --- | --- | --- |
| A | `wry` in the process, as on Windows | no | GTK 3 and WebKitGTK linked into `notes-vault`: it would not start without them; their load at every start | up to 159 MiB | **No** |
| B | **A Chromium-family browser that is installed**, started unseen and driven over its DevTools protocol (CDP) | yes | none: no library, no new program of ours | none where one is installed | **Yes** |
| C | A helper program of ours holding WebKitGTK (as `notes-vault-script` holds Monty) | yes, unseen | none | up to 159 MiB, plus a fourth binary; GTK 3 is in maintenance | Only if B fails step 0. It solves nothing of §3: the page is still pictures and forwarded input |
| D | The same with WPE WebKit (made for drawing into buffers) | yes | none | 154 MiB; no Rust bindings to count on | No |
| E | Chromium Embedded (CEF), shipped with the app | yes | none in a helper | 150 MB and more in the release | No |
| F | Servo | — | large, no stable embedding API | — | No |
| G | Plain HTTP fetch, HTML → Markdown in Rust | n/a | none | none | Scraping only, no scripts, no pictures. Not planned; possible later on the same `web::Host` where no browser is found |

**B is the way.** Why it fits "lean and fast":

- `notes-vault` gains no library at run time and `Cargo.lock` gains no crate. The client is
  our own code: start the browser, write and read JSON messages on two pipes (`serde_json`,
  which is there). What it does need: `libc` as a direct dependency of the new crate (it is
  in the lock file, `notes-tui` uses it) and a few lines of `unsafe` (`pre_exec`), because
  `std::process::Command` cannot hand a child the file descriptors 3 and 4.
- The pipe, not a debugging port: no websocket code, and no port on `localhost` that any
  other program of the machine could drive the browser through.
- Nothing runs until a page is wanted; the browser process ends after 10 idle minutes and
  with the app. Its memory and its crashes are its own.
- It needs no display at all, so the **terminal over SSH** can have the agent's web tools
  too (the browser is then the one of the machine the terminal runs on).
- The same protocol calls serve everything: `Page.navigate`, `Page.loadEventFired`,
  `Runtime.evaluate` (the extractor), `Page.captureScreenshot` (the very call the Windows
  side of WEBSCRAPEPLAN uses), `Page.startScreencast` and `Input.dispatch…Event` (§3).

Its price: it depends on a Chromium-family browser being installed. Looked for in this
order: a path set in the settings, then on `PATH`: `chromium`, `chromium-browser`,
`google-chrome-stable`, `google-chrome`, `brave`, `brave-browser`, `microsoft-edge-stable`,
`vivaldi-stable`, `vivaldi`. None found: the feature says so in a line and the app is as
today. Not supported, and said so in the docs: a browser from Flatpak or Snap (its launcher
does not pass the two pipes on), and Firefox (another protocol, WebDriver BiDi).

## 3. A page in a tab on Wayland

The only way is a **screencast**: the unseen browser sends a picture whenever the page
changes (`Page.startScreencast`, each frame answered with `Page.screencastFrameAck`); the
window draws it as a texture in the tab and sends pointer, wheel, key and text events back
(`Input.dispatchMouseEvent`, `…KeyEvent`, `Input.insertText`).

What it gives beyond Windows and macOS: the page is drawn *by egui*, so menus and dialogs
lie over it and it works in a tab moved to its own window.

What it costs — each of these is work of ours, none comes with the protocol:

| Point | State |
| --- | --- |
| Delay: a frame is encoded (JPEG), sent as base64 in JSON, decoded, uploaded as a texture | To measure. At scale 2 a tab is some 5 megapixels a frame |
| Sharpness: JPEG frames blur text | Plan: JPEG while the page moves, one PNG (`Page.captureScreenshot`) once it stands still for 150 ms |
| Rendering speed: an unseen Chromium often draws without the GPU | To measure, with and without `--enable-gpu` / `--use-angle=vulkan` |
| Keys: egui's key names → DOM `key`, `code` and key code | A table of ours; text goes through `Input.insertText` |
| Cursor shape | The protocol reports none. Asked for with `Runtime.evaluate` at the pointer's place, at most 10 times a second |
| `<select>` lists | Believed not to be in the frames of an unseen browser (step 0 checks). If so: the list is read with a script and shown as an egui menu |
| Context menu | The page's own is not shown. An egui menu of ours: Copy, Copy link, Open in browser, Back, Reload |
| `alert`, `confirm`, `prompt`, "leave this page?" | The page **stands still** until `Page.handleJavaScriptDialog` answers. Shown as dialogs of the app |
| Clipboard | Copy: the selection is read by script and put on the app's clipboard. Paste: `Input.insertText` |
| IME, dead keys | Composed text arrives finished through `Input.insertText`; the composition itself is not shown in the page |

**First version, if built** — said in the docs as its limits: no file upload and no
download (refused, with a line); permission prompts (camera, place, notifications) denied;
no picture-in-picture, no full screen; sound plays; video plays as fast as the frames come
and is not promised to be smooth; no browser extensions.

**The bars of step 0.3.** S is built only if, on the Omarchy machine, at the size of a tab
of half a 4K screen at scale 2: from wheel to picture at most 50 ms in the middle and no
more than 100 ms at worst on a heavy page; text at rest as sharp as in the browser; typing
into a form shows each letter within 50 ms. Not passed: **no web tabs on Linux**, the docs
keep saying so, and §7 says what was measured.

Dropped from the earlier draft: a window of the browser beside the app (`chromium
--app=<url>`). It gives hardly more than "the page opens in your browser" gives today, and
less in one way (none of the user's sign-ins).

## 4. The parts

### 4.1 A crate of its own: `crates/notes-web`

The terminal must use it, so nothing of it may live in `src/`. It holds what both frontends
and all systems share, and the Linux browser:

- What WEBSCRAPEPLAN §5.2 and §5.3 describe: the **`Browser`** trait (`load`, `eval`,
  `shoot`, `poll`), the host with the **state machine** of a request, and **`extract.js`**.
  The `wry` browsers of Windows and macOS are in `src/` and implement the trait.
- **`cdp`** (`cfg(target_os = "linux")`) — find the browser; start it; the pipe protocol
  (JSON messages ending with a NUL byte; the child reads from its descriptor 3 and writes
  to 4); sessions (`Target.createTarget`, `Target.attachToTarget` with `flatten`, the
  `sessionId` on every message). One thread starts the browser and reads from it for as
  long as it lives, and wakes the frontend as the script runner does (`wake: fn()`).
  Nothing waits for the browser on the app's thread.
- **`Browser` over CDP.**

Depends on `notes-core`, `serde_json`, and on unix `libc`. No other crate.

### 4.2 Starting and ending the browser

```
<browser> --headless=new --remote-debugging-pipe --user-data-dir=<dir>
          --no-first-run --no-default-browser-check --disable-background-networking
          --disable-component-update --disable-sync --disable-default-apps --disable-extensions
```

- The switches in the second and third line are there for privacy: a browser started on an
  empty profile otherwise asks its maker's servers for updates and settings by itself. The
  sandbox stays on (never `--no-sandbox`).
- **Ending.** The browser quits by itself when the pipe closes, which the kernel does when
  the app ends in any way: that is the main way. `PR_SET_PDEATHSIG` is set as well; it
  fires when the *thread* that started the child ends, so the reader thread starts it and
  lives as long as the browser. A profile folder left behind is cleared at the next start.
- **Profile.** `<dir>` is a temp folder of the app, deleted at the end. Every request of
  the agent runs in a browser context of its own (`Target.createBrowserContext`, disposed
  after the request): none of the user's sign-ins, nothing kept — what `with_incognito` is
  on the other systems. If web tabs are built (step 4), `<dir>` becomes a kept folder in
  the app's data folder so that sign-ins of the tabs last as they do on the other systems;
  the agent's contexts stay apart from it.

### 4.3 Rules of a page of the agent

- `Fetch.enable` for all requests: each address through `allowed_url`, the others failed
  (`Fetch.failRequest`); this covers redirects and what the page itself asks for. If step 0
  finds a page slowed by it, documents and redirects only, as on the other systems.
- Downloads denied (`Browser.setDownloadBehavior`); new windows closed as they open
  (`Target.setDiscoverTargets`); every JavaScript dialog dismissed at once
  (`Page.javascriptDialogOpening` → `Page.handleJavaScriptDialog`), else the page hangs
  until the time limit.
- Screenshots: `Page.captureScreenshot`; `Full` as the Windows side does it
  (`captureBeyondViewport`, the clip from `Page.getLayoutMetrics`, height capped).

### 4.4 Web tabs (only after step 0.3 passed)

The Linux arm of `sync_webviews` in `src/panes.rs`: one page target per web tab,
`Emulation.setDeviceMetricsOverride` to the tab's size and scale, frames decoded on a
thread (`image`, which is there) into an egui texture, input forwarded only while the tab
has the pointer or the focus, and the points of the table in §3. `PAGES` becomes a function:
true where a browser was found.

### 4.5 HTML files of the vault (with 4.4)

`html_view` shows a file with scripts off and with the files of the vault only. Not
`file://`: whether requests for files can be held back is not sure, and the policy header
would be lost. Instead as today's `nvfile:` scheme works: the tab is sent to a made-up
`https` address that is never asked of the network, and **every** request of that target is
answered by the app (`Fetch.fulfillRequest`) with what `page_file` gives and the
`Content-Security-Policy` of `PAGE_POLICY`, or with 404; `Emulation.setScriptExecutionDisabled`
on top. `page_file` and `PAGE_POLICY` move from `src/panes.rs` into `notes-core` so that
both ways use one copy (`PAGE_POLICY` gains the made-up origin beside `nvfile:`).

### 4.6 Settings, packaging

- **Browser for web pages** (a path; empty: found by itself), on Linux, in the window and
  in the terminal. Beside it the line that says which browser was found, or that none was.
- Nothing new to ship. `install.sh` says in a line when no browser is found.

## 5. Steps

Each: implement, tests of what changed, clippy gate, one commit on `main`.

0. **Spikes on Omarchy**, thrown away; answers into §7.
   1. Unseen browser over the pipe, started as in §4.2 (also: does this version still take
      `--headless=new`): cold start to a loaded page (aim: under a second on a warm disk),
      its memory, that it is gone when the app is killed with `SIGKILL`, and what it sends
      to the network by itself with the switches of §4.2.
   2. Extractor result and `Page.captureScreenshot` on a client-rendered page; `Fetch` on
      all requests against a heavy page (the cost); a page that calls `alert` at once.
   3. The screencast against the bars of §3, with and without the GPU switches; a
      `<select>`; a video. **Decides whether step 4 exists.**
   4. A vault's HTML file answered through `Fetch.fulfillRequest` from a made-up origin:
      pictures and styles of the vault come, nothing else does, no script runs.
1. **The agent's tools in the window**, text only (pictures: WEBSCRAPEPLAN step 4). Needs
   WEBSCRAPEPLAN steps 1–2 (core, agent) and comes *before* its step 3, as the first real
   browser: here load, script and screenshot are plain protocol calls and need none of the
   proofs Windows and macOS need. `notes-web`
   with the trait, the state machine, `extract.js`, `cdp`, the browser over it; the setting;
   the line when none is found. Tests in the default run: the state machine on a fake
   `Browser`; the pipe protocol and the client against a fake browser (a test program that
   answers from a script, also: it dies mid-answer, it never answers); the real browser in
   ignored tests.
2. **Terminal**: `notes-vault-tui` installs the same host, pumped from its loop; its
   settings row for the browser. The gap in TUIGAP.md shrinks to "no pictures shown".
3. **Docs**: `agent.md`, `web-viewer.md` (which browsers are found, the setting, what is
   not supported), README, TUIGAP.md, PRIVACY.md (a browser of the system is started
   unseen on an empty profile, with its own calls home switched off; pages the agent opens
   are loaded by it).
4. **Web tabs and HTML files** (§4.4, §4.5) — only if 0.3 passed. In this order, a commit
   each: frames and pointer; keys and text; dialogs, `<select>`, context menu, clipboard,
   cursor; the kept profile; HTML files; `web-viewer.md` with the table of systems and the
   limits of §3, README with a new screenshot.

Steps 1–3 are the plan that is sure. Rough size: step 1 some 800 lines with its tests,
step 2 small. Step 4 is several times step 1 and is the one that may not happen.

## 6. What keeps it lean — checks for every step

- `ldd notes-vault` and `ldd notes-vault-tui` list the same libraries as before: assert it
  in `release-linux.sh`. `Cargo.lock` gains no crate for this.
- No browser process exists until a page is asked for; none after 10 idle minutes; none
  left behind when the app ends or is killed.
- The window never waits for the browser on its own thread.
- A missing, old, hanging or crashing browser costs the feature, never the app: every call
  has a time limit, and a browser that died is started anew at the next request.
- With tabs: no frame is asked for while no web tab is shown; a tab that is not shown stops
  its screencast; frames are decoded off the app's thread.

## 7. Left open

(Filled in by step 0: the measurements, whether step 4 exists, `Fetch` on all requests or
on documents only.)

- If B fails step 0.1 or 0.2: option C, a helper `notes-vault-web` on WebKitGTK, spoken to
  in JSON lines as the script runner is. For the agent's tools only.
- X11: all of this works there unchanged, so nothing is written for X11 alone.

## 8. How it sits with WEBSCRAPEPLAN.md

That plan holds the shared parts and says where this one comes in: the core and the agent
(its steps 1–2) first, then steps 1–2 of this plan, which make `crates/notes-web` (its
§5.2) and the first real browser, then its `wry` browsers for Windows and macOS (its step
3) and the screenshots (its step 4).
