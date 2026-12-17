//! The agent's web tools on the real view of macOS (`src/webscrape.rs`, taken in as it is),
//! in a window of this test's own: a page, a search, a page that never loads, a download,
//! an address that goes where it may not, the pictures, the app killed mid-request.
//!
//! A web view lives on the main thread of a program with an event loop, which a test of
//! `libtest` is not on: this is a program of its own (`harness = false`). Its tests run
//! only where they are asked for, as ignored ones are (they need the network, and show a
//! window for a while); with a name, the tests whose name holds it:
//!
//! `cargo test --test webscrape -- --ignored [name]`
//!
//! It runs itself again with a home of its own (`CFFIXED_USER_HOME`, where WebKit and the
//! system put what they keep for a program), and says what is left there, then removes it.
//! (Windows: the view there is not tried here, nor anywhere yet.)

#[cfg(target_os = "macos")]
#[path = "../src/webscrape.rs"]
mod webscrape;

fn main() {
    #[cfg(target_os = "macos")]
    real::main();
}

#[cfg(target_os = "macos")]
mod real {
    use crate::webscrape::Scrape;
    use notes_core::app::Core;
    use notes_core::test_hooks::TestDir;
    use notes_core::web::{Page, Request, Shot};
    use std::io::{Read, Write};
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};
    use winit::application::ApplicationHandler;
    use winit::event::WindowEvent;
    use winit::event_loop::{ActiveEventLoop, EventLoop};
    use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
    use winit::platform::pump_events::EventLoopExtPumpEvents;
    use winit::window::{Window, WindowId};

    /// Set in the run with a home of its own: that home.
    const HOME: &str = "NV_WEBSCRAPE_HOME";
    /// Set where this program is the app killed mid-request: the port it asks.
    const STAND_IN: &str = "NV_WEBSCRAPE_STAND_IN";

    type Test = fn(&mut Env);
    const TESTS: [(&str, Test); 9] = [
        ("a_page_and_a_search", page_and_search),
        ("the_ads_of_duckduckgo_are_left_out", ads_left_out),
        ("a_page_that_never_loads_ends_at_the_limit", never_loads),
        ("a_download_gives_no_page", download),
        ("an_address_not_opened_is_not_gone_to", redirect),
        ("a_frame_not_opened_leaves_the_page", frame),
        ("a_page_is_granted_nothing", permissions),
        ("a_request_given_up_leaves_no_view", given_up),
        ("web_pictures", pictures),
    ];

    pub fn main() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if let Ok(port) = std::env::var(STAND_IN) {
            return stand_in(&port);
        }
        if !args
            .iter()
            .any(|a| a == "--ignored" || a == "--include-ignored")
        {
            println!("webscrape: the tests of the real view are run with -- --ignored");
            return;
        }
        let names: Vec<&String> = args.iter().filter(|a| !a.starts_with('-')).collect();
        let chosen =
            |name: &str| names.is_empty() || names.iter().any(|n| name.contains(n.as_str()));
        if std::env::var_os(HOME).is_none() {
            return with_a_home_of_its_own(
                &args,
                chosen("the_app_killed_mid_request_leaves_nothing"),
            );
        }
        let mut env = Env::new();
        for (name, test) in TESTS {
            if chosen(name) {
                eprintln!("test {name} …");
                test(&mut env);
                eprintln!("test {name} ok");
            }
        }
        eprintln!(
            "views in the window at most: {} (each outside it, never seen)",
            env.views
        );
        assert!(env.views > 0 || !TESTS.iter().any(|(n, _)| chosen(n)));
    }

    /// This program again, with a home of its own; then what is left of it there, and in
    /// the temp folder.
    fn with_a_home_of_its_own(args: &[String], killed: bool) {
        let home = TestDir::new("webscrape-home");
        let temp_before = temp_entries();
        let webkit_before = webkit_ours();
        let started = Instant::now();
        let mut run = Command::new(std::env::current_exe().unwrap())
            .args(args)
            .env(HOME, &*home)
            .env("CFFIXED_USER_HOME", &*home)
            .spawn()
            .unwrap();
        let status = run.wait().unwrap();
        eprintln!("the tests took {:?}", started.elapsed());
        let left = files(&home);
        eprintln!("left in its home: {left:#?}");
        assert!(status.success(), "{status}");
        if killed {
            killed_mid_request(&home);
        }
        // (WebKit's processes of the run end with it)
        until_ended(&webkit_before);
        let temp_after = temp_entries();
        let new: Vec<_> = temp_after.difference(&temp_before).collect();
        eprintln!("new in the temp folder: {new:?}");
        assert!(left.is_empty(), "kept in its home: {left:#?}");
        // (of this program: WebKit names a folder of its after it; other programs may make
        // their own meanwhile)
        assert!(
            !new.iter().any(|n| n.starts_with("webscrape")),
            "new in the temp folder: {new:?}"
        );
    }

    /// The window and the core with the host on its views, as the app has them.
    struct Env {
        events: EventLoop<()>,
        window: Shown,
        core: Core,
        scrape: Scrape,
        /// the most views there were in the window at once, as `unseen` found them
        views: usize,
    }

    #[derive(Default)]
    struct Shown(Option<Window>);

    impl ApplicationHandler for Shown {
        fn resumed(&mut self, at: &ActiveEventLoop) {
            if self.0.is_none() {
                // (never shown: the views of the requests are in it as in the app's window)
                let attributes = Window::default_attributes()
                    .with_title("webscrape test")
                    .with_visible(false)
                    .with_active(false)
                    .with_inner_size(winit::dpi::LogicalSize::new(400.0, 300.0));
                self.0 = Some(at.create_window(attributes).unwrap());
            }
        }
        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    }

    fn nothing() {}

    impl Env {
        fn new() -> Env {
            // (no app the user sees: no Dock icon, no menu bar, never made the active app)
            let mut events = EventLoop::builder()
                .with_activation_policy(ActivationPolicy::Prohibited)
                .with_activate_ignoring_other_apps(false)
                .with_default_menu(false)
                .build()
                .unwrap();
            let mut window = Shown::default();
            while window.0.is_none() {
                events.pump_app_events(Some(Duration::from_millis(10)), &mut window);
            }
            let mut core = Core::default();
            core.wake = nothing;
            let scrape = Scrape::install(&mut core, nothing);
            Env {
                events,
                window,
                core,
                scrape,
                views: 0,
            }
        }

        /// The answer to `request`, pumped as the window pumps, within `limit`.
        fn fetch(&mut self, request: Request, limit: Duration) -> (Result<Page, String>, Duration) {
            let started = Instant::now();
            let ticket = self.core.web.as_mut().unwrap().ask(request);
            loop {
                self.events
                    .pump_app_events(Some(Duration::from_millis(5)), &mut self.window);
                let web = self.core.web.as_mut().unwrap();
                web.pump(Instant::now());
                if let Some(answer) = web.take(ticket) {
                    let took = started.elapsed();
                    // (the view went with its request: finished or failed)
                    self.no_view();
                    return (answer, took);
                }
                self.step();
                assert!(started.elapsed() < limit, "no answer in {limit:?}");
            }
        }

        /// What the window does once a frame: the view a request waits for is built; and
        /// nothing is seen, with one view at most.
        fn step(&mut self) {
            self.scrape.run(self.window.0.as_ref().unwrap());
            let views = unseen(self.window.0.as_ref().unwrap());
            assert!(views <= 1, "{views} views at once");
            self.views = self.views.max(views);
        }

        fn views_now(&self) -> usize {
            unseen(self.window.0.as_ref().unwrap())
        }

        /// No view is left in the window.
        fn no_view(&mut self) {
            self.events
                .pump_app_events(Some(Duration::ZERO), &mut self.window);
            assert_eq!(unseen(self.window.0.as_ref().unwrap()), 0, "a view left");
        }
    }

    /// Nothing of this program is seen, as the system has it: no window of it on the
    /// screen, it is not the active app, and no window of it takes the keys.
    /// (and every view in the window lies wholly outside what the window shows: were it
    /// shown, as the app's is, none of them would be)
    fn unseen(window: &Window) -> usize {
        use objc2::runtime::AnyObject;
        use objc2::{class, msg_send};
        use objc2_foundation::{NSArray, NSRect};
        use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let RawWindowHandle::AppKit(handle) = window.window_handle().unwrap().as_raw() else {
            panic!("not AppKit")
        };
        let content = handle.ns_view.as_ptr() as *mut AnyObject;
        let bounds: NSRect = unsafe { msg_send![content, bounds] };
        let views: objc2::rc::Retained<NSArray<AnyObject>> =
            unsafe { msg_send![content, subviews] };
        for view in views.iter() {
            let frame: NSRect = unsafe { msg_send![&*view, frame] };
            let apart = frame.origin.x + frame.size.width <= bounds.origin.x
                || frame.origin.x >= bounds.origin.x + bounds.size.width
                || frame.origin.y + frame.size.height <= bounds.origin.y
                || frame.origin.y >= bounds.origin.y + bounds.size.height;
            assert!(apart, "a view within the window: {frame:?} in {bounds:?}");
        }
        let count = views.count();
        // (`windowNumbersWithOptions:` 0: the windows of this app that are on the screen)
        let shown: Option<objc2::rc::Retained<objc2_foundation::NSArray<AnyObject>>> =
            unsafe { msg_send![class!(NSWindow), windowNumbersWithOptions: 0usize] };
        let shown = shown.map_or(0, |a| a.count());
        let app: *mut AnyObject = unsafe { msg_send![class!(NSApplication), sharedApplication] };
        let active: bool = unsafe { msg_send![app, isActive] };
        let key: *mut AnyObject = unsafe { msg_send![app, keyWindow] };
        assert_eq!(
            (shown, active, key.is_null()),
            (0, false, true),
            "seen: windows on the screen, active, a key window"
        );
        count
    }

    fn page_and_search(env: &mut Env) {
        let (page, took) = env.fetch(Request::page("https://example.com/"), secs(30));
        let page = page.unwrap();
        eprintln!(
            "example.com in {took:?}: {:?}\n{}\n",
            page.title, page.markdown
        );
        assert_eq!(page.title, "Example Domain");
        assert!(
            page.markdown.contains("documentation examples"),
            "{}",
            page.markdown
        );
        let engine = env.core.stored.engine();
        let request = Request {
            engine: Some(engine.url.clone()),
            ..Request::page(&engine.search_url("rust programming language"))
        };
        let (page, took) = env.fetch(request, secs(30));
        let page = page.unwrap();
        let shown: String = page.markdown.chars().take(1500).collect();
        eprintln!(
            "{} in {took:?}: {} characters, at {}\n{shown}\n",
            engine.name,
            page.markdown.len(),
            page.url
        );
        assert!(page.markdown.contains("rust-lang.org"), "{shown}");
        assert!(!page.markdown.contains("duckduckgo.com/l/?"), "{shown}");
        // (a long page: its text whole, as far as the script gives it)
        let (page, took) = env.fetch(Request::page(WIKI), secs(30));
        let page = page.unwrap();
        eprintln!(
            "{WIKI} in {took:?}: {} characters of Markdown",
            page.markdown.len()
        );
        assert!(page.markdown.len() > 50_000);
    }

    const WIKI: &str = "https://en.wikipedia.org/wiki/Rust_(programming_language)";

    fn ads_left_out(env: &mut Env) {
        let engine = notes_core::web::engines().remove(0);
        assert_eq!(engine.name, "DuckDuckGo");
        let titles = |md: &str| -> Vec<String> {
            md.lines()
                .filter(|l| l.starts_with("## ["))
                .map(String::from)
                .collect()
        };
        let is_ad = |t: &String| t.contains("](https://duckduckgo.com/y.js?");
        for query in ["vpn", "car insurance", "buy running shoes"] {
            let search = engine.search_url(query);
            let plain = env.fetch(Request::page(&search), secs(30)).0.unwrap();
            let ads = titles(&plain.markdown).iter().filter(|t| is_ad(t)).count();
            if ads == 0 {
                eprintln!("{query:?}: no ads this time");
                continue;
            }
            let request = Request {
                engine: Some(engine.url.clone()),
                ..Request::page(&search)
            };
            let (ruled, took) = env.fetch(request, secs(30));
            let results = titles(&ruled.unwrap().markdown);
            eprintln!(
                "{query:?}: {ads} ads read as a page; as a search in {took:?}: {} results, none an ad",
                results.len()
            );
            assert!(!results.is_empty());
            assert!(!results.iter().any(is_ad), "{results:#?}");
            return;
        }
        panic!("no query gave ads to leave out");
    }

    /// A server that takes the connection and never answers.
    fn never_answering() -> u16 {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let mut held = vec![];
            for stream in server.incoming() {
                held.push(stream);
            }
        });
        port
    }

    fn never_loads(env: &mut Env) {
        let port = never_answering();
        let request = Request {
            local: true,
            ..Request::page(&format!("http://127.0.0.1:{port}/"))
        };
        let (answer, took) = env.fetch(request, secs(30));
        eprintln!("never loads: {answer:?} after {took:?}");
        assert_eq!(answer, Err("The page did not load in time.".into()));
        assert!(
            took >= notes_web::LOADING && took < notes_web::LOADING + secs(2),
            "{took:?}"
        );
    }

    fn download(env: &mut Env) {
        let url = "https://httpbin.org/response-headers?Content-Disposition=attachment%3B%20filename%3Dnv-test-download.txt";
        let (answer, took) = env.fetch(Request::page(url), secs(30));
        eprintln!("a download: {answer:?} after {took:?}");
        assert_eq!(
            answer,
            Err("The browser could not load the page: The address gave no page to read (a download, or nothing to show); nothing of it is kept.".into())
        );
    }

    /// A server of this computer that answers every request with `answer` (of its path), and
    /// how many connections it was given.
    fn serve(answer: impl Fn(&str) -> Vec<u8> + Send + 'static) -> (u16, Arc<AtomicUsize>) {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let taken = Arc::new(AtomicUsize::new(0));
        let count = taken.clone();
        std::thread::spawn(move || {
            for mut stream in server.incoming().flatten() {
                count.fetch_add(1, Ordering::SeqCst);
                let mut asked = vec![];
                let mut buf = [0u8; 4096];
                while !asked.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => asked.extend_from_slice(&buf[..n]),
                    }
                }
                let line = String::from_utf8_lossy(&asked);
                let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
                let _ = stream.write_all(&answer(&path));
            }
        });
        (port, taken)
    }

    fn http(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
        let mut out = format!(
            "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        out.extend_from_slice(body);
        out
    }

    fn html(body: &str) -> Vec<u8> {
        http(
            "200 OK",
            "Content-Type: text/html; charset=utf-8\r\n",
            body.as_bytes(),
        )
    }

    /// The page itself sent on to an address that is not opened (another port of this
    /// computer, where the request may only be on its own): refused at once, and never asked.
    fn redirect(env: &mut Env) {
        let (elsewhere, asked) = serve(|_| html("<title>Elsewhere</title>"));
        let (port, _) = serve(move |_| {
            http(
                "302 Found",
                &format!("Location: http://127.0.0.1:{elsewhere}/\r\n"),
                b"",
            )
        });
        let request = Request {
            local: true,
            ..Request::page(&format!("http://127.0.0.1:{port}/"))
        };
        let (answer, took) = env.fetch(request, secs(30));
        eprintln!("a redirect to another port: {answer:?} after {took:?}");
        let said = answer.unwrap_err();
        assert!(
            said.starts_with("The browser could not load the page: it was sent on to an address that is not opened: "),
            "{said}"
        );
        assert!(took < secs(3), "{took:?}");
        assert_eq!(
            asked.load(Ordering::SeqCst),
            0,
            "the address refused was asked"
        );
    }

    /// A frame of the page at an address that is not opened: not loaded, and the page is read.
    fn frame(env: &mut Env) {
        let (elsewhere, asked) = serve(|_| html("<title>Elsewhere</title><p>Framed text.</p>"));
        let (port, _) = serve(move |_| {
            html(&format!(
                "<title>Framing</title><p>Text of the page.</p><iframe src=\"http://127.0.0.1:{elsewhere}/\"></iframe>"
            ))
        });
        let request = Request {
            local: true,
            ..Request::page(&format!("http://127.0.0.1:{port}/"))
        };
        let (answer, took) = env.fetch(request, secs(30));
        eprintln!("a frame of another port: {answer:?} after {took:?}");
        let page = answer.unwrap();
        assert!(
            page.markdown.contains("Text of the page."),
            "{}",
            page.markdown
        );
        assert!(!page.markdown.contains("Framed text."), "{}", page.markdown);
        assert_eq!(
            asked.load(Ordering::SeqCst),
            0,
            "the frame refused was asked"
        );
    }

    /// A page that asks for the camera, the microphone, the place, notifications, and plays
    /// a sound by itself: it is granted none of it, and its sound does not play.
    fn permissions(env: &mut Env) {
        // (a second of silence, as WAV)
        let mut wav = b"RIFF".to_vec();
        let data = vec![0x80u8; 8000];
        wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        for (v, n) in [
            (16u32, 4),
            (1, 2),
            (1, 2),
            (8000, 4),
            (8000, 4),
            (1, 2),
            (8, 2),
        ] {
            wav.extend_from_slice(&v.to_le_bytes()[..n]);
        }
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
        wav.extend_from_slice(&data);
        let page = r#"<title>Asks</title><p id="r">nothing yet</p>
<audio id="a" autoplay src="/silence.wav"></audio>
<script>
const out = {};
const show = () => { document.getElementById('r').textContent = JSON.stringify(out); };
const media = (kind) => navigator.mediaDevices
  ? navigator.mediaDevices.getUserMedia({[kind]: true}).then(() => 'granted', e => e.name)
  : Promise.resolve('none');
media('video').then(r => { out.camera = r; show(); });
media('audio').then(r => { out.microphone = r; show(); });
if (navigator.geolocation) {
  navigator.geolocation.getCurrentPosition(() => { out.place = 'granted'; show(); },
    e => { out.place = 'refused ' + e.code; show(); }, {timeout: 300});
} else { out.place = 'none'; }
if (typeof Notification === 'undefined') { out.notifications = 'none'; } else {
  Promise.resolve(Notification.requestPermission()).then(r => { out.notifications = r; show(); }, e => { out.notifications = e.name; show(); });
}
setTimeout(() => { const a = document.getElementById('a'); out.sound = a.paused || a.currentTime === 0 ? 'silent' : 'playing ' + a.currentTime; show(); }, 600);
show();
</script>"#;
        let (port, _) = serve(move |path| match path {
            "/silence.wav" => http("200 OK", "Content-Type: audio/wav\r\n", &wav),
            _ => html(page),
        });
        let request = Request {
            local: true,
            ..Request::page(&format!("http://localhost:{port}/"))
        };
        let (answer, took) = env.fetch(request, secs(30));
        let page = answer.unwrap();
        eprintln!("a page that asks: {} after {took:?}", page.markdown);
        let said: serde_json::Value = serde_json::from_str(page.markdown.trim())
            .unwrap_or_else(|e| panic!("{e}: {}", page.markdown));
        // (WebKit gives `navigator.mediaDevices` to a page of https alone, which no server of
        // this test is: camera and microphone are "none" here, and denied by the view's
        // permission handler where a page of the web asks — read in `wry`'s delegate. A place
        // asked for is never answered: absent)
        // (silent where WebKit can suspend a page's media, as the view asks it: macOS 12 on;
        // on 11 a page's sound may play)
        let suspends: bool = unsafe {
            objc2::msg_send![
                objc2::class!(WKWebView),
                instancesRespondToSelector: objc2::sel!(setAllMediaPlaybackSuspended:completionHandler:)
            ]
        };
        if suspends {
            assert_eq!(said["sound"], "silent", "{said}");
        } else {
            eprintln!("this macOS has no suspension of media: the sound is not looked at");
        }
        for what in ["camera", "microphone", "place", "notifications"] {
            assert_ne!(said[what], "granted", "{what}: {said}");
        }
    }

    /// A request given up while its page loads (the agent stopped): its view goes at once.
    fn given_up(env: &mut Env) {
        let port = never_answering();
        let request = Request {
            local: true,
            ..Request::page(&format!("http://127.0.0.1:{port}/"))
        };
        let ticket = env.core.web.as_mut().unwrap().ask(request);
        let started = Instant::now();
        while env.views_now() == 0 {
            env.events
                .pump_app_events(Some(Duration::from_millis(5)), &mut env.window);
            env.core.web.as_mut().unwrap().pump(Instant::now());
            env.step();
            assert!(started.elapsed() < secs(5), "no view was built");
        }
        env.core.web.as_mut().unwrap().drop_ticket(ticket);
        env.no_view();
        eprintln!("a request given up: its view gone");
    }

    fn pictures(env: &mut Env) {
        use notes_core::web::{SHOT_BYTES, SHOT_HEIGHT, SHOT_WIDTH};
        for shot in [Shot::View, Shot::Full] {
            let (page, took) = env.fetch(
                Request {
                    screenshot: shot,
                    ..Request::page(WIKI)
                },
                secs(60),
            );
            let page = page.unwrap();
            let picture = page
                .shot
                .expect("a picture asked for")
                .unwrap_or_else(|e| panic!("{shot:?}: no picture: {e}"));
            eprintln!(
                "web_pictures: WebKit {shot:?}: {} × {} {}, {} bytes, {took:.1?} in all; {}",
                picture.width,
                picture.height,
                picture.mime,
                picture.bytes.len(),
                picture.note.as_deref().unwrap_or("whole")
            );
            if let Some(dir) = std::env::var_os("NV_WEBSCRAPE_SAVE") {
                std::fs::write(
                    Path::new(&dir).join(format!("{shot:?}.png")),
                    &picture.bytes,
                )
                .unwrap();
            }
            assert!(picture.width <= SHOT_WIDTH && picture.height <= SHOT_HEIGHT);
            assert!(picture.bytes.len() <= SHOT_BYTES);
            match shot {
                Shot::Full => assert!(picture.height > 2000, "all of a long page"),
                _ => assert_eq!((picture.width, picture.height), (SHOT_WIDTH, 800)),
            }
        }
    }

    /// The app killed in the middle of a request (this program, as `stand_in`): WebKit's
    /// processes of it end, and nothing is left in its home.
    fn killed_mid_request(home: &Path) {
        let before = webkit_ours();
        let port = never_answering_here();
        let mut app = Command::new(std::env::current_exe().unwrap())
            .env(STAND_IN, port.1.to_string())
            .env("CFFIXED_USER_HOME", home)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        port.0.set_nonblocking(true).unwrap();
        let started = Instant::now();
        let _held = loop {
            if let Ok((held, _)) = port.0.accept() {
                break held;
            }
            assert!(started.elapsed() < secs(20), "the page was never asked for");
            std::thread::sleep(Duration::from_millis(20));
        };
        let during: Vec<u32> = webkit_ours().difference(&before).copied().collect();
        eprintln!("mid-request: WebKit's processes of the app {during:?}");
        assert!(!during.is_empty(), "no process of WebKit for the request");
        app.kill().unwrap();
        app.wait().unwrap();
        let killed = Instant::now();
        until_ended(&before);
        eprintln!(
            "WebKit's processes of the app ended {:?} after it was killed",
            killed.elapsed()
        );
        let left = files(home);
        assert!(
            left.is_empty(),
            "left in its home after the kill: {left:#?}"
        );
    }

    fn never_answering_here() -> (std::net::TcpListener, u16) {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        (server, port)
    }

    /// The app of `killed_mid_request`: asks for the page, and pumps until it is killed.
    fn stand_in(port: &str) {
        let mut env = Env::new();
        let request = Request {
            local: true,
            ..Request::page(&format!("http://127.0.0.1:{port}/"))
        };
        let _ = env.fetch(request, secs(600));
    }

    // (macOS's own record of which program a helper works for, as its privacy settings use
    // it: WebKit's processes are started by the system, not by the program, so they are no
    // children of it. Not public, and in the system's library since macOS 10.14)
    unsafe extern "C" {
        fn responsibility_get_pid_responsible_for_pid(pid: i32) -> i32;
    }

    /// The processes of WebKit that work for the same app as this program: the one it was
    /// started by (a terminal, an editor), which its own programs share — none of Safari's
    /// or another app's.
    fn webkit_ours() -> std::collections::BTreeSet<u32> {
        let owner =
            unsafe { responsibility_get_pid_responsible_for_pid(std::process::id() as i32) };
        let out = Command::new("ps")
            .args(["-x", "-o", "pid=,comm="])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|l| l.contains("com.apple.WebKit."))
            .filter_map(|l| l.split_whitespace().next()?.parse::<i32>().ok())
            .filter(|&p| unsafe { responsibility_get_pid_responsible_for_pid(p) } == owner)
            .map(|p| p as u32)
            .collect()
    }

    /// Wait until none of those is there that was not there `before`.
    fn until_ended(before: &std::collections::BTreeSet<u32>) {
        let started = Instant::now();
        loop {
            let new: Vec<u32> = webkit_ours().difference(before).copied().collect();
            if new.is_empty() {
                return;
            }
            assert!(
                started.elapsed() < secs(15),
                "WebKit's processes left: {new:?}"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// The entries directly in the temp folder.
    fn temp_entries() -> std::collections::BTreeSet<String> {
        std::fs::read_dir(std::env::temp_dir())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect()
    }

    /// Every file under `dir`, with its size.
    fn files(dir: &Path) -> Vec<String> {
        let mut out = vec![];
        let mut todo = vec![dir.to_path_buf()];
        while let Some(at) = todo.pop() {
            for e in std::fs::read_dir(&at).into_iter().flatten().flatten() {
                let path = e.path();
                if path.is_dir() {
                    todo.push(path);
                } else {
                    let size = e.metadata().map_or(0, |m| m.len());
                    out.push(format!(
                        "{} ({size} B)",
                        path.strip_prefix(dir).unwrap().display()
                    ));
                }
            }
        }
        out.sort();
        out
    }

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }
}
