# A web view on Linux — evaluation and plan

Today the Linux window has no web view: the [web viewer](docs/features/web-viewer.md) hands
pages to the browser, an HTML file is shown as source, and the agent's web tools of
[WEBSCRAPEPLAN.md](WEBSCRAPEPLAN.md) have nothing to run on. This plan says why, what the
options are, and how to add one **without making the window heavier or slower**.

**Target: Omarchy (Arch, Hyprland) on Wayland.** That is the main system the app is used
on. Wayland is not a case to fall back from: a way that works on X11 only is no way. X11
must keep working as it does now, and gets what Wayland gets where that costs nothing.

Written for whoever implements it. [AGENTS.md](AGENTS.md) holds for all of it.

**Not run yet.** Everything below is from reading the code, `wry` 0.57.4 and what is known
of the programs; nothing was built or measured. Step 0 measures, on Omarchy.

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
- What an Omarchy install has (looked up in one, 2026-12): `chromium` 152, `gtk3`, `gtk4`,
  `hyprland`. **No WebKitGTK and no WPE WebKit**: `webkit2gtk-4.1` would be 137 MiB to
  install, `wpewebkit` 145 MiB.

## 2. Options

| | Option | Wayland | Cost to the window | Cost to the user | Verdict |
| --- | --- | --- | --- | --- | --- |
| A | `wry` in the process, as on Windows | no | GTK 3 and WebKitGTK linked into `notes-vault`: it would not start without them; their load at every start | 137 MiB | **No** |
| B | **The Chromium that is installed**, started unseen and driven over its DevTools protocol (CDP) | yes | none: no library, no new program of ours | none on Omarchy (Chromium is there) | **Yes, first** |
| C | A helper program of ours holding WebKitGTK (as `notes-vault-script` holds Monty) | yes, unseen | none | 137 MiB, plus a fourth binary | Fallback if B fails in step 0, or for systems without a Chromium |
| D | The same with WPE WebKit (made for drawing into buffers) | yes | none | 145 MiB; no Rust bindings to count on | Only if C's rendering is the weak part |
| E | Chromium Embedded (CEF), shipped with the app | yes | none in a helper | 150 MB and more in the release | No |
| F | Servo | — | large, no stable embedding API | — | No |
| G | Plain HTTP fetch, HTML → Markdown in Rust | n/a | none | none | Scraping only, no scripts, no pictures. Last resort where no browser is found |

**B is the way.** Why it fits "lean and fast":

- `notes-vault` gains no dependency at build or run time. The client is a few hundred lines
  of our own: start `chromium --headless=new --remote-debugging-pipe --user-data-dir=<temp>`,
  write and read JSON messages on two pipes (`serde_json`, which is there). No new crate.
- Nothing runs until a page is wanted; the browser process ends after 10 idle minutes and
  with the app. Its memory and its crashes are its own.
- The profile is a temp folder of the app, deleted at the end: none of the user's sign-ins,
  cookies or history, and nothing kept (what `with_incognito` is on the other systems).
- It needs no display at all, so the **terminal over SSH** can have the agent's web tools
  too.
- The same protocol calls serve everything: `Page.navigate`, `Page.loadEventFired`,
  `Runtime.evaluate` (the extractor), `Page.captureScreenshot` (the very call the Windows
  side of WEBSCRAPEPLAN uses), `Page.startScreencast` and `Input.dispatch…Event` (§3).

Its price: it depends on a Chromium-family browser being installed. Looked for in this
order: a path set in the settings, then `chromium`, `chromium-browser`, `google-chrome-stable`,
`brave`, `microsoft-edge-stable`, `vivaldi` on `PATH`. None found: the feature says so in a
line and the app is as today. (Firefox speaks another protocol, WebDriver BiDi: not planned.)

## 3. How a page gets into a tab on Wayland

| | Way | Notes |
| --- | --- | --- |
| S | **Screencast**: the unseen browser sends a picture whenever the page changes (`Page.startScreencast`); the window draws it as a texture in the tab and sends pointer, wheel, key and text events back (`Input.dispatchMouseEvent`, `…KeyEvent`, `Input.insertText`) | The page is drawn *by egui*: menus and dialogs lie over it and it works in a tab moved to its own window — better than Windows and macOS today, where the page is hidden while a dialog is open. To prove: delay and sharpness while scrolling (frames come as JPEG or PNG), scale 2, `<select>` and context menus, IME, clipboard, cursor shape, video |
| W | **Own window**: `chromium --app=<url>` with the temp profile, beside the app | Trivial. On Hyprland a second window tiles next to the app, which is close to what a tab beside a note gives. Not restored with the tabs, no page over a note. A cheap stopgap if S is not good enough |

Proposed: the agent's tools first (they need no screen), then **S** for tabs if step 0 says
it feels right, else **W**.

## 4. The parts

- **`crates/notes-core/src/web/cdp.rs`** (or a small crate `notes-web` if the core should
  not start processes; the script runner's start lives in `notes-script`, so a crate of its
  own is the closer fit): find the browser, start it, the pipe protocol (messages end with a
  NUL byte; file descriptors 3 and 4 of the child), one thread that reads, a channel the
  frame takes from. Nothing waits for the browser on the app's thread.
- **`Browser` over CDP**: the trait of WEBSCRAPEPLAN §5.2 (`load`, `eval`, `shoot`, `poll`)
  gets this implementation; the state machine, `extract.js`, the address rules and the
  asking stay shared with Windows and macOS. Navigation rules: `Fetch.enable` or
  `Page.setDownloadBehavior: deny`, new windows refused (`Target.setDiscoverTargets`, close
  what opens), every request's address through `allowed_url`.
- **Tabs (S)**: the Linux arm of `sync_webviews` in `src/panes.rs`: one page target per web
  tab, `Emulation.setDeviceMetricsOverride` to the tab's size and scale, frames into an
  egui texture (decode with the `image` crate, which is there), input forwarded only while
  the tab has the pointer or the focus. `PAGES` is true where a browser was found.
- **HTML files of the vault** (`html_view`: scripts off, files of the vault only): load the
  `file://` path with `Emulation.setScriptExecutionDisabled` and requests intercepted
  (`Fetch`) to hold them to the vault by the rules of `page_file`. Move `page_file` and
  `PAGE_POLICY` from `src/panes.rs` into `notes-core` so both systems use one copy.
- **Settings**: **Browser for web pages** (a path; empty: found by itself), shown on Linux.
- **Packaging**: nothing new to ship. `install.sh` says in a line when no browser is found.

## 5. Steps

0. **Spikes on Omarchy**, thrown away; answers into §7.
   1. Unseen Chromium over the pipe: cold start to a loaded page (aim: under a second on a
      warm disk), its memory, that it ends with the app also when the app is killed.
   2. Extractor result and `Page.captureScreenshot` on a client-rendered page.
   3. S: delay and sharpness while scrolling a heavy page at the tab's size and at scale 2;
      typing in a form; a `<select>`; a context menu; a video; copy and paste. Decide S or W.
   4. Whether a default Omarchy has `chromium` on `PATH` (the install looked at did).
1. **The agent's tools**: the CDP client, `Browser` over it, the browser setting, the line
   when none is found. With WEBSCRAPEPLAN steps 1–3 done this gives the Linux window
   `web_search` and `web_fetch` with screenshots. Tests in the default run: the protocol and
   the client against a fake browser (a test program that answers from a script); the real
   browser in ignored tests.
2. **Terminal**: `notes-vault-tui` installs the same host; the gap in TUIGAP.md shrinks to
   "no pictures shown".
3. **Web tabs** by what step 0 decided (S, or W), and HTML files.
4. **Docs**: `web-viewer.md` (the table of systems, which browsers are found, the setting),
   `agent.md`, README, TUIGAP.md, PRIVACY.md (a browser of the system is started with an
   empty profile; nothing else changes in kind).

Step 1 is worth doing on its own. Step 3 is the open-ended one.

## 6. What keeps it lean — checks for every step

- `ldd notes-vault` and `ldd notes-vault-tui` list the same libraries as before: assert it
  in `release-linux.sh`. `Cargo.lock` gains no crate for this.
- No browser process exists until a page is asked for; none after 10 idle minutes; none
  left behind when the app ends or crashes (`PR_SET_PDEATHSIG`, and the temp profile
  cleared at the next start).
- The window never waits for the browser on its own thread.
- A missing or crashing browser costs the feature, never the app.
- With S: no frame is asked for while no web tab is shown; a tab that is not shown stops
  its screencast.

## 7. Left open

(Filled in by step 0: the measurements, and S or W.)

- If B fails step 0: option C, a helper `notes-vault-web` on WebKitGTK rendering into a
  `GtkOffscreenWindow`, spoken to in JSON lines as the script runner is. It keeps the window
  as lean but asks the user to install 137 MiB, and GTK 3 is in maintenance.
- X11: B and S work there unchanged, so nothing is written for X11 alone.
