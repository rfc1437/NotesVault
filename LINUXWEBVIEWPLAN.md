# The web on Linux — evaluation and plan

Before this plan the Linux window had no web view: the [web viewer](docs/features/web-viewer.md)
hands pages to the browser, an HTML file is shown as source, and the agent's web tools of
[WEBSCRAPEPLAN.md](WEBSCRAPEPLAN.md) had nothing to run on (they run on Ladybird or Obscura
now). This plan says what Linux gets
and how, **without making the window heavier or slower**.

**Target: Omarchy (Arch, Hyprland) on Wayland.** That is the main system the app is used
on. Wayland is not a case to fall back from. X11 gets the same, nothing is written for it
alone.

Written for whoever implements it. [AGENTS.md](AGENTS.md) holds for all of it.

**Decided, after the spikes of step 0 (run 2026-12-16, results in §7):**

- **The agent's web tools on Linux run on [Ladybird](https://ladybird.org), started unseen
  and driven through its own WebDriver program.** In the window and in the terminal.
- **A small helper program of ours, `notes-vault-web`, stands between the app and
  Ladybird** (§4.2): it makes the calls and ends Ladybird, also when the app is killed.
- **Ladybird is optional.** The user installs it to have the tools; without it the app is
  as today and says in one line what is missing. The README says so.
- **No web pages in a tab on Linux, and no rendered HTML files.** Neither Ladybird nor an
  unseen Chrome can feed a tab well enough (§3). Both stay as they are today.
- Chrome/Chromium over its DevTools protocol was measured too and works, but is the worse
  choice for this (§2). It is not built. The `Browser` trait leaves room for it.

**Where the work stands:** every step of §5 is done and committed, and so is the rest of
WEBSCRAPEPLAN — the agent's web tools work on Ladybird or Obscura in the window and the
terminal, with pictures of pages for a model that reads them, and the docs say so (macOS
works in the window; Windows is written, never built). Never verified here: a live model
request through the real app (the window with a real request, the terminal with pictures
or Obscura were not driven end to end), and the AUR binary of Obscura (only a build from its
sources was tried). What was declined, accepted as a limit, and is open for the user to
decide is in WEBSCRAPEPLAN §0, "The finished state". The whole row with
its commits, what to know before going on, and how the steps are reviewed and committed,
is in [WEBSCRAPEPLAN.md §0](WEBSCRAPEPLAN.md). The notes under each done step of §5 say
what was found and decided while it was built; §4 is the design as it was planned, and
where a step's note differs, the note holds.

## 1. Where we stood (before the work)

(The state the plan started from. Since then the release holds four programs, the helper
`notes-vault-web` among them; the work's state is in WEBSCRAPEPLAN §0.)

- The window is eframe on winit. A release is a `tar.gz` of three programs
  (`packaging/release-linux.sh`) that need few system libraries. **No GTK.**
- `wry` is a dependency on macOS and Windows only. On Linux it would be WebKitGTK on GTK 3
  in the process of the app, and its child view inside a foreign window is X11 only.
- Wayland has no protocol by which one client places another's surface inside its own
  window. A page in a tab could only be *drawn by the app* from pictures an engine renders
  unseen.
- The machine of the spikes (Omarchy, Hyprland on Wayland, screen 2560×1600 at scale 2,
  Apple M1, 8 cores): `ladybird-bin` 2026.50.0 from Omarchy's own package repository
  (286 MiB, marked alpha), `google-chrome-stable` 159, no `chromium`.
- How this plan and WEBSCRAPEPLAN fit is in §8; how far both are built, in WEBSCRAPEPLAN §0.

## 2. Why Ladybird, and not Chrome

Both were driven unseen through the same work: load a page, run a script in it, take a
picture. All numbers are from §7.

| | Ladybird 2026.50 (WebDriver) | Chrome 159 (DevTools protocol over a pipe) |
| --- | --- | --- |
| Search engines, as the browser is | **DuckDuckGo, Brave, Startpage, Bing, Wikipedia give results**; Google a bot wall | **DuckDuckGo, Brave, Startpage and Google refuse it** ("bots…", captcha, access denied), Bing gives no text; only Wikipedia works. It names itself `HeadlessChrome` |
| Other sites (12 tried) | 10 give their text; `nytimes.com` empty, `stackoverflow.com` stuck in Cloudflare's check | 9 give their text; the same two fail, and Reddit asks to "prove your humanity" |
| Start | browser up in 45–80 ms | protocol up in 100 ms |
| Memory with a page | 415–970 MiB | 430–715 MiB |
| Memory between requests | **7 MiB** once the session is ended (and nothing once the driver is ended too) | 270–290 MiB while the browser runs; nothing if it is ended each time |
| Calls home by itself | **none** (40 s idle: not one name looked up) | Google at every start (`www.google.com`, `accounts.google.com`, `www.gstatic.com`), with every switch tried; 11 instead of 30 requests in 75 s is the best reached |
| Extra baggage at start | none | three extensions of its own and a Google new-tab page unless switched off; the user's `chrome-flags.conf` is read |
| `alert` and the like | dismissed by itself | the page stands still until the app answers |
| Client of ours | HTTP with JSON to `127.0.0.1`: `ureq` and `serde_json`, which the build has | two pipes on the child's descriptors 3 and 4: `libc` and `unsafe` (`pre_exec`) |
| Holding a page to the address rules | **Not possible**: no way to see or stop a request (§4.4) | Possible: every request can be checked and refused |
| Ends with a killed app | **No**, not by itself: the helper of §4.2 does it (`libc`, two `unsafe` calls) | Yes, within 1.5 s (its pipe closes) |
| Availability | few systems have it; Omarchy's repository does. Alpha | most systems have some Chromium |

Ladybird wins where it counts for this feature: **web search works**, it is simpler to
drive, it is quiet and it costs nothing at rest. Its two weak points are handled in §4.2
and §4.4. That it is an alpha means the feature can break with a new version of it: the
app checks at start and a failure costs the feature, never the app (§6).

Not taken, as before: `wry`/WebKitGTK in the process (GTK into the window, X11 only), a
helper of ours on WebKitGTK or WPE (150 MiB of libraries, a fourth binary), CEF (150 MB in
the release), Servo (no stable embedding), a plain HTTP fetch (no scripts, no pictures;
possible later on the same `web::Host`).

## 3. Web tabs: not on Linux

A tab would have to be drawn from pictures of the unseen browser, with pointer and keys
sent back. The bars were: from wheel to picture at most 50 ms in the middle and 100 ms at
worst on a heavy page, at the real pixels of a tab; a typed letter shown within 50 ms.

- **Ladybird** has no stream of pictures. Asking for one screenshot after the other gives
  **2–4 pictures a second, 380–610 ms from wheel to picture**. No.
- **Chrome's screencast** sends pictures at half the pixels on a scale-2 screen. Forced to
  real pixels (`--force-device-scale-factor=2`) a text page passes (10–20 ms), a heavy page
  does not: **75–150 ms, 2–4 pictures a second**, a typed letter 55–65 ms, with the GPU
  and without. At half the pixels it passes (12–44 ms) but is blurred while it moves. A
  `<select>` list is not in the pictures at all.

So the web viewer and HTML files stay as they are on Linux, and `web-viewer.md` keeps
saying so. Worth another look when Ladybird offers pictures as a stream or can be embedded;
its `--headless=terminal` mode was not looked into.

(Proven on the way, should it be wanted later: a vault's HTML file can be shown by Chrome
from a made-up `https` address with every request answered by the app — pictures and
styles of the vault came, nothing of the web, nothing above the vault, no script ran.)

## 4. The parts

### 4.1 Two crates, as the scripts have them

- **`crates/notes-web`** (a library, all systems): what WEBSCRAPEPLAN §5.2 and §5.3
  describe — the `Browser` trait (`load`, `eval`, `shoot`, `poll`), the host with the state
  machine of a request, `extract.js` — and `proto`, the messages between the app and the
  helper. On Linux also the module **`ladybird`**: the `Browser` that starts the helper
  and speaks to it. Depends on `notes-core`, `serde_json`, `image`.
- **`crates/notes-web-runner`** (the program **`notes-vault-web`**, Linux only; a dependency
  of nothing, as `notes-script-runner` is): depends on `notes-web` for `proto`, on `ureq`,
  `serde_json` and `libc`. All are in the build; `Cargo.lock` gains no crate.

The app's side is what `notes-script/src/run.rs` does for a script: start the program from
the folder the app is in, a thread that reads its lines into a channel, `wake: fn()`.
Nothing waits on the app's thread, and neither the window nor the terminal links `ureq`
for this.

### 4.2 The helper `notes-vault-web`

Ladybird cannot run inside a process of ours (it ships no library); it is always its own
five programs. The helper is their keeper. **One helper for one request**: the `ladybird`
module starts it at `load` and ends it when the request is done or given up.

- **Lines.** JSON, a message a line, on its stdin and stdout (`proto`). In: `Start { driver,
  width, height }`, `Load { url }`, `Eval { script }`, `Shoot { whole }`, `End`. Out: one
  answer per message — `Loaded { url }` (the address the page ended at), `Value { json }`,
  `Shot { png }` (base64), `Failed { text }`. It holds no rules and no state machine: those
  stay in `notes-web`, shared with Windows and macOS.
- **Starting Ladybird.** At `Start` the helper makes itself the leader of a new session
  (`setsid`), then:

  ```
  ladybird-driver --headless --listen-address 127.0.0.1 --port <free> --profile-path <temp>/profile
  ```

  then `POST /session` (`unhandledPromptBehavior: dismiss`, page-load and script time
  limits) and `POST /window/rect`. Driver and browser are up in under 100 ms, which is why
  nothing is kept running between requests: no memory, no open port, no idle timer. The
  profile is a temp folder (`<runtime dir>/notes-vault/web-<pid of the helper>`), deleted
  at the end: none of the user's sign-ins, nothing kept.
- **Ending Ladybird.** At `End`, at a failure, and **when its stdin closes**: `DELETE
  /session/<id>`, then every process of its session is ended (`/proc/<pid>/stat` names the
  session; `SIGTERM`, after 500 ms `SIGKILL`), the folder deleted, and it exits. A thread
  of the helper does nothing but read stdin, so this happens also while a call to the
  driver waits. The kernel closes that pipe when the app ends in any way, killed too.
  Ladybird's programs do not end by themselves then, and a death signal reaches the
  driver only (§7); ending by session reached all five in the spike.
- **A time limit** of the state machine is kept by the app ending the helper: it closes
  the pipe, and kills the helper if it is not gone after a second.
- **A killed helper** (the one case left) leaves Ladybird behind. So at `Start` the helper
  first looks for `web-<pid>` folders whose helper lives no more, ends every `ladybird`
  process whose command line names such a folder, and deletes them. A folder of a helper
  that lives (the terminal beside the window) is left alone.
- **Found**: a path set in the settings, else `ladybird-driver` on `PATH`, else beside the
  program that `ladybird` on `PATH` leads to (Omarchy: `/usr/bin/ladybird` →
  `/opt/ladybird/bin/`, where `ladybird-driver` is). Done by `notes-web`, which hands the
  path to the helper; where there is none, or no `notes-vault-web` beside the app, the
  host is not installed.
- **`unsafe`**: two calls of `libc` in the helper (`setsid`, `kill`), each with its reason
  in a comment. None in the app.
- **The port** is open on `127.0.0.1` only, and only while a request runs. WebDriver has no
  password: another program of the same machine could drive that browser for those
  seconds. It holds nothing of the user. Said in the docs.

### 4.3 A request, in calls

What the helper does for each message: `Load` — `POST /url`, then `GET /url` (the address
after redirects). `Eval` — `POST /execute/sync` with the script as `return (…)()`; a result
of 1 MB came back in 66 ms. `Shoot` — `GET /screenshot` for the view,
`GET /element/<html>/screenshot` for the whole page (16 800 px high came in 190 ms; cut to
the height cap in `notes-web`, with `image`). **Changed in WEBSCRAPEPLAN step 4:** the
Ladybird of 2026-12 cuts the element's picture to the window (1280 × 800 came back for a
long page); the helper makes the window as tall as the page (at most `WHOLE_MAX`) for the
picture of the view, and gives it its size back after.

The waiting of 800 ms and the time limits are the state machine's (WEBSCRAPEPLAN §5.2); a
limit hit ends the helper and with it driver and browser.

### 4.4 The address rules, and what cannot be kept

- `allowed_url` on the address **before** it is loaded, and on the address the page **ended
  at**. Where that one is refused, the tool gives an error and **no text and no picture of
  the page reach the model**.
- **Not kept on Linux:** a redirect on the way, and what a page loads by itself, cannot be
  seen or stopped. Measured: a page of the web read `http://127.0.0.1:<port>/` with
  `fetch` (the local server allowed it) and an `<img>` reached it. Ladybird's proxy
  settings were tried as a fence (a PAC file, a proxy of ours) and do not work in this
  version. This is what any page can do in the user's own browser; the difference to
  Windows and macOS is the redirect. It is a stated limit (docs, PRIVACY.md), and the
  agent's asking rules stay the guard: every address the user did not give is asked for.
- Popups are blocked by Ladybird itself. What it does with a download was not tried: step 1.

### 4.5 Settings, packaging, docs

- **Ladybird for the web tools** (a path; empty: found by itself), on Linux, in the window
  and in the terminal, with a line that says where it was found or that it is missing and
  how to get it.
- **A fourth program in the Linux release**: `notes-vault-web` beside the other three
  (`BINS` in `packaging/release-linux.sh`, `packaging/install-linux.sh`,
  `packaging/linux/install.sh`). Small: no egui, no terminal code. `install.sh` says in a
  line when Ladybird is not found.
- **README**: the agent's web tools need Ladybird on Linux (Omarchy: the package
  `ladybird-bin`); without it everything else works.

## 5. Steps

Each: implement, tests of what changed, clippy gate, one commit on `main`.

0. **Spikes** — done, §7.
1. **The agent's tools in the window**, text only (pictures: WEBSCRAPEPLAN step 4). Needs
   WEBSCRAPEPLAN steps 1–2 (core, agent) and comes *before* its step 3, as the first real
   browser. A commit each:
   1. `notes-web`: the trait, the state machine, `extract.js`, `proto`. Tests: the state
      machine on a fake `Browser` (time limits, queue, failure texts, an address it ended
      at that is refused).
      **Done.** Decided there: `Start` names the driver and its program, and carries the
      script and the picture a request will ask for (`script`, `shot`), for a driver that
      does all in one go (Obscura, step 2a); `web::Request::local` marks a search with the
      user's own engine, which may start and end on its host (`allowed_start`,
      `allowed_end`); a browser is dropped after a request that went wrong, after `keep`
      idle (zero: after every request, Linux; checked before a waiting request is
      started), and after a picture the helper failed at. A page that is still the one
      before — by the address loaded and the one the script read, against the address
      asked and ended at before — is refused (a kept browser only). An address the page
      goes to at any step is checked, and one not opened ends the request with nothing
      of it. A picture not taken leaves the text, said to be without it. The host's failures
      are whole sentences, given to the model as they are. Pictures are passed on as the
      browser took them: scaling with `image` comes with WEBSCRAPEPLAN step 4. The
      ignored test `web_extract` runs `extract.js` on the fixtures in Obscura until the
      Ladybird browser of 1.3 is there.
   2. `notes-web-runner`: the helper. Tests in the default run, against a **fake driver**
      (a test program that answers WebDriver from a script and starts children of its own
      in other process groups): each message and its answer; the driver dies mid-answer;
      it never answers; **stdin closed → no process of the session is left**; a folder of
      a dead helper is cleared with its processes, one of a living helper is not.
      **Done.** The crate builds on every system; on any but Linux the program says so
      and does nothing (its code and dependencies are `cfg(target_os = "linux")`). `Start`
      is not answered where it went well; any `Failed` ends the helper. The fake driver is
      the test program itself (`harness = false`, its own `main`), started by the helper
      as its `ladybird-driver`; the real Ladybird in the ignored test of the same program.
      Met with the real one (Ladybird 2026.50.0, 2026-12-16):
      - **Its driver closes each connection after its answer without saying so**: a
        client that keeps connections gets "peer disconnected" at the second call. One
        connection per call (`max_idle_connections(0)`).
      - **The path of its socket must fit `sun_path` (107 bytes)**: the browser listens on
        `<XDG_RUNTIME_DIR>/webdriver/session_<pid of the driver>_<UUID>`. Where that is
        longer, the driver does not fail with an error but ends on an assertion of its own
        (SIGTRAP: a core dump, and a crash notice on the desktop) — three times in the
        trials, all with long runtime folders of tests (108–185 bytes), none on any other
        path (`End`, stdin closed, a page that could not be reached, a time limit hit while
        a page loads: no core dump over a run of the ignored test). So the helper does not
        start it where the runtime folder is longer than 44 bytes, and says why
        (`/run/user/<uid>` is 14); and its runtime folder is the user's, not one in the
        helper's folder as planned (that one was too long). A driver that is killed leaves
        its socket there, also one that hangs or dies before it answered `POST
        /session` (the socket is made before that answer). The helper notes the driver's
        pid in its folder at its start and, where that driver lives no more, deletes the
        sockets of that pid that are no older than the folder's token; also for a helper
        killed before.
      - **A page that cannot be reached loads without an error**: `POST /url` answers
        `null`, the address is `about:error`, and the title of that page says why ("Can’t
        reach 127.0.0.1:1"). The helper answers `Failed` with that title.
      - **Ladybird's renderer names no folder on its command line, and Ladybird starts its
        programs (`ladybird-net`, `-render`, `-gpu`, `-image`) with an environment of its
        own**: a few variables of the driver's are handed on (`XDG_*`, `PATH`, `HOME`,
        `LANG`, …), any other is dropped. What changes in §4.2 — **ownership is proven
        before any signal**: a helper's own processes are those of its session (no other
        process can be in it while it lives). Those of a helper that was killed are those
        that carry its **token**: 128 random bits, written into its folder (`token`, 0600)
        before the driver is started, and given to the driver as one more entry of
        `XDG_DATA_DIRS` (`<folder>/token-<token>`, a folder that is not there), which all
        of Ladybird's programs carry (seen with the real one; pages are drawn as before).
        A process whose environment does not hold that exact entry — that names the
        folder, that is in a session whose id was the dead helper's pid, that is another
        user's — is never signalled: a Ladybird left behind is the lesser evil. The same
        for its socket (above).
      - **Starting and ending are under one lock**: the end takes it for good; making the
        folder, starting the driver and noting it are done holding it. What the start
        made is ended, or is not made at all (stdin closed during the start).
      - **The folder is made anew, and only in a base that is the user's alone**:
        `<runtime dir>/notes-vault` (or `<temp>/notes-vault-<uid>` without a runtime
        dir), made 0700, and refused where it is a link, someone else's, or open to
        others. One there with this helper's pid (a killed helper's, the pid used again)
        is cleared with the others first; the folder is then made exclusively.
      - `pageLoad` and `script` limits and `unhandledPromptBehavior: dismiss` are taken as
        given. Start to loaded (`file://` fixture) 215–390 ms, the script 7–15 ms, the
        view's picture 60–100 ms (1280×800, 530 KB), the whole page 30–40 ms; ended 20 ms
        after `End` or stdin closed. **The end has one deadline, 700 ms**, within the
        second the app gives the helper before it kills it: `DELETE /session` until 200 ms
        (a driver busy loading does not answer it), the browser's programs given until
        330 ms to end by themselves after a closed session, `SIGTERM` to what is left,
        `SIGKILL` at 480 ms, the processes waited for until 700 ms, then the folder. The
        default tests hold the helper to the app's second (a child that ignores
        `SIGTERM` included).
   3. The `ladybird` module, the host installed in the window, the setting, the line when
      Ladybird or the helper is missing, packaging. To settle here: a download address; a
      page that never finishes loading. The real Ladybird in ignored tests, also: the app
      killed with `SIGKILL` mid-request leaves nothing.
      **Done.** `notes_web::ladybird`: a `Browser` that starts the helper from the app's
      folder for each request (a thread for its lines into a channel, `wake` for the
      frame; ended when done or given up: stdin closed, killed after 1 s); nothing waits
      on the app's thread. `notes_web::install` sets `Core::web_setup`, which finds the
      driver and the helper and puts the host in place (`Core::web`, or `web_why` with
      the reason) — at the start, and again when the setting changes, without a restart
      (a host there is kept and given the new start). `web::Host::pump` (default: none)
      is called by `Core::tick` before and after the agent's, and asks for the next frame
      (`Effect::WakeAfter`) while a request runs: the terminal (step 2) gets it through
      the same `tick`. The driver is found (§4.2): the setting (`ladybird-driver`, a
      folder holding it, or the program `ladybird` with it beside it, links followed),
      else `ladybird-driver` on `PATH`, else beside the program `ladybird` on `PATH`.
      Settled here:
      - **A download address gives a clean failure and keeps nothing.** Ladybird saves a
        download into the user's download folder (seen: `~/Downloads`) and leaves the
        page at `about:blank`. The helper gives Ladybird a home of its own in its folder
        (`HOME`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_CACHE_HOME`,
        `XDG_DOWNLOAD_DIR`; ended with it), and a load that ends at `about:blank` (not
        asked for) is `Failed`: "The address gave no page to read (a download, or nothing
        to show); nothing of it is kept."
      - **A page that never finishes loading** ends at the 20 s limit of `notes-web`,
        and with it the helper and the browser (the ignored test: 20.0 s, nothing left).
      - **The language of the pages is the app's.** Ladybird on a profile of its own asks
        in `en-US, en` (`Accept-Language`, `navigator.languages`) whatever the system's
        language, and has no switch for it. `Start` carries the app's
        (`i18n::web_languages`: German `de-DE, de, en`, as the app's language is when the
        browser starts), and the helper writes them into the profile's settings file
        before the driver starts (`<folder>/profile/config/Settings.json`, `languages`
        alone: the rest is Ladybird's default), with `--profile-path` in place of
        `--profiles-directory` (whose profile is named by Ladybird, so not known before).
        Seen with the real one: `de-DE,de,en` sent and in `navigator.languages`. A driver
        given no profile makes it in `/tmp/ladybird-profile-…` and deletes it only at a
        clean end (two were left there by the spikes): with the path, it is in the
        helper's folder in every case.
      - The app killed with `SIGKILL` mid-request: the helper sees stdin closed and ends
        all of it (seen: helper, driver, `-hub`, `-net` ×2, `-render`, `-gpu`; all gone
        225 ms after the kill).
      - `extract.js`: a picture inside a link gives its `alt` as the link's text, a link
        with no text is `<address>` (seen on DuckDuckGo's results); an engine's redirect
        is taken apart there too (`unwrap_links`).
      - Packaging: the helper is the fourth program; `release-linux.sh` checks the
        libraries each program asks for (`readelf -d`, `NEEDED`) against its list: the
        window and the terminal link what 0.4.2 linked, the helper the C library alone.
        `linux/install.sh` says where Ladybird was not found.
      - Tests run from `target/debug/build/…/out` in this workspace, not beside the
        helper: they find it among the folders above them (`ladybird::setup_with`).
2. **Terminal**: `notes-vault-tui` installs the same host, pumped from its loop; its
   settings row. The gap in TUIGAP.md shrinks to "no pictures shown".
   **Done**, with WEBSCRAPEPLAN step 5. `term::begin` calls `notes_web::install` after the
   agent's setup; the loop needed nothing new: the helper's reader thread wakes it through
   `Core::wake`, and `Core::tick` asks for the next turn (`Effect::WakeAfter`) while a
   request runs. After a request one wake is left at most (the limit of the step that was
   running when the answer came, e.g. the script's 5 s), which asks for no other. The
   settings rows (`notes-tui/src/web.rs`): **Agent: Web access**, **Agent: Ladybird for the
   web tools** (Linux), **Agent: Search engine** (a picker), **Agent: Search engines** (a
   picker: edit or remove each, add, reset; name and address in two prompts, through
   `with_engine`/`without_engine`; each refusal is a short sentence of its own, the rule
   broken first, shared with the window: `ENGINE_NO_NAME` … `ENGINE_TAKEN`). The picker
   shows the value of the selected entry under its list where the row cuts it (the reason
   there is no browser, where Ladybird was found; the agent's key state had the same cut):
   in up to half of its rows, ending in `…` where that is not enough. A prompt's text keeps
   its box (64×5) and is scrolled with PgUp PgDn, with a scroll bar where there is more; of
   the engines' texts only their hint is longer than its two rows, its first sentence (what
   to type) in sight. The agent's tab is drawn again when the agent changed what it shows
   (`agent::seen`, compared in `App::tick`): a question, a tool's result, the model's answer
   as it comes — none of it was drawn before a key, a plain answer included. The asking view needed nothing: code
   blocks wrap, the whole address is shown, `Always allow` is not offered. Tests: the rows,
   a web question on the agent's tab, a request through the loop against a fake helper, and
   (ignored) example.com through the real Ladybird in the loop: 1.3 s, 3 turns.
2a. **Obscura as a second browser** (§9): the second driver in the helper, found and chosen
   by `notes-web`, the settings line. Tests against a fake `obscura` program; the real one
   in ignored tests.
   **Done.** The settings: `web_obscura` (the program, or its folder; empty: `obscura` on
   `PATH`) and `web_browser` (`WebBrowser`, Ladybird by default), each looked for again at
   once (`Pref::WebObscura`, `Pref::WebBrowser`, as `WebLadybird`). `notes_web::obscura`
   finds it, asks its version (`--version`, killed after 2 s, kept per program until the
   file changes; shown, never compared) and makes the user agent;
   `ladybird::choose` takes the one the settings pick where it is found, else the other;
   where neither is, why: a place the settings name that holds none (the one picked first),
   else `NO_BROWSER`, which now names both. The line of each browser's own setting says
   that browser alone is not found (`NO_LADYBIRD`, `NO_OBSCURA`), whether or not the other
   is, and a place set that holds none says just that (`NO_LADYBIRD_AT`, `NO_OBSCURA_AT`).
   **What the settings show is what the requests use**: one look (`ladybird::look_again`)
   finds the helper and both browsers, gives the core the host on what it found, and gives
   the three lines of the settings (`Rows`: the one in use, where each was found, Obscura
   with its version) of the same look. Both frontends call it where their settings are
   opened and where a setting of the browser changed, and show that look until then (no
   watcher, no timer): a browser installed while the app runs is in the lines and the
   host at the next opening. `setup` (the start, `Core::web_setup`) looks the same way
   but runs no program: Obscura's version is asked where the settings are shown. The browser for one request is
   `ladybird::Helper` (it was `Ladybird`): it tells `Start` with the first request, so that
   Obscura is told the script (`extract_call`) and the picture of that request. The rows:
   the window has **Browser for the web tools** (a list; under it the one in use: "Obscura
   0.1.0-dev+96b4956 · /path", or why none), **Ladybird …** and **Obscura for the web
   tools** (the place; under it where it was found, with the version); the terminal the
   same three rows (`Agent: Browser for the web tools`, Enter switches it). In the helper
   (`notes-web-runner/src/obscura.rs`): at `Start` the session, the clearing of dead
   helpers, the folder with its home and token (`session::make`, now shared with Ladybird),
   an empty `runs` folder, and `--version` for the user agent. `Load` is one run
   `obscura --user-agent "Mozilla/5.0 (X11; Linux <arch>) Obscura/<version> NotesVault"
   fetch --timeout 12 --eval <script> [--allow-private-network] [--screenshot
   runs/picture.png] -- <url>`, in `runs`, with `OBSCURA_SHOT_W`/`_H` the window (1280×800),
   the folder's home, the token's mark; `Eval` gives what that run read (the script of
   `Start` alone), `Shoot` its picture; a whole page taller than the window is a second run
   with the window as tall as the page (`WHOLE_MAX`, 8000 px; `--timeout 4`, within the
   host's 10 s), which must end at the same address; it may load a private address where
   the first run might (a search with the user's own engine). Its processes are the helper's
   session's, and carry the token: ended as Ladybird's are. Where Obscura's real behaviour
   is not what §9 said, it was followed:
   - **What it prints.** With `--screenshot` stdout is not the script's value but JSON
     (`{"evaluation": …, "captureState": {…}}`); without, the value as text (a string
     unquoted). A script that throws gives `null` and exit 0; a promise is not waited for.
     So the script is wrapped (`wrap`): it catches what the script throws and gives one
     JSON text of `location.href`, `document.contentType`, the page's height and the
     value — the address the page ended at and the height of §9 come from that one run.
   - **`--timeout` is the load's alone**: Obscura's settling (up to 5 s) and the script
     come after it. Told 12 s, a page too slow is said to be so by Obscura before the
     host's 20 s (seen: 12.0 s, "navigation exceeded 12000ms deadline").
   - **Its settings in variables.** `OBSCURA_STEALTH`, `OBSCURA_USER_AGENT`,
     `OBSCURA_PROXY`, `OBSCURA_ALLOW_PRIVATE_NETWORK`, `OBSCURA_STORAGE_DIR` and more are
     read from the environment: every `OBSCURA_…` of the user's is taken out of each run
     (and of `--version`).
   - **Private addresses** are refused by it also for a search with the user's own engine
     on this machine or its network, which Ladybird loads: `ToHelper::Load` says `local`
     (`Request::local`, default `false`), and such a run alone gets
     `--allow-private-network`.
   - **A file that is no page** (a picture, an archive) is opened as a document whose text
     is its bytes: a `contentType` that is not text, HTML or XML is the download sentence
     of Ladybird's. Nothing is saved anywhere (a text sent as an attachment is read as a
     page). The address goes after `--`.
   - **Its languages are its own**: `Accept-Language: en-US,en;q=0.9` and
     `navigator.languages` `en-US,en`, with no flag or variable to change them; `Start`'s
     languages are not used for it. `Sec-Ch-Ua` names Chrome 145 with the honest user
     agent, as §9 says.
   - Its window is 1280×720 unless told (`OBSCURA_SHOT_W`/`_H`).
   - **A build with the `stealth` feature cannot be told apart** from the standard one
     by what it says of itself: `--version` gives the package's version alone
     (`obscura 0.1.0-dev+96b4956`), and `--help` is the same in both. By its help, that
     feature adds TLS impersonation and the blocking of trackers to stealth mode, which
     `--stealth` (or `OBSCURA_STEALTH`) turns on: the helper never passes the one and takes
     the other out, so such a build is taken as it is, and said so in the docs (step 3).
   Tests: in the default run, the helper against a fake `obscura` (this test program:
   each run's arguments and environment, the window and whole pictures with the cap, the
   private-address flag for a local search alone, the failures — no version, no program,
   not reached, a download, a script that throws or that was not told, an address that
   changed for the picture — and stdin closed mid-run with children of its own, all gone
   within the second), the choice and the settings rows, the version and the finding.
   Ignored, the real Obscura through the helper (`obscura_loads_reads_and_shoots`: the
   fixture read and shot in 0.15 s, the whole picture 1280×1043; a page of a server on
   `127.0.0.1` refused by Obscura where the request is not local, the server never asked;
   the same page, 2 400 px tall, as a local search, shot whole: 1280×2400; ended mid-load
   in 25 ms), through the host as the window installs it (`obscura_…` in
   `notes-web/tests/ladybird.rs`: example.com in 0.9 s, a DuckDuckGo search in 1.7 s with its results, a server that never answers
   ended by Obscura at 12.0 s, the app killed mid-request: all gone 53 ms after), and
   `web_extract` reads the fixtures in both through the helper.
2b. **Rules per search engine in the extractor** (decided 2026-12-16): the extractor gets a
   place for logic of a single engine, chosen by the engine a search ran on (or the host
   of the page): what of a results page is a result, and what is left out. One small
   module per engine beside the common walk, so that an engine is added or changed without
   touching the others; a page of no known engine goes through the common walk as today.
   First use: DuckDuckGo's ad results (links to `duckduckgo.com/y.js?…`) are dropped.
   Tests: a fixture of a results page per engine that has rules; the real engines in
   ignored tests, on Ladybird and on Obscura.
   **Done.** A search says its engine: `Request::engine` (the address of its results,
   `Engine::url` with `{}`; `None` for `Request::page`), set by the agent's `web_search`
   (`WebCall::engine`) and none for `web_fetch`. `notes-web/src/rules.rs` holds the
   engines with rules, each a host and a script of its own (`rules/duckduckgo.js`);
   `rule_for` picks one by the host of the request's engine (that host or one below it:
   `html.`, `lite.`, an engine of the user's own at `duckduckgo.com`), and
   `extract_for(request)` calls the common script with it — else exactly as before
   (`extract_call`, the same text). The common script takes it as `drop`, a function of an
   element: what it is true for is left out with all it holds, where hidden elements are
   (`skipped`), so every way through the page leaves it out. The host evals
   `extract_for` of its request, and Obscura is told the same script at `Start`: the same
   in both browsers, window and terminal (a browser of Windows and macOS on the host will
   get it the same way). DuckDuckGo's rule leaves out a block of
   results it marks as an ad (`result--ad`), a block of results with a link through its
   ads — an address at `duckduckgo.com` (or below it) whose path is `/y.js`, also where
   its redirect `/l/?uddg=…` leads, the address read as one, never searched as text —
   and such a link anywhere: no title, address, snippet or badge text of an ad is left. Decided against
   the plan: **the engine of the request alone** chooses, never the page's host — a page
   opened with `web_fetch` at DuckDuckGo is read as any page; and the rules hold on the
   page wherever the search ended (they touch only what is DuckDuckGo's own). Rules for
   the other engines are not made: an engine gets an entry in `RULES` and a script where
   it needs one. Tests: the choice (each engine, hosts that only look alike, `web_fetch`)
   and that the host evals it; the agent's search carries its engine and a fetch none;
   Obscura's `Start` carries the rules; `web_extract` reads `duckduckgo-ads.html` (a
   results page cut down from the real one, its ad addresses shortened, plus a marked ad
   with ordinary addresses, a block not marked as an ad, a loose link through `y.js`, and
   a result whose address only holds `duckduckgo.com/y.js`, which stays) in both
   browsers: without rules (and with another engine's) all four ads are read, with
   DuckDuckGo's none, the results the same. Ignored, real (`the_ads_of_duckduckgo_are_left_out`, `obscura_…`): "vpn" read as
   a page had 2 ads among 12 results, read as a search 10 results and no ad, in 1.8 s, in
   both browsers.
3. **Docs**: `agent.md` (Linux needs Ladybird or Obscura; the limit of §4.4, and that
   Obscura keeps private addresses out by itself), `web-viewer.md` (Linux
   unchanged, one line why), README, TUIGAP.md, PRIVACY.md (Ladybird is started unseen on
   an empty profile for each request and ended after it; pages the agent opens are loaded
   by it; what it cannot be held to).
   **Done.** `docs/features/agent.md` has a section **The web** under "What the agent can
   do": Linux alone and text only; the two tools and their asking in one line each (the
   words of the settings page); the browser to install, how each is found, the three
   rows, Ladybird first; a browser for each request, nothing kept by it, a download no text in Ladybird (Obscura
   refuses what is no text, HTML or XML, and reads a text attachment as a page), the
   20 s (Obscura 12 s); and what cannot be held to — the redirect and what a page loads
   (§4.4), Obscura's own refusal of private addresses but for the user's own engine, its
   English, its `Sec-Ch-Ua`, stealth never on and a `stealth` build not told apart, its
   scripts without a sandbox, the driver's port without a password, the 44-byte
   runtime folder, sites that turn it away. "There is no web access" in its Limits is
   gone; the settings table points to the section. `web-viewer.md`: its search goes by the
   **Search engine** setting (it said DuckDuckGo), and one line why Linux has no tab.
   `PRIVACY.md` said git was the only traffic, untrue since the agent (its endpoint), the
   web viewer and the map tiles of a base: now each is named, with a point for the web
   tools (what goes where, the browser for each request, what it cannot be held to).
   README: the agent's web line; and what was out of date beside it — eight crates (now
   eleven, `notes-web` and `notes-web-runner` described), "three programs" (four), the
   archive without `notes-vault-web`. TUIGAP.md: the terminal's message on Windows and
   macOS ("needs the window") is followed by the truth that the window has none there yet
   either. `docs/user-interface/settings.md`: the agent's page names its web access.
   Left to WEBSCRAPEPLAN step 6, not written here: the tools in the main table, the two
   kinds under "Before it changes anything" (session at most, and why), the picture
   setting, the list of what the address rules refuse, and §8's general limits (sign-ins
   and captchas, prompt injection). **To settle with WEBSCRAPEPLAN step 3**: `NO_WINDOW`,
   the terminal's reason on Windows and macOS, says web access needs the window, which has
   none there yet; and the window there says `NO_BROWSER`'s "not available in this
   version". Both are true once step 3 is in.
   After the review, `PRIVACY.md` also names what else it lacked: the cover pictures of
   cards that are web addresses, what goes to the endpoint besides a message (summaries,
   `/compact`, the suggested commit message; the test and the model list send nothing of
   the vault), the agent's sessions kept with what the tools read, the snapshots of file
   recovery, and where secrets are kept on Linux without a password store. Obscura's
   private addresses are allowed in a search with any engine the user added
   (`own && fixed_host`), not only one on the user's network.
   Then, at the user's word, `PRIVACY.md` tells the platforms apart: a section **iPhone and
   iPad** that stands alone (it is linked from the App Store; from the code of `notes-ios`
   and `apple/`: no agent, scripts or web viewer; vaults in the app's Documents, no iCloud;
   git over https alone, checked by itself with no switch; MapKit and the pictures of cards;
   no permission asked: Info.plist has no usage keys, photos through the system's picker),
   and a section for the window and the terminal, the Linux-only parts named as such.

Rough size: step 1 some 800 lines with its tests, step 2 small.

## 6. What keeps it lean — checks for every step

- `ldd notes-vault` and `ldd notes-vault-tui` list the same libraries as before: assert it
  in `release-linux.sh`. `Cargo.lock` gains no crate for this. The window and the terminal
  gain no code that speaks to a browser: only the start of a program and its lines.
- No helper, no process of Ladybird and no open port exist outside a request; none is left
  behind when the app ends or is killed.
- The window never waits for the browser on its own thread.
- A missing, changed, hanging or crashing Ladybird — or helper — costs the feature, never
  the app: every request has a time limit and starts anew, in a process of its own.

## 7. What the spikes found (2026-12-16)

Throwaway scripts, not kept. Sizes are proportional memory (PSS) of all processes.

**Ladybird 2026.50.0**

- Driver answers after 7 ms, session (browser up) after 45–80 ms. `example.com` loaded in
  0.3 s, Wikipedia "Germany" in 1.5 s, The Verge in 3.1 s.
- Idle on a blank page 119 MiB in 5 processes; with a page 415–970 MiB; processes of
  visited sites are kept (445 MiB back on a blank page after 18 sites) until the session
  ends: then 7 MiB, the driver alone.
- Script 2–60 ms; screenshot of the view 25–260 ms; whole page as an element screenshot.
- 40 s idle with a DNS server of ours: no name asked for.
- Sites: text from Wikipedia, react.dev (client-rendered), The Verge, Spiegel, YouTube
  results, GitHub, MDN, Hacker News, docs.rs, Reddit; not from nytimes.com (empty) and
  stackoverflow.com (Cloudflare's check). Once a page was still the one before when the
  next was asked for: the state machine must check the address it ended at.
- Search: DuckDuckGo (the script-free page), Brave, Startpage, Bing and Wikipedia give
  results; Google a bot wall.
- `alert` at once: dismissed by the driver, the page goes on.
- WebDriver sets the window's size but no device pixel ratio.
- Killed app: all five programs live on; with a death signal four of five. Under a keeper
  that starts a session and ends all of it when the app's pipe closes: none, 2 s after
  (tried as a shell line with `setsid` and `pkill -s`; the helper of §4.2 does the same
  itself and is not yet run).
- Private addresses: reachable from a page; PAC (as `data:`, over `http`, from a file) is
  taken but then nothing loads at all; a manual proxy must be an HTTPS one for `https`.

**Chrome 159, unseen (`--headless=new --remote-debugging-pipe`)**

- Protocol up after about 100 ms, `example.com` loaded 250–500 ms after start. Quits
  115 ms after the pipe closes, and with a killed app, death signal or not.
- 395 MiB in 18 processes as planned at first; 270–295 MiB in 12–14 with
  `--disable-component-extensions-with-background-pages` and `about:blank` as its start
  page. With a heavy page 520–715 MiB, back to 290 MiB when its browser context is
  disposed.
- Calls home: see §2. `/usr/bin/google-chrome-stable` is a script that adds the user's
  `~/.config/chrome-flags.conf`.
- Extractor and pictures work on client-rendered pages; 1 MB of script result in 32 ms.
- `alert`: the page stands still (a script call got no answer) until answered.
- Checking every request (`Fetch`): no cost that can be measured (Wikipedia, The Verge,
  Spiegel: within the noise of loading); requests to `127.0.0.1`, `localhost` and
  `192.168.…` were refused, and a redirect is seen again before it is followed.
- Screencast: §3. Video (h264) 25 pictures a second, a 60 Hz animation 60.
- HTML file of a vault from a made-up address: §3.
- Not run: the search engines with `Headless` taken out of its user agent — the permission
  system of the session refused the test, and it is not needed any more.

## 8. How it sits with WEBSCRAPEPLAN.md

That plan holds the shared parts and says where this one comes in: the core and the agent
(its steps 1–2) first, then steps 1–2 of this plan, which make `crates/notes-web` (its
§5.2) and the first real browser, then its `wry` browsers for Windows and macOS (its step
3) and the screenshots (its step 4).

## 9. Obscura, the second browser (decided 2026-12-16, built after steps 1–2)

[Obscura](https://github.com/h4ckf0r0day/obscura) is a headless engine in Rust (V8, its own
DOM, layout and paint; Apache-2.0). Tried as v0.2.9 on the machine of the spikes: up in
7 ms, 26 MiB idle and 135–214 MiB with a page, no call home, needs libc only; react.dev and
Wikipedia render, screenshots are real but approximate. It refuses private, loopback and
link-local addresses by itself, also a public name that resolves to one and what a page
fetches — what Ladybird cannot (§4.4).

- **A program the user installs** (AUR `obscura-browser-bin`; 70 MB), never linked in and
  never shipped by us. Found like Ladybird: a path in the settings, else `obscura` on `PATH`.
- **A second driver in `notes-vault-web`**, behind the same lines of `proto`: one
  `obscura --user-agent <ours> fetch <url> --timeout <n> --eval <script> [-s <png>]` per
  request, in an empty temp folder, without `--storage-dir`. The script is `extract.js`;
  the address the page ended at is its `location.href`. The process ends by itself; the
  helper still ends it with its session when stdin closes. No new crate.
- **An honest name.** The standard build only, never `--stealth` or a `-stealth` build, and
  always our own user agent (`Mozilla/5.0 (X11; Linux <arch>) Obscura/<version>
  NotesVault`): by default it says it is Chrome on Windows, which the app must not do. (Its
  `Sec-Ch-Ua` headers still name Chrome; no switch found. Stated in the docs.) With an
  honest name DuckDuckGo, Brave, Startpage and Wikipedia gave results, Bing and Google none.
- **Which one**: Ladybird where both are found (a real browser, true pictures); a setting
  picks the other. The settings line names the one in use.
- **Whole-page picture**: `OBSCURA_SHOT_H` set from the height the script reports (a second
  call), capped as in WEBSCRAPEPLAN §5.2.
- **Its version** is asked at the start (`obscura --version`; a build from the sources of
  v0.2.9 answers `obscura 0.1.0-dev+96b4956`, so the number is shown, never compared); flags that are gone cost the
  feature, never the app (§6).
- **Risk, stated in the docs**: page scripts run in the engine's own process without a
  sandbox; one process per request, an empty folder and no storage are the guard.
- **Later, not in this step**: the same driver would give a terminal on Windows and macOS
  its web tools (the helper is Linux only today).
