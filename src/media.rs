//! PDF viewer and audio player, as tabs and as embeds in notes. The pages of a PDF are
//! rendered by `notes_content::pdf`; what is drawn of them, and when, is decided here.
use crate::md::Pal;
use eframe::egui::{self, Color32, ColorImage, RichText, Sense, Stroke, TextureHandle, Vec2};
use notes_core::md::is_audio;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// ---------- PDF ----------

#[derive(Default)]
struct Shared {
    /// page sizes in PDF points
    sizes: Vec<(f32, f32)>,
    done: HashMap<usize, ColorImage>,
    err: Option<String>,
}

struct PdfView {
    shared: Arc<Mutex<Shared>>,
    asked: Vec<bool>,
    tex: HashMap<usize, TextureHandle>,
    req: Sender<usize>,
    zoom: f32,
    /// when it was last drawn
    seen: Instant,
}

const SCALE: f32 = 2.0;

impl PdfView {
    /// Pages are rendered on a worker thread, only when they come into view.
    fn open(path: &Path, ctx: &egui::Context) -> Self {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (req, rx) = channel::<usize>();
        let (sh, ctx, path) = (shared.clone(), ctx.clone(), path.to_path_buf());
        std::thread::spawn(move || {
            let fail = |e: String| {
                sh.lock().unwrap().err = Some(e);
                ctx.request_repaint();
            };
            let Ok(data) = std::fs::read(&path) else {
                return fail("The file could not be read.".into());
            };
            // (the pages are rendered by `notes_content::pdf`; this thread asks for them)
            let Some(pdf) = notes_content::pdf::Pdf::open(data) else {
                return fail("This PDF could not be opened.".into());
            };
            sh.lock().unwrap().sizes = pdf.sizes();
            ctx.request_repaint();
            let renderer = pdf.renderer();
            while let Ok(i) = rx.recv() {
                if Arc::strong_count(&sh) == 1 {
                    break; // the viewer was closed: what it still asked for is not rendered
                }
                let Some(page) = renderer.page(i, SCALE) else {
                    continue;
                };
                let img =
                    ColorImage::from_rgba_premultiplied([page.width, page.height], &page.rgba);
                sh.lock().unwrap().done.insert(i, img);
                ctx.request_repaint();
            }
        });
        PdfView {
            shared,
            asked: vec![],
            tex: HashMap::new(),
            req,
            zoom: 1.0,
            seen: Instant::now(),
        }
    }

    /// Ask for the picture of a page that is `near` the visible ones, once. Only the pages
    /// `around` them keep their picture: one that is dropped is asked for again when it comes
    /// back, one that is still being rendered is not asked for twice.
    fn page_seen(&mut self, i: usize, near: bool, around: bool) {
        if near {
            if !self.asked[i] {
                self.asked[i] = true;
                let _ = self.req.send(i);
            }
        } else if !around && self.tex.remove(&i).is_some() {
            self.asked[i] = false;
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, id: &Path, p: &Pal, max_h: Option<f32>) {
        self.seen = Instant::now();
        let (sizes, err) = {
            let mut sh = self.shared.lock().unwrap();
            for (i, img) in sh.done.drain() {
                self.tex.insert(
                    i,
                    ui.ctx().load_texture(
                        format!("pdf{}#{i}", id.display()),
                        img,
                        egui::TextureOptions::LINEAR,
                    ),
                );
            }
            (sh.sizes.clone(), sh.err.clone())
        };
        if let Some(e) = err {
            ui.label(RichText::new(e).color(p.muted));
            return;
        }
        if sizes.is_empty() {
            crate::loads::wait();
            ui.label(RichText::new(crate::i18n::tr("Loading PDF…")).color(p.muted));
            return;
        }
        self.asked.resize(sizes.len(), false);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{} pages", sizes.len()))
                    .size(12.5)
                    .color(p.muted),
            );
            if ui
                .small_button("−")
                .on_hover_text(crate::i18n::tr("Zoom out"))
                .clicked()
            {
                self.zoom = (self.zoom / 1.2).max(0.3);
            }
            ui.label(RichText::new(format!("{:.0}%", self.zoom * 100.0)).size(12.5));
            if ui
                .small_button("+")
                .on_hover_text(crate::i18n::tr("Zoom in"))
                .clicked()
            {
                self.zoom = (self.zoom * 1.2).min(4.0);
            }
        });
        let mut area = egui::ScrollArea::both()
            .id_salt(("pdf", id))
            .auto_shrink([false, true]);
        if let Some(h) = max_h {
            area = area.max_height(h);
        }
        area.show(ui, |ui| {
            let full = ui.available_width() - 8.0;
            ui.vertical_centered(|ui| {
                for (i, (w, h)) in sizes.iter().enumerate() {
                    let pw = (full.min(w * 1.4) * self.zoom).max(80.0);
                    let size = Vec2::new(pw, pw * h / w.max(1.0));
                    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                    // Two panes can show the same PDF at different places: which pictures go is
                    // decided in `gc`, once every view of this frame has said what it keeps.
                    if ui.is_rect_visible(r.expand(size.y)) {
                        self.page_seen(i, true, true);
                    }
                    if ui.is_rect_visible(r.expand(4.0 * size.y)) {
                        AROUND.with(|a| {
                            a.borrow_mut()
                                .entry(id.to_path_buf())
                                .or_default()
                                .insert(i)
                        });
                    }
                    match self.tex.get(&i) {
                        Some(t) => {
                            ui.painter().image(
                                t.id(),
                                r,
                                egui::Rect::from_min_max(
                                    egui::pos2(0.0, 0.0),
                                    egui::pos2(1.0, 1.0),
                                ),
                                Color32::WHITE,
                            );
                        }
                        None => {
                            ui.painter().rect_filled(r, 0.0, Color32::from_gray(245));
                        }
                    }
                    ui.painter().rect_stroke(
                        r,
                        0.0,
                        Stroke::new(1.0, p.border),
                        egui::StrokeKind::Outside,
                    );
                    ui.add_space(10.0);
                }
            });
        });
    }
}

// ---------- audio ----------

struct Playing {
    path: PathBuf,
    player: rodio::Player,
    total: Option<Duration>,
}

#[derive(Default)]
struct Audio {
    sink: Option<rodio::stream::MixerDeviceSink>,
    playing: Option<Playing>,
}

thread_local! {
    static PDFS: RefCell<HashMap<PathBuf, PdfView>> = RefCell::new(HashMap::new());
    static AUDIO: RefCell<Audio> = RefCell::new(Audio::default());
    /// per PDF drawn in this frame: the pages around what any of its views shows
    static AROUND: RefCell<HashMap<PathBuf, std::collections::HashSet<usize>>> = RefCell::new(HashMap::new());
}

/// A viewer that was not drawn for this long is closed.
const KEEP: Duration = Duration::from_secs(10);

#[cfg(test)]
thread_local! {
    /// How long a viewer not drawn is kept, where a test says (`KEEP`).
    pub(crate) static KEEP_FOR: std::cell::Cell<Option<Duration>> = const { std::cell::Cell::new(None) };
}

/// How long a viewer not drawn is kept.
fn keep() -> Duration {
    #[cfg(test)]
    if let Some(d) = KEEP_FOR.get() {
        return d;
    }
    KEEP
}

/// Close the PDF viewers that are no longer shown: the worker thread ends, the file and the
/// page pictures are freed. Call after drawing a frame.
pub fn gc(ctx: &egui::Context) {
    PDFS.with(|m| {
        let mut m = m.borrow_mut();
        // the pages that left every view of this frame give up their pictures
        for (path, around) in AROUND.with(|a| a.take()) {
            if let Some(v) = m.get_mut(&path) {
                let gone: Vec<usize> = v
                    .tex
                    .keys()
                    .filter(|i| !around.contains(i))
                    .copied()
                    .collect();
                gone.into_iter().for_each(|i| v.page_seen(i, false, false));
            }
        }
        m.retain(|_, v| v.seen.elapsed() < keep());
        if !m.is_empty() {
            ctx.request_repaint_after(keep());
        }
    });
}

/// The PDF at `path` is embedded in a note that is shown, out of sight: its viewer (its zoom,
/// where it is scrolled to, the pictures of the pages around that) is kept as if it was drawn.
pub(crate) fn keep_shown(path: &Path) {
    PDFS.with(|m| {
        if let Some(v) = m.borrow_mut().get_mut(path) {
            v.seen = Instant::now();
        }
    });
}

/// The file changed on disk: open it anew the next time it is shown.
pub fn forget(path: &Path) {
    PDFS.with(|m| m.borrow_mut().remove(path));
}

fn mmss(d: Duration) -> String {
    let s = d.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

/// Start playing `path` (stopping whatever played before).
fn start(a: &mut Audio, path: &Path) -> Result<(), String> {
    use rodio::Source;
    if a.sink.is_none() {
        let mut s = rodio::stream::DeviceSinkBuilder::open_default_sink()
            .map_err(|e| format!("No audio output: {e}"))?;
        s.log_on_drop(false);
        a.sink = Some(s);
    }
    #[cfg(test)]
    notes_core::test_hooks::bump(&notes_core::test_hooks::FILE_READS);
    let file = std::fs::File::open(path).map_err(|_| "The file could not be read.".to_string())?;
    let dec = rodio::Decoder::new(std::io::BufReader::new(file))
        .map_err(|_| "This audio format is not supported.".to_string())?;
    let total = dec.total_duration();
    let player = rodio::Player::connect_new(a.sink.as_ref().unwrap().mixer());
    player.append(dec);
    a.playing = Some(Playing {
        path: path.to_path_buf(),
        player,
        total,
    });
    Ok(())
}

/// The frame a sound is played in.
pub(crate) fn audio_frame(p: &Pal) -> egui::Frame {
    egui::Frame::new()
        .fill(p.side)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(20.0)
        .inner_margin(egui::Margin::symmetric(10, 6))
}

/// The frame a PDF embedded in a note is shown in.
pub(crate) fn pdf_frame(p: &Pal) -> egui::Frame {
    egui::Frame::new()
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(6.0)
        .inner_margin(8.0)
}

fn audio_ui(ui: &mut egui::Ui, path: &Path, p: &Pal) {
    AUDIO.with(|a| {
        let mut a = a.borrow_mut();
        let mine = a.playing.as_ref().is_some_and(|pl| pl.path == path);
        let (pos, total, paused) = match (&a.playing, mine) {
            (Some(pl), true) => (
                pl.player.get_pos(),
                pl.total,
                pl.player.is_paused() || pl.player.empty(),
            ),
            _ => (Duration::ZERO, None, true),
        };
        let mut err = None;
        audio_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width().min(520.0));
            ui.horizontal(|ui| {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                ui.painter().circle_filled(
                    r.center(),
                    13.0,
                    if resp.hovered() {
                        p.accent
                    } else {
                        p.accent.gamma_multiply(0.85)
                    },
                );
                crate::icons::draw(
                    ui.painter(),
                    r.shrink(5.0),
                    if paused { "play" } else { "pause" },
                    Color32::WHITE,
                );
                if resp
                    .on_hover_text(if paused { "Play" } else { "Pause" })
                    .clicked()
                {
                    match (&a.playing, mine) {
                        (Some(pl), true) if !pl.player.empty() => {
                            if paused {
                                pl.player.play();
                            } else {
                                pl.player.pause();
                            }
                        }
                        _ => {
                            if let Err(e) = start(&mut a, path) {
                                err = Some(e);
                            }
                        }
                    }
                }
                let tot = total.unwrap_or(Duration::ZERO);
                ui.label(
                    RichText::new(format!(
                        "{} / {}",
                        mmss(pos),
                        if total.is_some() {
                            mmss(tot)
                        } else {
                            "–:––".into()
                        }
                    ))
                    .size(12.5)
                    .monospace()
                    .color(p.muted),
                );
                let mut f = if tot.is_zero() {
                    0.0
                } else {
                    pos.as_secs_f32() / tot.as_secs_f32()
                };
                ui.spacing_mut().slider_width = (ui.available_width() - 120.0).max(60.0);
                let s = ui.add_enabled(
                    mine && !tot.is_zero(),
                    egui::Slider::new(&mut f, 0.0..=1.0).show_value(false),
                );
                if s.changed()
                    && let Some(pl) = &a.playing
                {
                    let _ = pl.player.try_seek(tot.mul_f32(f));
                }
                ui.label(
                    RichText::new(path.file_name().unwrap_or_default().to_string_lossy())
                        .size(12.5)
                        .color(p.muted),
                );
            });
        });
        if let Some(e) = err {
            ui.label(RichText::new(e).size(12.5).color(p.muted));
        }
        if mine && !paused {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
    });
}

/// A PDF or audio file as a whole tab.
pub fn view(ui: &mut egui::Ui, path: &Path, p: &Pal) {
    if is_audio(path) {
        ui.add_space(30.0);
        ui.vertical_centered(|ui| {
            ui.label(crate::md::bold(
                RichText::new(path.file_stem().unwrap_or_default().to_string_lossy()).size(22.0),
            ));
            ui.add_space(12.0);
            audio_ui(ui, path, p);
        });
        return;
    }
    PDFS.with(|m| {
        let mut m = m.borrow_mut();
        let v = m
            .entry(path.to_path_buf())
            .or_insert_with(|| PdfView::open(path, ui.ctx()));
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(16, 6))
            .show(ui, |ui| v.ui(ui, path, p, None));
    });
}

/// `![[file.pdf]]` / `![[sound.mp3]]` inside a note.
pub fn embed(ui: &mut egui::Ui, path: &Path, p: &Pal) {
    if is_audio(path) {
        audio_ui(ui, path, p);
        return;
    }
    PDFS.with(|m| {
        let mut m = m.borrow_mut();
        let v = m
            .entry(path.to_path_buf())
            .or_insert_with(|| PdfView::open(path, ui.ctx()));
        pdf_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            v.ui(ui, path, p, Some(480.0));
        });
    });
}

#[cfg(test)]
mod tests {
    /// Scrolling away from a page that is still being rendered and back asks for it once;
    /// a page whose picture was dropped is asked for again.
    #[test]
    fn page_is_asked_for_once_while_it_renders() {
        use super::*;
        let ctx = egui::Context::default();
        let (req, rx) = channel::<usize>();
        let mut v = PdfView {
            shared: Default::default(),
            asked: vec![false; 3],
            tex: HashMap::new(),
            req,
            zoom: 1.0,
            seen: Instant::now(),
        };
        for _ in 0..3 {
            v.page_seen(1, true, true);
            v.page_seen(1, false, false); // far away, the picture has not arrived
        }
        v.page_seen(1, true, true);
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [1]);
        let img = ColorImage::from_rgba_premultiplied([1, 1], &[255; 4]);
        v.tex
            .insert(1, ctx.load_texture("t", img, egui::TextureOptions::LINEAR));
        v.page_seen(1, false, true); // near enough to keep
        assert!(v.tex.contains_key(&1));
        v.page_seen(1, false, false);
        assert!(v.tex.is_empty());
        v.page_seen(1, true, true);
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [1]);
    }
}

#[cfg(test)]
mod shared_pdf_regressions {
    use super::*;

    #[test]
    fn distant_visible_pages_are_rendered_once_across_views_and_evicted_after_leaving() {
        let ctx = egui::Context::default();
        let path = Path::new("two-views.pdf");
        let (req, worker) = channel();
        let shared = Arc::new(Mutex::new(Shared::default()));
        shared.lock().unwrap().sizes = vec![(100.0, 100.0); 100];
        let view = PdfView {
            shared: shared.clone(),
            asked: vec![],
            tex: HashMap::new(),
            req,
            zoom: 1.0,
            seen: Instant::now(),
        };
        PDFS.with(|pdfs| pdfs.borrow_mut().insert(path.into(), view));
        let mut requests = [0; 100];
        for frame in 0..10 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(400.0, 600.0),
                )),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                let panes: &[usize] = if frame >= 7 {
                    &[0]
                } else if frame % 2 == 0 {
                    &[0, 1]
                } else {
                    &[1, 0]
                };
                for &pane in panes {
                    ui.push_id(pane, |ui| {
                        if frame == 0 {
                            // Set the second pane's initial scroll position at the bottom.
                            let offset = if pane == 0 { 0.0 } else { 100_000.0 };
                            egui::ScrollArea::both()
                                .id_salt(("pdf", path))
                                .max_height(160.0)
                                .vertical_scroll_offset(offset)
                                .show(ui, |ui| {
                                    ui.allocate_space(Vec2::new(100.0, 15_000.0));
                                });
                        } else {
                            PDFS.with(|pdfs| {
                                pdfs.borrow_mut().get_mut(path).unwrap().ui(
                                    ui,
                                    path,
                                    &crate::md::pal(false),
                                    Some(160.0),
                                )
                            });
                        }
                    });
                }
                gc(&ctx);
            })
            .textures_delta
            .clear();
            // Deterministic worker: each real render request finishes before the next frame.
            for i in worker.try_iter() {
                requests[i] += 1;
                shared
                    .lock()
                    .unwrap()
                    .done
                    .insert(i, ColorImage::from_rgba_premultiplied([1, 1], &[255; 4]));
            }
        }
        let view = PDFS.with(|pdfs| pdfs.borrow_mut().remove(path).unwrap());
        assert!(
            requests[0] > 0 && requests[50..].iter().any(|&n| n > 0),
            "both page ranges must have been visible"
        );
        let repeated: Vec<_> = requests
            .iter()
            .enumerate()
            .filter(|(_, n)| **n > 1)
            .collect();
        assert!(
            repeated.is_empty(),
            "stationary panes repeated render requests: {repeated:?}"
        );
        assert!(view.tex.contains_key(&0) && view.tex.keys().all(|&page| page < 50));
    }
}
