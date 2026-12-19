//! What was drawn when, in a window of several viewports (the main window and the windows of
//! popped-out tabs): egui counts the passes of each viewport apart, so "drawn in this pass or
//! the one before" is asked of the passes of the viewport it was drawn in.
use eframe::egui;

/// The viewports something was drawn in, with the pass of each it was drawn in last.
#[derive(Default)]
pub struct Seen(Vec<(egui::ViewportId, u64)>);

impl Seen {
    /// Drawn now, in the pass going on in the viewport of `ctx`.
    pub fn mark(&mut self, ctx: &egui::Context) {
        let (viewport, pass) = (ctx.viewport_id(), ctx.cumulative_pass_nr());
        match self.0.iter_mut().find(|(v, _)| *v == viewport) {
            Some(seen) => seen.1 = pass,
            None => self.0.push((viewport, pass)),
        }
    }

    /// Whether it is still shown: drawn, in a viewport that is still there, in the last pass
    /// begun there (the one going on, in the viewport of `ctx` or the one it runs in) or the
    /// one before it. What is not is forgotten.
    pub fn shown(&mut self, ctx: &egui::Context) -> bool {
        let going_on = [ctx.viewport_id(), ctx.parent_viewport_id()];
        self.0.retain(|&(viewport, pass)| {
            // (passes ended; a viewport closed counts none, one opened anew under that id
            // counts from 0 again)
            let ended = ctx.cumulative_pass_nr_for(viewport);
            if going_on.contains(&viewport) {
                pass <= ended && ended <= pass + 1
            } else {
                // (a pass marked in a viewport not going on has ended: a viewport that counts
                // it as not ended is closed, also after its first pass)
                pass < ended && ended <= pass + 2
            }
        });
        !self.0.is_empty()
    }

    /// Whether it was drawn in the pass before the one going on in the viewport of `ctx`
    /// (and not since).
    pub fn before(&self, ctx: &egui::Context) -> bool {
        let (viewport, pass) = (ctx.viewport_id(), ctx.cumulative_pass_nr());
        self.0.iter().any(|&(v, p)| v == viewport && p + 1 == pass)
    }

    /// Whether it was drawn in the pass going on in the viewport of `ctx`.
    pub fn going_on(&self, ctx: &egui::Context) -> bool {
        let (viewport, pass) = (ctx.viewport_id(), ctx.cumulative_pass_nr());
        self.0.iter().any(|&(v, p)| v == viewport && p == pass)
    }

    /// Whether it was drawn in the last pass of its viewport: the one going on there, or, in a
    /// viewport whose pass is not going on, the last that ended (in one that runs this one,
    /// either). What is not is forgotten.
    pub fn now(&mut self, ctx: &egui::Context) -> bool {
        let (current, parent) = (ctx.viewport_id(), ctx.parent_viewport_id());
        self.0.retain(|&(viewport, pass)| {
            let ended = ctx.cumulative_pass_nr_for(viewport);
            if viewport == current {
                pass == ended
            } else if viewport == parent {
                pass <= ended && ended <= pass + 1
            } else {
                // (a viewport closed counts no pass ended)
                pass < ended && ended <= pass + 1
            }
        });
        !self.0.is_empty()
    }

    /// Whether it was drawn in the viewport of `ctx`.
    pub fn here(&self, ctx: &egui::Context) -> bool {
        self.0.iter().any(|&(v, _)| v == ctx.viewport_id())
    }
}

/// A window of a test's frame (`frame`) and what it draws.
#[cfg(test)]
pub(crate) type Window<'a> = (egui::ViewportId, &'a mut dyn FnMut(&mut egui::Ui));

/// A frame of a window of `ctx` (2000 × 2000 points) that draws `root` in the main window
/// and each of `windows` in a window of its own (on a screen of twice the scale), run inside
/// the main window's pass as the windows of popped-out tabs are (`panes::popouts_ui`,
/// `show_viewport_immediate`).
#[cfg(test)]
pub(crate) fn frame(
    ctx: &egui::Context,
    root: &mut dyn FnMut(&mut egui::Ui),
    windows: &mut [Window<'_>],
) -> egui::FullOutput {
    fn input(viewport: egui::ViewportId, scale: f32) -> egui::RawInput {
        let mut input = egui::RawInput {
            viewport_id: viewport,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::Vec2::splat(2000.0),
            )),
            ..Default::default()
        };
        input.viewports.insert(
            viewport,
            egui::ViewportInfo {
                native_pixels_per_point: Some(scale),
                ..Default::default()
            },
        );
        input
    }
    ctx.set_embed_viewports(false);
    egui::Context::set_immediate_viewport_renderer(|ctx, viewport| {
        let mut ui_of = viewport.viewport_ui_cb;
        ctx.run_ui(input(viewport.ids.this, 2.0), |ui| ui_of(ui))
            .textures_delta
            .clear();
    });
    ctx.run_ui(input(egui::ViewportId::ROOT, 1.0), |ui| {
        root(ui);
        for (id, draw) in windows.iter_mut() {
            ui.ctx()
                .show_viewport_immediate(*id, egui::ViewportBuilder::default(), |ui, _| draw(ui));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Something drawn in the window of a popped-out tab is shown as long as that window has
    /// drawn it in its last two passes, whatever the passes the main window counts (more: it
    /// ran before the window was opened); in a window closed it is not shown.
    #[test]
    fn shown_counts_the_passes_of_its_own_window() {
        let ctx = egui::Context::default();
        let (one, two) = (
            egui::ViewportId::from_hash_of("one"),
            egui::ViewportId::from_hash_of("two"),
        );
        let mut seen = Seen::default();
        let run = |windows: &mut [Window<'_>]| {
            frame(&ctx, &mut |_| {}, windows).textures_delta.clear();
        };
        for _ in 0..20 {
            run(&mut []);
        }
        for _ in 0..10 {
            run(&mut [(one, &mut |_| {}), (two, &mut |ui| seen.mark(ui.ctx()))]);
            assert!(seen.shown(&ctx), "drawn in this pass of its window");
        }
        run(&mut [(one, &mut |_| {}), (two, &mut |_| {})]);
        assert!(seen.shown(&ctx), "drawn in the pass before");
        run(&mut [(one, &mut |_| {}), (two, &mut |_| {})]);
        assert!(!seen.shown(&ctx), "drawn in neither of its last two passes");
        let mut seen = Seen::default();
        run(&mut [(two, &mut |ui| seen.mark(ui.ctx()))]);
        assert!(seen.shown(&ctx));
        run(&mut []);
        run(&mut []);
        assert!(!seen.shown(&ctx), "its window was closed");
    }

    /// What was drawn only in the first pass of a window is not shown once that window is
    /// closed (egui counts no pass of a window it no longer has: none ended, as in its first).
    #[test]
    fn a_closed_window_shows_nothing() {
        let ctx = egui::Context::default();
        let three = egui::ViewportId::from_hash_of("three");
        let run = |windows: &mut [Window<'_>]| {
            frame(&ctx, &mut |_| {}, windows).textures_delta.clear();
        };
        for _ in 0..5 {
            run(&mut []);
        }
        let mut seen = Seen::default();
        run(&mut [(three, &mut |ui| seen.mark(ui.ctx()))]);
        assert!(seen.shown(&ctx), "drawn in the pass before");
        run(&mut []);
        assert!(!seen.shown(&ctx), "its window was closed");
    }
}
