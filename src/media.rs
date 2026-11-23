//! PDF viewer and audio player, as tabs and as embeds in notes.
use crate::md::Pal;
use eframe::egui::{self, Color32, ColorImage, RichText, Sense, Stroke, TextureHandle, Vec2};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub fn is_audio(p: &Path) -> bool {
    p.extension().is_some_and(|e| ["mp3", "wav", "m4a", "ogg", "flac", "webm", "3gp", "aac"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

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
            let Ok(data) = std::fs::read(&path) else { return fail("The file could not be read.".into()) };
            let Ok(pdf) = hayro::hayro_syntax::Pdf::new(data) else { return fail("This PDF could not be opened.".into()) };
            let pages = pdf.pages();
            sh.lock().unwrap().sizes = pages.iter().map(|p| p.render_dimensions()).collect();
            ctx.request_repaint();
            let cache = hayro::RenderCache::new();
            let isettings = hayro::hayro_interpret::InterpreterSettings::default();
            let rsettings = hayro::RenderSettings::default();
            let px = hayro::PixmapSettings { x_scale: SCALE, y_scale: SCALE, bg_color: hayro::vello_cpu::color::palette::css::WHITE };
            while let Ok(i) = rx.recv() {
                let Some(page) = pages.get(i) else { continue };
                let pm = hayro::render(page, &cache, &isettings, &rsettings, &px);
                let img = ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data_as_u8_slice());
                sh.lock().unwrap().done.insert(i, img);
                ctx.request_repaint();
            }
        });
        PdfView { shared, asked: vec![], tex: HashMap::new(), req, zoom: 1.0 }
    }

    fn ui(&mut self, ui: &mut egui::Ui, id: &Path, p: &Pal, max_h: Option<f32>) {
        let (sizes, err) = {
            let mut sh = self.shared.lock().unwrap();
            for (i, img) in sh.done.drain() {
                self.tex.insert(i, ui.ctx().load_texture(format!("pdf{}#{i}", id.display()), img, egui::TextureOptions::LINEAR));
            }
            (sh.sizes.clone(), sh.err.clone())
        };
        if let Some(e) = err {
            ui.label(RichText::new(e).color(p.muted));
            return;
        }
        if sizes.is_empty() {
            ui.label(RichText::new(crate::i18n::tr("Loading PDF…")).color(p.muted));
            return;
        }
        self.asked.resize(sizes.len(), false);
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} pages", sizes.len())).size(12.5).color(p.muted));
            if ui.small_button("−").on_hover_text(crate::i18n::tr("Zoom out")).clicked() {
                self.zoom = (self.zoom / 1.2).max(0.3);
            }
            ui.label(RichText::new(format!("{:.0}%", self.zoom * 100.0)).size(12.5));
            if ui.small_button("+").on_hover_text(crate::i18n::tr("Zoom in")).clicked() {
                self.zoom = (self.zoom * 1.2).min(4.0);
            }
        });
        let mut area = egui::ScrollArea::both().id_salt(("pdf", id)).auto_shrink([false, true]);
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
                    if ui.is_rect_visible(r.expand(size.y)) && !self.asked[i] {
                        self.asked[i] = true;
                        let _ = self.req.send(i);
                    }
                    match self.tex.get(&i) {
                        Some(t) => {
                            ui.painter().image(t.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                        }
                        None => {
                            ui.painter().rect_filled(r, 0.0, Color32::from_gray(245));
                        }
                    }
                    ui.painter().rect_stroke(r, 0.0, Stroke::new(1.0, p.border), egui::StrokeKind::Outside);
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
}

fn mmss(d: Duration) -> String {
    let s = d.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

/// Start playing `path` (stopping whatever played before).
fn start(a: &mut Audio, path: &Path) -> Result<(), String> {
    use rodio::Source;
    if a.sink.is_none() {
        let mut s = rodio::stream::DeviceSinkBuilder::open_default_sink().map_err(|e| format!("No audio output: {e}"))?;
        s.log_on_drop(false);
        a.sink = Some(s);
    }
    let file = std::fs::File::open(path).map_err(|_| "The file could not be read.".to_string())?;
    let dec = rodio::Decoder::new(std::io::BufReader::new(file)).map_err(|_| "This audio format is not supported.".to_string())?;
    let total = dec.total_duration();
    let player = rodio::Player::connect_new(a.sink.as_ref().unwrap().mixer());
    player.append(dec);
    a.playing = Some(Playing { path: path.to_path_buf(), player, total });
    Ok(())
}

fn audio_ui(ui: &mut egui::Ui, path: &Path, p: &Pal) {
    AUDIO.with(|a| {
        let mut a = a.borrow_mut();
        let mine = a.playing.as_ref().is_some_and(|pl| pl.path == path);
        let (pos, total, paused) = match (&a.playing, mine) {
            (Some(pl), true) => (pl.player.get_pos(), pl.total, pl.player.is_paused() || pl.player.empty()),
            _ => (Duration::ZERO, None, true),
        };
        let mut err = None;
        egui::Frame::new().fill(p.side).stroke(Stroke::new(1.0, p.border)).corner_radius(20.0).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width().min(520.0));
            ui.horizontal(|ui| {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                ui.painter().circle_filled(r.center(), 13.0, if resp.hovered() { p.accent } else { p.accent.gamma_multiply(0.85) });
                crate::icons::draw(ui.painter(), r.shrink(5.0), if paused { "play" } else { "pause" }, Color32::WHITE);
                if resp.on_hover_text(if paused { "Play" } else { "Pause" }).clicked() {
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
                ui.label(RichText::new(format!("{} / {}", mmss(pos), if total.is_some() { mmss(tot) } else { "–:––".into() })).size(12.5).monospace().color(p.muted));
                let mut f = if tot.is_zero() { 0.0 } else { pos.as_secs_f32() / tot.as_secs_f32() };
                ui.spacing_mut().slider_width = (ui.available_width() - 120.0).max(60.0);
                let s = ui.add_enabled(mine && !tot.is_zero(), egui::Slider::new(&mut f, 0.0..=1.0).show_value(false));
                if s.changed() {
                    if let Some(pl) = &a.playing {
                        let _ = pl.player.try_seek(tot.mul_f32(f));
                    }
                }
                ui.label(RichText::new(path.file_name().unwrap_or_default().to_string_lossy()).size(12.5).color(p.muted));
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
            ui.label(crate::md::bold(RichText::new(path.file_stem().unwrap_or_default().to_string_lossy()).size(22.0)));
            ui.add_space(12.0);
            audio_ui(ui, path, p);
        });
        return;
    }
    PDFS.with(|m| {
        let mut m = m.borrow_mut();
        let v = m.entry(path.to_path_buf()).or_insert_with(|| PdfView::open(path, ui.ctx()));
        egui::Frame::new().inner_margin(egui::Margin::symmetric(16, 6)).show(ui, |ui| v.ui(ui, path, p, None));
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
        let v = m.entry(path.to_path_buf()).or_insert_with(|| PdfView::open(path, ui.ctx()));
        egui::Frame::new().stroke(Stroke::new(1.0, p.border)).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            v.ui(ui, path, p, Some(480.0));
        });
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn kinds() {
        use std::path::Path;
        assert!(super::is_audio(Path::new("rec.m4a")) && !super::is_audio(Path::new("x.md")));
    }
}
