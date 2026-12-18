//! The frame times, shown over the notes ("Toggle frame times" in the palette): how long the
//! window took for its last frames, to see what a lag the user feels is made of
//! (PERFPLAN.md, step 0). A frame's time is the time of the program for it, without the
//! wait for the screen: what eframe tells of the frame before (`IntegrationInfo::cpu_usage`,
//! the window's drawing and the painting of it). The overlay asks for no frame of its own: a
//! window at rest stays at rest, and the time of the last frame is shown with the next one.
use eframe::egui::{self, Align2, Color32, Pos2, Rect, Stroke, Vec2};
use std::collections::VecDeque;

/// How many frames are kept and shown.
const KEPT: usize = 120;
/// The budgets of PERFPLAN.md: a frame of typing, scrolling or resizing, and any frame.
const BUDGET_MS: f32 = 8.0;
const MOST_MS: f32 = 16.0;

/// The times of the last frames, in milliseconds, the newest last.
#[derive(Default)]
pub(crate) struct Meter {
    times: VecDeque<f32>,
}

impl Meter {
    /// Take in the time eframe tells of the frame before (none for the first frame, and in a
    /// test, where no eframe draws).
    pub(crate) fn record(&mut self, seconds: Option<f32>) {
        let Some(s) = seconds else { return };
        if self.times.len() == KEPT {
            self.times.pop_front();
        }
        self.times.push_back(s * 1000.0);
    }

    /// The last time, the median and the longest of those kept, and how many went over 16 ms.
    fn summary(&self) -> Option<(f32, f32, f32, usize)> {
        let last = *self.times.back()?;
        let mut sorted: Vec<f32> = self.times.iter().copied().collect();
        sorted.sort_by(f32::total_cmp);
        let over = sorted.iter().filter(|t| **t > MOST_MS).count();
        Some((
            last,
            sorted[sorted.len() / 2],
            sorted[sorted.len() - 1],
            over,
        ))
    }

    /// The overlay, at the lower left of `area` (the notes): the numbers, and a bar for each
    /// frame kept with lines at 8 and 16 ms. Painted straight onto a layer over the window,
    /// not in an `egui::Area`: an area asks for more frames when it appears (to measure
    /// itself, and to fade in), and this asks for none. Takes no click.
    pub(crate) fn show(&self, ctx: &egui::Context, area: Rect, text: Color32, fill: Color32) {
        let line = match self.summary() {
            // (the last, the median, the longest, and how many over 16 ms)
            Some((last, median, max, over)) => format!(
                "{last:.1} ms · p50 {median:.1} · max {max:.1} · {over}/{} > 16 ms",
                self.times.len()
            ),
            None => crate::i18n::tr("Frame times: no frame yet").to_string(),
        };
        let paint = ctx
            .layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("frame-times"),
            ))
            .with_clip_rect(area);
        let galley = paint.layout_no_wrap(line, egui::FontId::monospace(11.0), text);
        let (margin, gap) = (6.0, 4.0);
        let bars = Vec2::new(KEPT as f32 * 2.0, 32.0);
        let size = Vec2::new(
            galley.size().x.max(bars.x) + 2.0 * margin,
            galley.size().y + gap + bars.y + 2.0 * margin,
        );
        let frame =
            Align2::LEFT_BOTTOM.anchor_size(area.left_bottom() + Vec2::new(8.0, -34.0), size);
        paint.rect_filled(frame, 6.0, fill);
        let inner = frame.shrink(margin);
        let top = inner.min.y + galley.size().y + gap;
        paint.galley(inner.min, galley, text);
        self.bars(
            &paint,
            Rect::from_min_size(Pos2::new(inner.min.x, top), bars),
            text,
        );
    }

    /// A bar per frame in `rect`, up to 32 ms high; red over 16 ms, orange over 8.
    fn bars(&self, paint: &egui::Painter, rect: Rect, text: Color32) {
        let y = |ms: f32| rect.bottom() - (ms / 32.0).min(1.0) * rect.height();
        for (i, t) in self.times.iter().enumerate() {
            let x = rect.left() + i as f32 * 2.0;
            let colour = if *t > MOST_MS {
                Color32::from_rgb(0xd0, 0x40, 0x40)
            } else if *t > BUDGET_MS {
                Color32::from_rgb(0xd8, 0x90, 0x30)
            } else {
                Color32::from_rgb(0x50, 0xa0, 0x60)
            };
            paint.rect_filled(
                Rect::from_min_max(Pos2::new(x, y(*t)), Pos2::new(x + 1.5, rect.bottom())),
                0.0,
                colour,
            );
        }
        for ms in [BUDGET_MS, MOST_MS] {
            paint.hline(
                rect.x_range(),
                y(ms),
                Stroke::new(0.5, text.gamma_multiply(0.5)),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The last frames are kept, the oldest go; the first frame (no time yet) is no frame.
    #[test]
    fn the_last_frames_are_summed_up() {
        let mut m = Meter::default();
        m.record(None);
        assert!(m.summary().is_none());
        for ms in 1..=200 {
            m.record(Some(ms as f32 / 1000.0));
        }
        let (last, median, max, over) = m.summary().unwrap();
        assert_eq!(m.times.len(), KEPT);
        assert_eq!((last.round(), max.round()), (200.0, 200.0));
        assert_eq!(median.round(), 141.0);
        assert_eq!(over, KEPT);
    }
}
