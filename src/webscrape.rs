//! The agent's web tools in the window on macOS and Windows: a `notes_web::Browser` on an
//! unseen `wry` view of the window — WebKit on macOS, WebView2 on Windows — under
//! `notes_web`'s host, as Ladybird and Obscura are on Linux.
//!
//! A view is made for each request and goes with it (the host keeps none: `KEEP`), in a
//! store of its own that is kept in memory alone (`with_incognito`): no cookie, storage or
//! cache of one request is there for the next, none of the user's web tabs is there, and
//! nothing is written to disk. It is built where the window is at hand (`Scrape::run`,
//! once a frame), outside what the window shows; what it does comes back through a channel,
//! and wakes the window (`Core::wake`).
//!
//! Self-contained (nothing of the app's own is used here): the test of the real view,
//! `tests/webscrape.rs`, takes it in as it is.
use notes_core::web::{Request, allowed_end};
use notes_web::{Browser, Event, Host, Taken, WHOLE_MAX};
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;
use wry::raw_window_handle::HasWindowHandle;

/// How long a view is kept after its request: not at all. A view kept would hold the
/// cookies and storage of the page before for the next, and could show it for the next
/// one where two addresses end at the same page. A view costs little (example.com took
/// 1.1 s in all on macOS).
const KEEP: Duration = Duration::ZERO;

/// The size of the view, in points: what a picture of the window shows.
const WIDTH: u32 = notes_core::web::SHOT_WIDTH;
const HEIGHT: u32 = 800;

/// Where the view is, in the window: left of it and above it, wholly outside what the
/// window shows, whatever its size (the window draws its child views within itself alone).
const OUTSIDE: wry::dpi::LogicalPosition<f64> =
    wry::dpi::LogicalPosition::new(-2.0 * WIDTH as f64, -2.0 * HEIGHT as f64);

/// What the view says where an address gives no page but a download: as on Linux.
const NO_PAGE: &str =
    "The address gave no page to read (a download, or nothing to show); nothing of it is kept.";

/// The script that measures a page for a picture of all of it.
const PAGE_HEIGHT: &str = "Math.max(document.documentElement ? document.documentElement.scrollHeight : 0, document.body ? document.body.scrollHeight : 0)";

/// What the window holds of the web tools: where the view of the request that runs is.
pub struct Scrape {
    slot: Slot,
}

type Slot = Rc<RefCell<Weak<RefCell<Inner>>>>;

/// What the callbacks of a view say, on its channel.
enum Said {
    Loaded(String),
    Value(Result<String, String>),
    /// the height of the page, as the script gave it (JSON)
    Height(String),
    /// the picture, in a form `image` reads (macOS: TIFF, read on the host's own thread)
    Snapped(Result<Vec<u8>, String>),
    /// the page has begun to come: what it is, is known (WebKit: committed)
    Started,
    /// a way the page would go was refused, for this reason of the rules
    Refused(String),
    Failed(String),
}

/// A view and what it is to do, shared by the browser (in the core's host) and the window.
struct Inner {
    /// the request whose view is still to be built by the window
    pending: Option<Request>,
    view: Option<wry::WebView>,
    tx: Sender<Said>,
    rx: Receiver<Said>,
    wake: fn(),
    /// the address the page stood at where its picture was asked for
    shot_from: Option<String>,
    /// the page has begun to come (`PageLoadEvent::Started`: its address is the one it stays
    /// at, its redirects behind it), so that a way refused since is not the page's own
    started: bool,
}

/// The browser on a view: dropped, its view goes with it.
pub struct View(Rc<RefCell<Inner>>);

impl Scrape {
    /// Give the core the host on views of the window. `wake` wakes the window (it is
    /// called from the view's callbacks, which are on the main thread).
    pub fn install(core: &mut notes_core::app::Core, wake: fn()) -> Scrape {
        let slot: Slot = Rc::default();
        let made = slot.clone();
        let start = move || {
            let (tx, rx) = channel();
            let inner = Rc::new(RefCell::new(Inner {
                pending: None,
                view: None,
                tx,
                rx,
                wake,
                shot_from: None,
                started: false,
            }));
            *made.borrow_mut() = Rc::downgrade(&inner);
            Ok(View(inner))
        };
        core.web = Some(Box::new(Host::new(Box::new(start), KEEP)));
        Scrape { slot }
    }

    /// Once a frame, with the window: build the view a request waits for.
    pub fn run(&self, window: &impl HasWindowHandle) {
        let Some(inner) = self.slot.borrow().upgrade() else {
            return;
        };
        let mut inner = inner.borrow_mut();
        let Some(request) = inner.pending.take() else {
            return;
        };
        match build(&request, window, inner.tx.clone(), inner.wake) {
            Ok(view) => {
                silence(&view);
                inner.view = Some(view);
            }
            Err(why) => inner.say(Said::Failed(why)),
        }
    }
}

/// An unseen view of `window` that loads `request`, held to its rules on every way it goes.
fn build(
    request: &Request,
    window: &impl HasWindowHandle,
    tx: Sender<Said>,
    wake: fn(),
) -> Result<wry::WebView, String> {
    let asked = request.clone();
    let (loaded, downloaded, refused) = (tx.clone(), tx.clone(), tx);
    // (outside the window: drawn by the system as a view of it, never seen)
    let bounds = wry::Rect {
        position: OUTSIDE.into(),
        size: wry::dpi::LogicalSize::new(WIDTH, HEIGHT).into(),
    };
    let builder = wry::WebViewBuilder::new()
        .with_incognito(true)
        .with_focused(false)
        .with_bounds(bounds)
        .with_background_throttling(wry::BackgroundThrottlingPolicy::Disabled)
        // (every address the page goes to, by a redirect, a link or a script — and on macOS
        // its frames too; WebView2 tells `wry` of the page's own ways alone)
        .with_navigation_handler(move |to| {
            if matches!(to.as_str(), "about:blank" | "about:srcdoc") {
                return true;
            }
            let why = allowed_end(&asked, &to).err();
            if let Some(why) = why {
                let _ = refused.send(Said::Refused(why));
                wake();
                return false;
            }
            true
        })
        // (a page asks for nothing: no camera, microphone, place, notifications, screen…)
        .with_permission_handler(|_| wry::PermissionResponse::Deny)
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_download_started_handler(move |_, _| {
            let _ = downloaded.send(Said::Failed(NO_PAGE.into()));
            wake();
            false
        })
        .with_on_page_load_handler(move |event, url| {
            let _ = loaded.send(match event {
                wry::PageLoadEvent::Started => Said::Started,
                wry::PageLoadEvent::Finished => Said::Loaded(url),
            });
            wake();
        })
        .with_url(&request.url);
    // (macOS: WebKit's own default, not `wry`'s, which plays everything by itself. Not on
    // Windows: there it is an option of WebView2's environment, which the web tabs share
    // with their default, and a view whose options differ from those of one that runs is
    // refused)
    #[cfg(target_os = "macos")]
    let builder = builder.with_autoplay(false);
    builder.build_as_child(window).map_err(|e| e.to_string())
}

impl Inner {
    fn say(&self, said: Said) {
        let _ = self.tx.send(said);
        (self.wake)();
    }

    /// Run `script`; its value comes back as `then` makes it.
    fn eval(&self, script: &str, then: fn(String) -> Said) {
        let Some(view) = &self.view else {
            return self.say(Said::Failed("there is no page".into()));
        };
        let (tx, wake) = (self.tx.clone(), self.wake);
        let ran = view.evaluate_script_with_callback(script, move |value| {
            let _ = tx.send(then(value));
            wake();
        });
        if let Err(e) = ran {
            self.say(Said::Failed(e.to_string()));
        }
    }

    /// Take the picture: of the view, or of `height` points of the page from its top.
    fn snap(&mut self, height: Option<u32>) {
        let Some(view) = &self.view else {
            return self.say(Said::Snapped(Err("there is no page".into())));
        };
        self.shot_from = view.url().ok();
        if let Err(why) = snap(view, height, self.tx.clone(), self.wake) {
            self.say(Said::Snapped(Err(why)));
        }
    }
}

impl Browser for View {
    fn load(&mut self, request: &Request) {
        let mut inner = self.0.borrow_mut();
        // (a view is for one request: another is built for the next)
        inner.view = None;
        inner.pending = Some(request.clone());
        (inner.wake)();
    }

    fn eval(&mut self, script: &str) {
        self.0.borrow().eval(script, |value| Said::Value(Ok(value)));
    }

    fn shoot(&mut self, whole: bool) {
        if whole {
            self.0.borrow().eval(PAGE_HEIGHT, Said::Height);
        } else {
            self.0.borrow_mut().snap(None);
        }
    }

    fn poll(&mut self) -> Option<Event> {
        let mut inner = self.0.borrow_mut();
        loop {
            let said = inner.rx.try_recv().ok()?;
            return Some(match said {
                Said::Started => {
                    inner.started = true;
                    // (again for the page that came: nothing of it plays)
                    if let Some(view) = &inner.view {
                        silence(view);
                    }
                    continue;
                }
                // (the page itself, on its way before anything of it came: said at once, not
                // at the end of its time. After that it is a frame of the page, or a way of a
                // script, and the page stays where it is)
                Said::Refused(why) if !inner.started => Event::Failed(format!(
                    "it was sent on to an address that is not opened: {why}"
                )),
                Said::Refused(_) => continue,
                Said::Loaded(url) => Event::Loaded { url },
                Said::Value(value) => Event::Value(value),
                Said::Failed(why) => Event::Failed(why),
                Said::Height(json) => {
                    let height = serde_json::from_str::<f64>(&json).unwrap_or(0.0);
                    // (at least the view's, at most what a picture may be)
                    let height = (height.ceil() as u32).clamp(HEIGHT, WHOLE_MAX);
                    inner.snap(Some(height));
                    continue;
                }
                Said::Snapped(shot) => {
                    let now = inner.view.as_ref().and_then(|v| v.url().ok());
                    let from = inner.shot_from.take();
                    Event::Shot(shot.and_then(|bytes| {
                        match (now, from) {
                            (Some(url), Some(from)) if url == from => Ok(Taken { url, bytes }),
                            _ => Err(
                                "the page went on to another address while its picture was taken"
                                    .into(),
                            ),
                        }
                    }))
                }
            });
        }
    }
}

/// No sound or film of the page plays (macOS: WebKit suspends all of its playback; the
/// setting of `wry`'s `with_autoplay` leaves WebKit's default, which plays). Where WebKit
/// has no such call (before macOS 12), a page's sound may play.
#[cfg(target_os = "macos")]
fn silence(view: &wry::WebView) {
    use objc2_foundation::NSObjectProtocol;
    use wry::WebViewExtMacOS;
    let web = view.webview();
    if web.respondsToSelector(objc2::sel!(setAllMediaPlaybackSuspended:completionHandler:)) {
        unsafe { web.setAllMediaPlaybackSuspended_completionHandler(true, None) };
    }
}

/// On Windows the permission of autoplay is denied, and nothing more is done: a page's
/// sound may play (untried).
#[cfg(target_os = "windows")]
fn silence(_: &wry::WebView) {}

/// The picture of `view`, given on `tx` (macOS: WebKit's snapshot, as TIFF). `height`: of
/// that many points of the page from its top, else of the view. 1 pixel a point, whatever
/// the screen: `WIDTH` pixels wide.
#[cfg(target_os = "macos")]
fn snap(
    view: &wry::WebView,
    height: Option<u32>,
    tx: Sender<Said>,
    wake: fn(),
) -> Result<(), String> {
    use objc2_app_kit::NSImage;
    use objc2_foundation::{NSError, NSNumber};
    use objc2_web_kit::WKSnapshotConfiguration;
    use wry::WebViewExtMacOS;
    let web = view.webview();
    let mtm = objc2::MainThreadMarker::new().ok_or("not on the main thread")?;
    // (the snapshot's width is in points: on a screen of 2 pixels a point, half of it)
    let scale = web.window().map_or(1.0, |w| w.backingScaleFactor());
    // (WebKit draws a page only near what its view shows: for all of it, the view is made
    // as tall as the page — outside the window still — and the picture is of the view.
    // It is not made smaller again: it goes with its request)
    if let Some(height) = height {
        let bounds = wry::Rect {
            position: OUTSIDE.into(),
            size: wry::dpi::LogicalSize::new(WIDTH, height).into(),
        };
        view.set_bounds(bounds).map_err(|e| e.to_string())?;
    }
    let config = unsafe { WKSnapshotConfiguration::new(mtm) };
    unsafe {
        config.setSnapshotWidth(Some(&NSNumber::new_f64(WIDTH as f64 / scale)));
        config.setAfterScreenUpdates(true);
    }
    let done = block2::RcBlock::new(move |image: *mut NSImage, error: *mut NSError| {
        // (the pixels as they are, uncompressed: read and made small on the host's thread
        // of its own, `notes_web::picture::fit`, through `image`'s TIFF of the app's build;
        // nothing here encodes on the window's thread)
        let shot = match (unsafe { image.as_ref() }, unsafe { error.as_ref() }) {
            (Some(image), _) => image
                .TIFFRepresentation()
                .map(|tiff| tiff.to_vec())
                .ok_or_else(|| "WebKit's picture could not be read".to_string()),
            (None, Some(error)) => Err(error.localizedDescription().to_string()),
            (None, None) => Err("WebKit gave no picture".into()),
        };
        let _ = tx.send(Said::Snapped(shot));
        wake();
    });
    unsafe { web.takeSnapshotWithConfiguration_completionHandler(Some(&config), &done) };
    Ok(())
}

/// The same on Windows: WebView2's DevTools call `Page.captureScreenshot`, beyond the view
/// where all of the page is asked for.
// (never compiled nor run: no Windows was at hand when it was written, and its first build
// is its check. To try there before it is called supported: that a view outside the
// window loads, runs its timers and is captured, and whether a page's sound plays)
#[cfg(target_os = "windows")]
fn snap(
    view: &wry::WebView,
    height: Option<u32>,
    tx: Sender<Said>,
    wake: fn(),
) -> Result<(), String> {
    use base64::Engine;
    use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
    use windows_core::HSTRING;
    use wry::WebViewExtWindows;
    let params = match height {
        Some(height) => format!(
            r#"{{"format":"png","captureBeyondViewport":true,"clip":{{"x":0,"y":0,"width":{WIDTH},"height":{height},"scale":1}}}}"#
        ),
        None => r#"{"format":"png"}"#.to_string(),
    };
    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
        move |result, json: String| {
            let png = result.map_err(|e| e.to_string()).and_then(|()| {
                let value: serde_json::Value =
                    serde_json::from_str(&json).map_err(|e| e.to_string())?;
                let data = value["data"].as_str().ok_or("WebView2 gave no picture")?;
                base64::engine::general_purpose::STANDARD
                    .decode(data)
                    .map_err(|e| e.to_string())
            });
            let _ = tx.send(Said::Snapped(png));
            wake();
            Ok(())
        },
    ));
    unsafe {
        let web = view
            .controller()
            .CoreWebView2()
            .map_err(|e| e.to_string())?;
        web.CallDevToolsProtocolMethod(
            &HSTRING::from("Page.captureScreenshot"),
            &HSTRING::from(params),
            &handler,
        )
        .map_err(|e| e.to_string())
    }
}
