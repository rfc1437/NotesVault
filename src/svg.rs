//! SVG pictures (PERFPLAN step 2.4): rasterised on a thread of the pool (`loads`), at a size
//! rounded up to coarse steps and drawn scaled down to the size the picture is shown at, so a
//! resize rasterises nothing in its frames and at most once per step on a thread. The step
//! above the one shown is rasterised too, ahead: a picture made larger bit by bit is never
//! drawn from a raster smaller than it is shown. Until its pixels are there a picture takes
//! the room of its own size (R5, R6), read in the frame from its root element where that
//! alone settles it, else on a thread (meanwhile it is a picture whose bytes still come).
//!
//! It is a texture loader of egui, tried before egui's own (`install`): every `egui::Image`
//! of an `.svg` goes through it, wherever it is shown (a note, the agent, a tab of its own,
//! a canvas, a cover), with egui's rules for its size and place; `Context::forget_image`
//! (a file changed, read again) drops what it holds of the file.
use crate::loads::Load;
use crate::seen::Seen;
use eframe::egui::{
    self, ColorImage, TextureHandle, TextureOptions, Vec2,
    load::{BytesPoll, LoadError, SizeHint, SizedTexture, TextureLoadResult, TexturePoll},
};
use resvg::{tiny_skia, usvg};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// The widths a picture is rasterised at: `⌈2^(k / STEPS)⌉` pixels, a quarter of an octave
/// apart (each some 19 % wider than the one before). A picture is shown at most that much
/// smaller than its raster (more only while the raster of its own step is made).
const STEPS: f32 = 4.0;

/// The rasters made and no longer shown (drawn in none of the last two passes of any window)
/// are kept up to this many bytes, the latest drawn first: a picture shown again (its tab
/// again, a width of before) is not rasterised again. What is shown is not counted.
const KEEP_HIDDEN: usize = 64 << 20;

/// How far into a picture its root element is looked for in the frame (past it, its size is
/// read on a thread).
const HEAD_MAX: usize = 64 << 10;

/// egui's picture loaders and this one, which takes the `.svg` pictures.
pub fn install(ctx: &egui::Context) {
    egui_extras::install_image_loaders(ctx);
    add(ctx, Svgs::default());
}

/// Add `svgs` to the loaders of `ctx` (once), and let it know when a pass of a window ends.
fn add(ctx: &egui::Context, svgs: Svgs) {
    if ctx.is_loader_installed(Svgs::ID) {
        return;
    }
    let svgs = Arc::new(svgs);
    ctx.add_texture_loader(svgs.clone());
    ctx.on_end_pass(
        "svg rasters",
        Arc::new(move |ui: &mut egui::Ui| svgs.pass_ended(ui.ctx())),
    );
}

/// The SVG pictures shown, by address and texture options.
pub struct Svgs {
    state: Mutex<State>,
    /// `KEEP_HIDDEN` (a test keeps less)
    keep_hidden: usize,
}

impl Default for Svgs {
    fn default() -> Self {
        Svgs {
            state: Mutex::default(),
            keep_hidden: KEEP_HIDDEN,
        }
    }
}

#[derive(Default)]
struct State {
    /// passes ended, of all windows: the order in which rasters were last drawn
    ended: u64,
    pictures: HashMap<(String, TextureOptions), Picture>,
    /// the windows of their own (immediate viewports, run within a pass of the main window)
    /// and the pass of the main window their last pass ran in
    windows: HashMap<egui::ViewportId, u64>,
}

struct Picture {
    bytes: egui::load::Bytes,
    size: Size,
    /// by width and height in pixels
    rasters: HashMap<[u32; 2], Raster>,
    seen: Seen,
    /// the sizes it was asked for at, and when: in a window, a size not asked for in its pass
    /// before while another was is the size a resize changed to
    sizes: Vec<(SizeHint, Seen)>,
}

/// The size of a picture in points, as egui's SVG loader gives it.
enum Size {
    /// from its root element alone (`certain_size`), or from a raster made
    Known(Vec2),
    /// read from the whole picture on a thread (`whole_size`)
    Reading(Load<Result<Vec2, String>>),
    /// it cannot be read: why
    Unreadable(String),
}

struct Raster {
    made: Made,
    /// drawn, or waited for to be drawn
    seen: Seen,
    /// made ahead of a size a resize changed to (`Seen::now`: in the last pass of the window)
    ahead: Seen,
    /// ever drawn
    used: bool,
    /// `State::ended` when it was last drawn or made ahead
    drawn: u64,
}

enum Made {
    Coming(Load<Result<ColorImage, String>>),
    Ready(TextureHandle),
    Failed(String),
}

impl Svgs {
    pub const ID: &'static str = egui::generate_loader_id!(Svgs);

    /// A pass of the window of `ctx` ended: what is no longer shown (drawn in neither of the
    /// last two passes of the window it was drawn in) goes. A raster not made yet, or one
    /// that failed, at once (one not begun is not made), unless it is made ahead of a resize
    /// still going on; a raster made ahead and never drawn once the resize stopped (a pass of
    /// the window without a size changed); a raster made and not drawn now (made ahead or
    /// drawn before) once it is beyond the bytes kept of those (`KEEP_HIDDEN`, which those
    /// made ahead count toward), the latest drawn last; a picture with no raster left.
    ///
    /// Kept outside that bound is only what a mark of a recent pass keeps: drawn in the
    /// window's last two passes, or made ahead in its last. A pass that leaves such a mark
    /// to lapse at the end of the next (made ahead in this pass; drawn in the one before and
    /// not in this) asks egui for that next pass, so the mark lapses also where nothing else
    /// would repaint the window: at rest, what is held is what is drawn and at most
    /// `KEEP_HIDDEN` more.
    fn pass_ended(&self, ctx: &egui::Context) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.ended += 1;
        let mut hidden = vec![];
        // A window of its own runs within a pass of the main window; one that did not run in
        // this pass of it is closed, and egui forgets it only after this pass: what it drew
        // is let go of (it counts no pass) in the next, which is asked for, so it comes under
        // the bound also where nothing else would repaint the main window.
        let main = ctx.cumulative_pass_nr_for(egui::ViewportId::ROOT);
        let mut repaint = if ctx.viewport_id() == egui::ViewportId::ROOT {
            let open = state.windows.len();
            state.windows.retain(|_, pass| *pass == main);
            state.windows.len() < open
        } else {
            state.windows.insert(ctx.viewport_id(), main);
            false
        };
        for (key, pic) in &mut state.pictures {
            pic.sizes.retain_mut(|(_, seen)| seen.shown(ctx));
            pic.rasters.retain(|px, r| {
                if r.seen.shown(ctx) {
                    repaint |= r.seen.before(ctx);
                    return true;
                }
                let ahead = r.ahead.now(ctx);
                repaint |= ahead && r.ahead.here(ctx);
                match r.made {
                    Made::Ready(_) if ahead || r.used => {
                        hidden.push((ahead, r.drawn, key.clone(), *px));
                        true
                    }
                    Made::Coming(_) => ahead,
                    Made::Ready(_) | Made::Failed(_) => false,
                }
            });
        }
        if repaint {
            ctx.request_repaint();
        }
        // (one made ahead of a resize going on counts, first, but goes only once that stopped:
        // else it would be made again in the next frame)
        hidden.sort_by_key(|h| std::cmp::Reverse((h.0, h.1)));
        let mut kept = 0;
        for (ahead, _, key, px) in hidden {
            kept += px[0] as usize * px[1] as usize * 4;
            if kept > self.keep_hidden
                && !ahead
                && let Some(pic) = state.pictures.get_mut(&key)
            {
                pic.rasters.remove(&px);
            }
        }
        state
            .pictures
            .retain(|_, pic| pic.seen.shown(ctx) || !pic.rasters.is_empty());
    }
}

impl egui::load::TextureLoader for Svgs {
    fn id(&self) -> &str {
        Self::ID
    }

    fn load(
        &self,
        ctx: &egui::Context,
        uri: &str,
        options: TextureOptions,
        hint: SizeHint,
    ) -> TextureLoadResult {
        if !egui::load::has_extension(uri, "svg") {
            return Err(LoadError::NotSupported);
        }
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let ended = state.ended;
        let key = (uri.to_owned(), options);
        let pic = match state.pictures.entry(key) {
            std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => match ctx.try_load_bytes(uri)? {
                BytesPoll::Pending { size } => return Ok(TexturePoll::Pending { size }),
                BytesPoll::Ready { bytes, .. } => v.insert(Picture {
                    size: match certain_size(&bytes) {
                        Some(size) => Size::Known(size),
                        None => {
                            let bytes = bytes.clone();
                            Size::Reading(Load::start(ctx, move || whole_size(&bytes)))
                        }
                    },
                    bytes,
                    rasters: HashMap::new(),
                    seen: Seen::default(),
                    sizes: vec![],
                }),
            },
        };
        pic.seen.mark(ctx);
        // what was read and rasterised since
        if let Size::Reading(load) = &mut pic.size
            && let Some(done) = load.poll(|| Err("the picture could not be read".into()))
        {
            pic.size = match std::mem::replace(done, Err(String::new())) {
                Ok(size) => Size::Known(size),
                Err(e) => Size::Unreadable(e),
            };
        }
        for r in pic.rasters.values_mut() {
            if let Made::Coming(load) = &mut r.made
                && let Some(done) = load.poll(|| Err("the picture could not be drawn".into()))
            {
                r.made = match std::mem::replace(done, Err(String::new())) {
                    Ok(image) => {
                        pic.size = Size::Known(image.source_size);
                        Made::Ready(ctx.load_texture(uri, image, options))
                    }
                    Err(e) => Made::Failed(e),
                };
            }
        }
        let size = match &pic.size {
            Size::Known(size) => *size,
            // (as egui's loaders say of a picture whose bytes still come)
            Size::Reading(_) => return Ok(TexturePoll::Pending { size: None }),
            Size::Unreadable(e) => return Err(LoadError::Loading(e.clone())),
        };
        // a size not asked for in this window's pass before (nor yet in this one), while
        // another was: the size a resize changed to
        let asked = |seen: &Seen| seen.before(ctx) || seen.going_on(ctx);
        let resized = !pic.sizes.iter().any(|(h, seen)| *h == hint && asked(seen))
            && pic
                .sizes
                .iter()
                .any(|(h, seen)| *h != hint && seen.before(ctx));
        match pic.sizes.iter_mut().find(|(h, _)| *h == hint) {
            Some((_, seen)) => seen.mark(ctx),
            None => {
                let mut seen = Seen::default();
                seen.mark(ctx);
                pic.sizes.push((hint, seen));
            }
        }
        let max_side = ctx.input(|i| i.max_texture_side) as f32;
        let want = pixels(hint, size, max_side, 0);
        // the raster of this step; while the picture is resized, that of the step above too,
        // ahead (a picture at rest has one raster)
        make(ctx, pic, want, ended).seen.mark(ctx);
        if resized {
            let above = pixels(hint, size, max_side, 1);
            if above != want {
                let r = make(ctx, pic, above, ended);
                r.ahead.mark(ctx);
                r.drawn = ended;
            }
        }
        let r = pic.rasters.get_mut(&want).expect("made above");
        if matches!(r.made, Made::Ready(_)) {
            r.used = true;
            r.drawn = ended;
        }
        match &pic.rasters[&want].made {
            Made::Ready(t) => {
                return Ok(TexturePoll::Ready {
                    texture: SizedTexture::new(t.id(), size),
                });
            }
            Made::Failed(e) => return Err(LoadError::Loading(e.clone())),
            Made::Coming(_) => {}
        }
        // While it is made (a size more than a step from the one before: a sidebar opened,
        // the window made full-screen; or shown again after it was let go of), the raster of
        // the nearest width there is, at least as wide where there is one: the picture stays
        // where and as large as it is, rather than gone. None: the room of its own size.
        let other = pic
            .rasters
            .iter_mut()
            .filter(|(_, r)| matches!(r.made, Made::Ready(_)))
            .min_by_key(|(px, _)| (px[0] < want[0], px[0].abs_diff(want[0])));
        match other {
            Some((_, r)) => {
                r.seen.mark(ctx);
                r.used = true;
                r.drawn = ended;
                let Made::Ready(t) = &r.made else {
                    unreachable!("only made rasters are taken")
                };
                Ok(TexturePoll::Ready {
                    texture: SizedTexture::new(t.id(), size),
                })
            }
            None => Ok(TexturePoll::Pending { size: Some(size) }),
        }
    }

    fn forget(&self, uri: &str) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.pictures.retain(|(u, _), _| u != uri);
    }

    fn forget_all(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.pictures.clear();
    }

    fn byte_size(&self) -> usize {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state
            .pictures
            .values()
            .flat_map(|pic| pic.rasters.values())
            .map(|r| match &r.made {
                Made::Ready(t) => t.byte_size(),
                _ => 0,
            })
            .sum()
    }
}

/// The width a picture `px` pixels wide is rasterised at: the step at or above it, a whole
/// number of pixels (`⌈2^(k / STEPS)⌉`).
pub(crate) fn step(px: f32) -> f32 {
    let px = px.max(1.0);
    let k = (px.log2() * STEPS).ceil();
    let at = |k: f32| 2f32.powf(k / STEPS).ceil();
    // (`⌈2^(k / STEPS)⌉` itself may lie above `2^(k / STEPS)`: its own step)
    if at(k - 1.0) >= px {
        at(k - 1.0)
    } else {
        at(k)
    }
}

/// The step `up` steps above the one at or above `px`.
fn step_up(px: f32, up: u32) -> f32 {
    (0..up).fold(step(px), |s, _| step(s + 1.0))
}

/// The raster of `pic` of `px`, begun on a worker if there is none.
fn make<'a>(ctx: &egui::Context, pic: &'a mut Picture, px: [u32; 2], ended: u64) -> &'a mut Raster {
    pic.rasters.entry(px).or_insert_with(|| {
        #[cfg(test)]
        notes_core::test_hooks::bump(&notes_core::test_hooks::SVG_JOBS);
        let bytes = pic.bytes.clone();
        Raster {
            made: Made::Coming(Load::start(ctx, move || raster(&bytes, px))),
            seen: Seen::default(),
            ahead: Seen::default(),
            used: false,
            drawn: ended,
        }
    })
}

/// The pixels a picture of `size` (points) asked for at `hint` is rasterised at, `up` steps
/// above its own: the size egui's SVG loader rasterised it at
/// (`egui_extras::image::load_svg_bytes_with_size`), its width made a step; its height
/// follows from the picture's proportions (where egui keeps them; where it stretches the
/// picture to a size, its height is made a step too). So all sizes of a step are one
/// raster. No side is longer than `max_side` (the longest texture the window holds, which
/// egui's loader would have failed on).
fn pixels(hint: SizeHint, size: Vec2, max_side: f32, up: u32) -> [u32; 2] {
    let (exact, kept) = match hint {
        SizeHint::Size {
            width,
            height,
            maintain_aspect_ratio: true,
        } => {
            let s = size * (width as f32 / size.x);
            let fit = if s.y > height as f32 {
                s * (height as f32 / s.y)
            } else {
                s
            };
            (fit, true)
        }
        SizeHint::Size { width, height, .. } => (Vec2::new(width as f32, height as f32), false),
        SizeHint::Height(h) => (size * (h as f32 / size.y), true),
        SizeHint::Width(w) => (size * (w as f32 / size.x), true),
        SizeHint::Scale(scale) => (size * scale.into_inner(), true),
    };
    let wide = step_up(exact.x.round(), up);
    let high = if kept {
        wide * size.y / size.x
    } else {
        step_up(exact.y.round(), up)
    };
    let fit = (max_side / wide.max(high)).min(1.0);
    [
        (wide * fit).round().max(1.0) as u32,
        (high * fit).round().max(1.0) as u32,
    ]
}

/// The size of the picture `bytes` hold, in points, where its root element alone settles it
/// (a `viewBox`, or a `width` and a `height` that are no percentages): read from that element
/// by the SVG reader's rules, without the drawing (no text laid out, no file it names
/// opened, nothing rasterised, only the first `HEAD_MAX` bytes looked at). Else `None`: the
/// reader takes it from what the picture draws, and `whole_size` reads it on a thread.
pub(crate) fn certain_size(bytes: &[u8]) -> Option<Vec2> {
    let head = root_element(&bytes[..bytes.len().min(HEAD_MAX)])?;
    let doc = usvg::roxmltree::Document::parse_with_options(
        &head,
        usvg::roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .ok()?;
    let root = doc.root_element();
    let view_box = root.attribute("viewBox").is_some_and(|v| {
        let n: Vec<f32> = v
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|n| !n.is_empty())
            .filter_map(|n| n.parse().ok())
            .collect();
        n.len() == 4 && n[2] > 0.0 && n[3] > 0.0
    });
    // Each length absent (with a viewBox: then it follows from it) or one in an absolute unit;
    // a relative one (em, ex, %), `auto` or anything else: read whole on the worker.
    let absolute = |a: &str| {
        let v = root.attribute(a)?.trim();
        let unit = v.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        let known = ["", "px", "pt", "pc", "mm", "cm", "in"].contains(&&v[unit.len()..]);
        Some(known && unit.parse::<f32>().is_ok_and(|n| n.is_finite() && n > 0.0))
    };
    let lengths = [absolute("width"), absolute("height")];
    let settled = if view_box {
        lengths.iter().all(|l| l.unwrap_or(true))
    } else {
        lengths.iter().all(|l| l.unwrap_or(false))
    };
    if !settled {
        return None;
    }
    let tree = usvg::Tree::from_str(&head, &usvg::Options::default()).ok()?;
    Some(Vec2::new(tree.size().width(), tree.size().height()))
}

/// The size of the picture `bytes` hold, read whole (on a thread of the pool), with what it
/// draws: as a raster finds it.
pub(crate) fn whole_size(bytes: &[u8]) -> Result<Vec2, String> {
    let tree = usvg::Tree::from_data(bytes, &options()).map_err(|e| e.to_string())?;
    Ok(Vec2::new(tree.size().width(), tree.size().height()))
}

/// What stands before the root element of `bytes` (the XML declaration, comments, the
/// DOCTYPE with its entities) and that element without its content, closed.
fn root_element(bytes: &[u8]) -> Option<String> {
    let find = |hay: &[u8], what: &[u8]| hay.windows(what.len()).position(|w| w == what);
    let mut at = 0;
    loop {
        let start = at + bytes[at..].iter().position(|&b| b == b'<')?;
        let tag = &bytes[start..];
        let skip = if tag.starts_with(b"<?") {
            find(tag, b"?>")? + 2
        } else if tag.starts_with(b"<!--") {
            find(tag, b"-->")? + 3
        } else if tag.starts_with(b"<!") {
            let end = find(tag, b">")?;
            if tag[..end].contains(&b'[') {
                let close = find(tag, b"]")?;
                close + find(&tag[close..], b">")? + 1
            } else {
                end + 1
            }
        } else {
            let name_end = 1 + tag[1..]
                .iter()
                .position(|&b| b.is_ascii_whitespace() || b == b'/' || b == b'>')?;
            let mut quote = None;
            for (i, &b) in tag.iter().enumerate() {
                match (quote, b) {
                    (None, b'"' | b'\'') => quote = Some(b),
                    (Some(q), b) if b == q => quote = None,
                    (None, b'>') => {
                        let head = std::str::from_utf8(&bytes[..start + i]).ok()?;
                        let name = std::str::from_utf8(&tag[1..name_end]).ok()?;
                        return Some(match head.strip_suffix('/') {
                            Some(open) => format!("{open}/>"),
                            None => format!("{head}></{name}>"),
                        });
                    }
                    _ => {}
                }
            }
            return None;
        };
        at = start + skip;
    }
}

/// How the pictures are read: with the fonts of the system, read once (on the first
/// thread that reads a picture), as egui's SVG loader reads them (`svg_text`).
fn options() -> usvg::Options<'static> {
    static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    let fontdb = FONTS
        .get_or_init(|| {
            let mut fonts = usvg::fontdb::Database::new();
            fonts.load_system_fonts();
            Arc::new(fonts)
        })
        .clone();
    usvg::Options {
        fontdb,
        ..usvg::Options::default()
    }
}

/// The picture `bytes` hold, rasterised `px` pixels wide and high (on a thread of the pool).
fn raster(bytes: &[u8], [w, h]: [u32; 2]) -> Result<ColorImage, String> {
    #[cfg(test)]
    notes_core::test_hooks::bump(&notes_core::test_hooks::SVG_RASTERS);
    let tree = usvg::Tree::from_data(bytes, &options()).map_err(|e| e.to_string())?;
    let size = Vec2::new(tree.size().width(), tree.size().height());
    let mut pixmap = tiny_skia::Pixmap::new(w, h)
        .ok_or_else(|| format!("Failed to create SVG Pixmap of size {w}x{h}"))?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(w as f32 / size.x, h as f32 / size.y),
        &mut pixmap.as_mut(),
    );
    Ok(
        ColorImage::from_rgba_premultiplied([w as usize, h as usize], pixmap.data())
            .with_source_size(size),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use notes_core::test_hooks::Work;

    /// a picture of 100 × 50 points
    const WIDE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50"><rect width="100" height="50" fill="#38c"/></svg>"##;

    /// A window with egui's loaders and this one (keeping `keep_hidden` bytes of rasters not
    /// shown), and the pictures `bytes` by their addresses.
    fn window(keep_hidden: usize, pictures: &[(&str, &'static [u8])]) -> egui::Context {
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        add(
            &ctx,
            Svgs {
                keep_hidden,
                ..Svgs::default()
            },
        );
        for (uri, bytes) in pictures {
            ctx.include_bytes(uri.to_string(), *bytes);
        }
        ctx
    }

    /// A frame of 2000 × 2000 points that `add`s what it shows: the rectangles it painted
    /// pictures into, with the size in pixels of each one's texture.
    fn frame(
        ctx: &egui::Context,
        mut add: impl FnMut(&mut egui::Ui),
    ) -> Vec<(egui::Rect, [usize; 2])> {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::splat(2000.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| add(ui));
        out.textures_delta.clear();
        let mut drawn = vec![];
        for s in &out.shapes {
            if let egui::Shape::Rect(r) = &s.shape
                && let Some(b) = &r.brush
                && let Some(meta) = ctx.tex_manager().read().meta(b.fill_texture_id)
            {
                drawn.push((r.rect, meta.size));
            }
        }
        drawn
    }

    /// A picture `w` points wide at most, as tall as its proportions make it (as a note shows
    /// one): the rectangle it took.
    fn picture(ui: &mut egui::Ui, uri: &str, w: f32) -> egui::Rect {
        ui.add(egui::Image::new(uri.to_string()).fit_to_exact_size(Vec2::new(w, f32::INFINITY)))
            .rect
    }

    /// Before its pixels are there, a picture takes the room of its own size (the text below
    /// it does not move when they come: R5, R6); then it is drawn in that room.
    #[test]
    fn a_picture_has_its_room_before_its_pixels() {
        let ctx = window(KEEP_HIDDEN, &[("bytes://a.svg", WIDE)]);
        let gate = crate::loads::hold();
        let mut at = egui::Rect::NOTHING;
        let drawn = frame(&ctx, |ui| at = picture(ui, "bytes://a.svg", 300.0));
        assert_eq!((at.size(), drawn.len()), (Vec2::new(300.0, 150.0), 0));
        gate.release();
        crate::loads::settle();
        let drawn = frame(&ctx, |ui| at = picture(ui, "bytes://a.svg", 300.0));
        assert_eq!(at.size(), Vec2::new(300.0, 150.0));
        assert_eq!(drawn.iter().map(|d| d.0).collect::<Vec<_>>(), [at]);
    }

    /// Widths within one step are drawn from the raster of that step, scaled down to them, and
    /// while the picture is resized the raster of the step above is made ahead: a picture made larger bit by bit is never
    /// drawn from a raster narrower than it is shown, nor rasterised in a frame; once per step
    /// on a thread. Made smaller again, the rasters of before are drawn.
    #[test]
    fn a_picture_made_larger_is_never_drawn_from_a_smaller_raster() {
        let ctx = window(KEEP_HIDDEN, &[("bytes://a.svg", WIDE)]);
        // (the steps around 300 pixels: 256, 305, 363)
        assert_eq!(
            (step(256.0), step(257.0), step(305.0), step(306.0)),
            (256.0, 305.0, 305.0, 363.0)
        );
        frame(&ctx, |ui| {
            picture(ui, "bytes://a.svg", 260.0);
        });
        crate::loads::settle();
        let before = Work::now();
        let mut steps = vec![];
        for w in 260..=700 {
            let w = w as f32;
            let mut at = egui::Rect::NOTHING;
            let drawn = frame(&ctx, |ui| at = picture(ui, "bytes://a.svg", w));
            assert_eq!(at.size(), Vec2::new(w, w / 2.0));
            let [(rect, px)] = drawn[..] else {
                panic!("{w}: drawn {drawn:?}")
            };
            assert_eq!(rect, at);
            assert!(px[0] as f32 >= w, "{w}: drawn from {px:?}");
            assert_eq!(
                px,
                [step(w) as usize, (step(w) / 2.0).round() as usize],
                "{w}"
            );
            steps.push(px[0]);
            // (each raster is waited for as a frame of the window would, a little later)
            crate::loads::settle();
        }
        steps.dedup();
        let work = before.since();
        // (the first, of 305 pixels, was begun before; the one above the last ahead)
        assert_eq!(work.svg_jobs, steps.len(), "{steps:?}");
        assert_eq!(work.svg_rasters, 0);
        let before = Work::now();
        for w in (260..700).rev().step_by(7) {
            let w = w as f32;
            let drawn = frame(&ctx, |ui| {
                picture(ui, "bytes://a.svg", w);
            });
            assert_eq!(drawn[0].1[0], step(w) as usize, "{w}");
        }
        assert_eq!(before.since().svg_jobs, 0, "the rasters of before");
    }

    /// All sizes within a step are one raster, its height from the picture's proportions:
    /// bound by the width or by the height.
    #[test]
    fn one_step_is_one_raster() {
        let rasters = |sizes: &mut dyn Iterator<Item = SizeHint>, size: Vec2| {
            let mut px: Vec<_> = sizes.map(|h| pixels(h, size, 8192.0, 0)).collect();
            px.dedup();
            px
        };
        let wide = Vec2::new(800.0, 400.0);
        assert_eq!(
            rasters(&mut (417..=431).map(SizeHint::Width), wide),
            [[431, 216]]
        );
        let tall = Vec2::new(300.0, 900.0);
        let high = |h| SizeHint::Size {
            width: 2000,
            height: h,
            maintain_aspect_ratio: true,
        };
        assert_eq!(rasters(&mut (701..=703).map(high), tall), [[256, 768]]);
        assert_eq!(
            rasters(&mut (701..=703).map(SizeHint::Height), tall),
            [[256, 768]]
        );
    }

    /// A size more than a step from the one before at once (a sidebar opened): while its
    /// raster is made, the picture is drawn from the nearest it has, in its place, not gone.
    #[test]
    fn a_jump_in_size_draws_the_raster_there_is_meanwhile() {
        let ctx = window(KEEP_HIDDEN, &[("bytes://a.svg", WIDE)]);
        frame(&ctx, |ui| {
            picture(ui, "bytes://a.svg", 260.0);
        });
        crate::loads::settle();
        let gate = crate::loads::hold();
        let mut at = egui::Rect::NOTHING;
        let drawn = frame(&ctx, |ui| at = picture(ui, "bytes://a.svg", 500.0));
        assert_eq!(drawn, [(at, [305, 153])], "the widest there is");
        gate.release();
        crate::loads::settle();
        let drawn = frame(&ctx, |ui| at = picture(ui, "bytes://a.svg", 500.0));
        assert_eq!(drawn, [(at, [512, 256])]);
    }

    /// A picture whose size its root element does not settle (no `viewBox`, no absolute width
    /// and height: the reader takes it from what is drawn) is read on a thread, and is
    /// meanwhile one whose bytes still come; then it has its room, and the raster that comes
    /// has the size of that room.
    #[test]
    fn a_size_the_root_does_not_settle_is_read_on_a_thread() {
        let uncertain: &'static [u8] =
            br##"<svg xmlns="http://www.w3.org/2000/svg"><rect width="400" height="100"/></svg>"##;
        assert_eq!(certain_size(uncertain), None);
        let ctx = window(KEEP_HIDDEN, &[("bytes://u.svg", uncertain)]);
        let gate = crate::loads::hold();
        let at = |ui: &mut egui::Ui| {
            egui::Image::new("bytes://u.svg")
                .fit_to_exact_size(Vec2::new(300.0, f32::INFINITY))
                .load_for_size(ui.ctx(), Vec2::splat(2000.0))
                .ok()
                .map(|t| (t.size(), t.texture_id().is_some()))
        };
        let mut seen = None;
        frame(&ctx, |ui| seen = at(ui));
        assert_eq!(seen, Some((None, false)), "as one whose bytes still come");
        drop(gate);
        crate::loads::settle();
        let gate = crate::loads::hold();
        frame(&ctx, |ui| seen = at(ui));
        assert_eq!(seen, Some((Some(Vec2::new(400.0, 100.0)), false)));
        drop(gate);
        crate::loads::settle();
        let mut rect = egui::Rect::NOTHING;
        let drawn = frame(&ctx, |ui| rect = picture(ui, "bytes://u.svg", 300.0));
        assert_eq!(rect.size(), Vec2::new(300.0, 75.0));
        assert_eq!(drawn.len(), 1);
    }

    /// A picture shown in the window of a popped-out tab is drawn there, also where the main
    /// window ran many more passes before that window was opened (egui counts the passes of
    /// each window apart), and with another such window open.
    #[test]
    fn a_picture_in_a_window_of_its_own_is_drawn() {
        let ctx = window(
            KEEP_HIDDEN,
            &[("bytes://a.svg", WIDE), ("bytes://b.svg", WIDE)],
        );
        let (one, two) = (
            egui::ViewportId::from_hash_of("one"),
            egui::ViewportId::from_hash_of("two"),
        );
        let ready = |ui: &mut egui::Ui, uri: &str| {
            matches!(
                egui::Image::new(uri.to_string())
                    .fit_to_exact_size(Vec2::new(300.0, f32::INFINITY))
                    .load_for_size(ui.ctx(), Vec2::splat(2000.0)),
                Ok(TexturePoll::Ready { .. })
            )
        };
        for _ in 0..30 {
            crate::seen::frame(&ctx, &mut |_| {}, &mut [])
                .textures_delta
                .clear();
        }
        let (mut a, mut b) = (false, false);
        for _ in 0..3 {
            let gate = crate::loads::hold();
            for _ in 0..3 {
                crate::seen::frame(
                    &ctx,
                    &mut |_| {},
                    &mut [
                        (one, &mut |ui| a = ready(ui, "bytes://a.svg")),
                        (two, &mut |ui| b = ready(ui, "bytes://b.svg")),
                    ],
                )
                .textures_delta
                .clear();
            }
            drop(gate);
            crate::loads::settle();
        }
        assert_eq!((a, b), (true, true));
    }

    /// What a window of its own drew comes under the bound once that window is closed, in the
    /// passes egui is asked for: none of it is drawn any more.
    #[test]
    fn what_a_closed_window_drew_comes_under_the_bound() {
        let ctx = window(0, &[("bytes://a.svg", WIDE)]);
        let one = egui::ViewportId::from_hash_of("one");
        let run = |windows: &mut [crate::seen::Window<'_>]| {
            crate::seen::frame(&ctx, &mut |_| {}, windows)
                .textures_delta
                .clear();
            crate::loads::settle();
        };
        for _ in 0..5 {
            run(&mut []);
        }
        for _ in 0..3 {
            run(&mut [(one, &mut |ui| {
                picture(ui, "bytes://a.svg", 300.0);
            })]);
        }
        assert!(held(&ctx) > 0, "drawn in its window");
        // (closed: the main window no longer shows it)
        run(&mut []);
        let mut asked = 0;
        while ctx.has_requested_repaint_for(&egui::ViewportId::ROOT) {
            asked += 1;
            assert!(asked < 10, "repainted without end");
            run(&mut []);
        }
        assert_eq!(held(&ctx), 0, "after {asked} passes asked for");
    }

    /// Shown through this loader, a picture takes the size and place it took through egui's
    /// own, whichever way it is sized (as a note, a tab, a cover, a canvas size it), and its
    /// raster is at least as large as it is drawn and at most a step larger.
    #[test]
    fn a_picture_is_drawn_where_and_as_large_as_before() {
        let tall: &'static [u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 30 90"><circle cx="15" cy="45" r="10"/></svg>"##;
        let pictures = [("bytes://wide.svg", WIDE), ("bytes://tall.svg", tall)];
        let ways: [&dyn Fn(egui::Image<'static>) -> egui::Image<'static>; 5] = [
            &|i| i.fit_to_exact_size(Vec2::new(40.0, f32::INFINITY)),
            &|i| i.fit_to_exact_size(Vec2::new(600.0, f32::INFINITY)),
            &|i| i.fit_to_exact_size(Vec2::new(500.0, 120.0)),
            &|i| i.max_size(Vec2::new(200.0, 80.0)),
            &|i| i.fit_to_original_size(1.0),
        ];
        let theirs = egui::Context::default();
        egui_extras::install_image_loaders(&theirs);
        for (uri, bytes) in pictures {
            theirs.include_bytes(uri, bytes);
        }
        let ours = window(KEEP_HIDDEN, &pictures);
        for (uri, _) in pictures {
            for (k, way) in ways.iter().enumerate() {
                let show = |ui: &mut egui::Ui, at: &mut Vec<egui::Rect>| {
                    ui.add_space(7.0);
                    at.push(ui.add(way(egui::Image::new(uri))).rect);
                    // (as a cover is drawn: its rectangle, stretched)
                    let r =
                        egui::Rect::from_min_size(egui::pos2(10.0, 1500.0), Vec2::new(120.0, 30.0));
                    way(egui::Image::new(uri)).paint_at(ui, r);
                    at.push(r);
                };
                let mut before = vec![];
                let drawn_before = frame(&theirs, |ui| show(ui, &mut before));
                frame(&ours, |ui| show(ui, &mut vec![]));
                crate::loads::settle();
                let mut now = vec![];
                let drawn = frame(&ours, |ui| show(ui, &mut now));
                assert_eq!(now, before, "{uri}, way {k}");
                let rects =
                    |d: &[(egui::Rect, [usize; 2])]| d.iter().map(|d| d.0).collect::<Vec<_>>();
                assert_eq!(rects(&drawn), rects(&drawn_before), "{uri}, way {k}");
                for (rect, px) in drawn {
                    let w = rect.width().round();
                    assert!(
                        px[0] as f32 >= w && (px[0] as f32) <= (w * 2f32.powf(0.25)).ceil(),
                        "{uri}, way {k}: {px:?} for {rect:?}"
                    );
                }
            }
        }
    }

    /// A file that changed (`Context::forget_image`, as the watcher calls it) is read and
    /// rasterised anew: its new size and pixels, nothing of before.
    #[test]
    fn a_changed_picture_is_read_anew() {
        let ctx = window(KEEP_HIDDEN, &[("bytes://a.svg", WIDE)]);
        let mut at = egui::Rect::NOTHING;
        frame(&ctx, |ui| at = picture(ui, "bytes://a.svg", 200.0));
        crate::loads::settle();
        assert_eq!(
            frame(&ctx, |ui| at = picture(ui, "bytes://a.svg", 200.0)).len(),
            1
        );
        ctx.forget_image("bytes://a.svg");
        ctx.include_bytes(
            "bytes://a.svg",
            &br##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="50"/>"##[..],
        );
        let gate = crate::loads::hold();
        let drawn = frame(&ctx, |ui| at = picture(ui, "bytes://a.svg", 200.0));
        assert_eq!((at.size(), drawn.len()), (Vec2::new(200.0, 50.0), 0));
        gate.release();
        crate::loads::settle();
        let drawn = frame(&ctx, |ui| at = picture(ui, "bytes://a.svg", 200.0));
        assert_eq!(drawn, [(at, [216, 54])], "four times as wide as high");
    }

    /// Rasters not shown are kept up to a number of bytes, the latest shown first; one not
    /// made yet goes as soon as it is not shown.
    #[test]
    fn rasters_not_shown_are_bounded() {
        let uris = [
            "bytes://a.svg",
            "bytes://b.svg",
            "bytes://c.svg",
            "bytes://d.svg",
        ];
        // (100 points wide: a raster of 108 × 54 pixels; those of two pictures are kept)
        let one = 108 * 54 * 4;
        let ctx = window(2 * one, &uris.map(|u| (u, WIDE)));
        for uri in &uris[..3] {
            frame(&ctx, |ui| {
                picture(ui, uri, 100.0);
            });
            crate::loads::settle();
            frame(&ctx, |ui| {
                picture(ui, uri, 100.0);
            });
        }
        let gate = crate::loads::hold();
        frame(&ctx, |ui| {
            picture(ui, uris[3], 100.0);
        });
        for _ in 0..2 {
            frame(&ctx, |_| {});
        }
        let held = ctx
            .loaders()
            .texture
            .lock()
            .iter()
            .map(|l| l.byte_size())
            .sum::<usize>();
        assert_eq!(held, 2 * one);
        gate.release();
        crate::loads::settle();
        let begun = |uri: &str| {
            let before = Work::now();
            frame(&ctx, |ui| {
                picture(ui, uri, 100.0);
            });
            before.since().svg_jobs
        };
        // the two shown last are kept, the first is not, nor what was not made
        assert_eq!(uris.map(begun), [1, 0, 0, 1]);
    }

    /// The bytes of the rasters the loader holds.
    fn held(ctx: &egui::Context) -> usize {
        ctx.loaders()
            .texture
            .lock()
            .iter()
            .map(|l| l.byte_size())
            .sum()
    }

    /// A picture at rest has one raster: a note opened and read rasterises each of its
    /// pictures once.
    #[test]
    fn a_picture_at_rest_has_one_raster() {
        let uris = ["bytes://a.svg", "bytes://b.svg", "bytes://c.svg"];
        let ctx = window(KEEP_HIDDEN, &uris.map(|u| (u, WIDE)));
        let before = Work::now();
        for _ in 0..20 {
            frame(&ctx, |ui| {
                for uri in uris {
                    picture(ui, uri, 100.0);
                }
            });
            crate::loads::settle();
        }
        assert_eq!(before.since().svg_jobs, 3);
        assert_eq!(held(&ctx), 3 * 108 * 54 * 4);
    }

    /// The raster made ahead of a picture being resized goes once its size stood still, if
    /// it was not drawn: in the passes egui runs anyway after the resize (those it was asked
    /// for), not only if more come.
    #[test]
    fn a_raster_made_ahead_goes_when_the_resize_stops() {
        let ctx = window(KEEP_HIDDEN, &[("bytes://a.svg", WIDE)]);
        // (260 to 300 points: the step of 305 pixels, 363 ahead)
        for w in 260..=300 {
            frame(&ctx, |ui| {
                picture(ui, "bytes://a.svg", w as f32);
            });
            crate::loads::settle();
        }
        assert_eq!(held(&ctx), (305 * 153 + 363 * 182) * 4, "made ahead");
        // (the window idle once no pass is asked for)
        let mut asked = 0;
        while ctx.has_requested_repaint() {
            asked += 1;
            assert!(asked < 10, "repainted without end");
            frame(&ctx, |ui| {
                picture(ui, "bytes://a.svg", 300.0);
            });
            crate::loads::settle();
        }
        assert_eq!(held(&ctx), 305 * 153 * 4, "after {asked} passes asked for");
    }

    /// Once a resize stopped, whichever way it went, what is held in the passes egui is asked
    /// for is what is drawn and at most the bytes kept of rasters not drawn (here none).
    #[test]
    fn after_a_resize_what_is_drawn_is_held() {
        let uris = ["bytes://a.svg", "bytes://b.svg", "bytes://c.svg"];
        let downwards: Vec<u32> = (260..=700).rev().collect();
        let to_and_fro: Vec<u32> = (260..=500)
            .chain((300..500).rev())
            .chain(300..=420)
            .chain((340..420).rev())
            .collect();
        for widths in [downwards, to_and_fro] {
            let ctx = window(0, &uris.map(|u| (u, WIDE)));
            let show = |w: u32| {
                frame(&ctx, |ui| {
                    for uri in uris {
                        picture(ui, uri, w as f32);
                    }
                });
                crate::loads::settle();
            };
            for &w in &widths {
                show(w);
            }
            let last = *widths.last().unwrap();
            let mut asked = 0;
            while ctx.has_requested_repaint() {
                asked += 1;
                assert!(asked < 10, "repainted without end");
                show(last);
            }
            let step = step(last as f32);
            assert_eq!(
                held(&ctx),
                3 * step as usize * (step / 2.0).round() as usize * 4,
                "at {last} points, after {asked} passes asked for"
            );
        }
    }

    /// A picture no longer drawn is held, in the passes egui is asked for, only within the
    /// bytes kept of rasters not drawn (here none).
    #[test]
    fn a_picture_no_longer_drawn_is_held_within_the_bound() {
        let ctx = window(0, &[("bytes://a.svg", WIDE)]);
        for _ in 0..3 {
            frame(&ctx, |ui| {
                picture(ui, "bytes://a.svg", 300.0);
            });
            crate::loads::settle();
        }
        frame(&ctx, |_| {});
        let mut asked = 0;
        while ctx.has_requested_repaint() {
            asked += 1;
            assert!(asked < 10, "repainted without end");
            frame(&ctx, |_| {});
        }
        assert_eq!(held(&ctx), 0, "after {asked} passes asked for");
    }

    /// Only the size a resize changed is made ahead: a picture shown at two sizes, one of
    /// them resized, has one raster made ahead.
    #[test]
    fn only_the_size_resized_is_made_ahead() {
        let ctx = window(KEEP_HIDDEN, &[("bytes://a.svg", WIDE)]);
        for _ in 0..2 {
            frame(&ctx, |ui| {
                picture(ui, "bytes://a.svg", 260.0);
                picture(ui, "bytes://a.svg", 500.0);
            });
            crate::loads::settle();
        }
        let before = Work::now();
        frame(&ctx, |ui| {
            picture(ui, "bytes://a.svg", 261.0);
            picture(ui, "bytes://a.svg", 500.0);
        });
        crate::loads::settle();
        // (305 pixels at 261 points: 363 ahead; none above 512 at 500)
        assert_eq!(before.since().svg_jobs, 1);
    }

    /// Rasters made ahead count toward the bytes kept of those not drawn: they push out
    /// the rasters of pictures no longer shown.
    #[test]
    fn rasters_made_ahead_count_toward_the_bound() {
        let ctx = window(
            108 * 54 * 4,
            &[("bytes://a.svg", WIDE), ("bytes://b.svg", WIDE)],
        );
        for _ in 0..2 {
            frame(&ctx, |ui| {
                picture(ui, "bytes://a.svg", 100.0);
                picture(ui, "bytes://b.svg", 100.0);
            });
            crate::loads::settle();
        }
        // (a no longer shown: its raster is kept, within the bound)
        for _ in 0..3 {
            frame(&ctx, |ui| {
                picture(ui, "bytes://b.svg", 100.0);
            });
        }
        assert_eq!(held(&ctx), 2 * 108 * 54 * 4);
        // (b resized within its step of 108 pixels: 128 ahead)
        for w in 100..=104 {
            frame(&ctx, |ui| {
                picture(ui, "bytes://b.svg", w as f32);
            });
            crate::loads::settle();
        }
        assert_eq!(
            held(&ctx),
            (108 * 54 + 128 * 64) * 4,
            "a's raster let go of"
        );
    }

    /// A raster is the picture egui's SVG loader made at that size: its text too, in the
    /// fonts of the system (`svg_text`).
    #[test]
    fn a_raster_is_the_picture_egui_made() {
        let mut options = usvg::Options::default();
        options.fontdb_mut().load_system_fonts();
        let family = options
            .fontdb
            .faces()
            .next()
            .map(|f| f.families[0].0.clone())
            .unwrap_or_default();
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="50"><rect x="3" y="3" width="50" height="40" fill="#c33"/><text x="60" y="40" font-size="40" font-family="{family}">Text</text></svg>"##
        );
        let theirs = egui_extras::image::load_svg_bytes_with_size(
            svg.as_bytes(),
            SizeHint::Width(200),
            &options,
        )
        .unwrap();
        let ours = raster(svg.as_bytes(), [200, 50]).unwrap();
        assert_eq!(ours, theirs);
        // (where the system has fonts, the text is drawn in one)
        let text = (0..50).any(|y| {
            ours.pixels[y * 200 + 60..(y + 1) * 200]
                .iter()
                .any(|p| p.a() > 0)
        });
        assert_eq!(text, !options.fontdb.is_empty());
    }

    /// The size read from the root element alone is the size of the whole picture read, also
    /// after a declaration, comments, a DOCTYPE with entities, a `>` in a value; where the
    /// root element does not settle it, nothing is read from it.
    #[test]
    fn the_root_element_gives_the_size_where_it_settles_it() {
        for svg in [
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50"><rect width="5" height="5"/></svg>"#,
            r#"<?xml version="1.0"?><!-- a > comment --><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 30 90"><g/></svg>"#,
            r#"<!DOCTYPE svg [<!ENTITY w "120">]><svg xmlns="http://www.w3.org/2000/svg" width="&w;" height="10mm" data-x="a>b"><g/></svg>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="3in" viewBox="0 0 200 100"/>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width=" 1.5pc" height="2cm"/>"#,
        ] {
            let head = root_element(svg.as_bytes()).unwrap_or_else(|| panic!("{svg}"));
            assert!(
                !["<g", "<rect", "<text"].iter().any(|c| head.contains(c)),
                "{head}"
            );
            let whole = whole_size(svg.as_bytes()).unwrap();
            assert_eq!(certain_size(svg.as_bytes()), Some(whole), "{svg}");
        }
        for svg in [
            &br#"<svg xmlns="http://www.w3.org/2000/svg"><rect width="400" height="100"/></svg>"#[..],
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="50%" height="20"><rect width="400" height="100"/></svg>"#,
            br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 0 10"><rect width="400" height="100"/></svg>"#,
            // (relative units: what they come to is set in what follows the root)
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="50%" viewBox="0 0 200 100" font-size="20" height="2em"/>"#,
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="10ex" height="10" viewBox="0 0 1 1"/>"#,
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="auto"><rect width="400" height="100"/></svg>"#,
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10q"/>"#,
            // (compressed: read on a thread, which also opens what it names)
            &[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3, b'<', b'x'],
            b"no picture",
        ] {
            assert_eq!(certain_size(svg), None, "{}", String::from_utf8_lossy(svg));
        }
        // (the em of the root is set by a style within it)
        let em = br#"<svg xmlns="http://www.w3.org/2000/svg" width="10em" height="60" viewBox="0 0 10 6"><style>svg { font-size: 24px }</style></svg>"#;
        assert_eq!(certain_size(em), None);
        assert_eq!(whole_size(em), Ok(Vec2::new(240.0, 60.0)));
        // (beyond the first bytes looked at in the frame)
        let late = format!(
            "<!-- {} --><svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"/>",
            "x".repeat(HEAD_MAX)
        );
        assert_eq!(certain_size(late.as_bytes()), None);
        assert_eq!(whole_size(late.as_bytes()), Ok(Vec2::new(10.0, 10.0)));
    }
}
