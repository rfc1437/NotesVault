//! Thin line icons drawn with the painter (no icon font needed).
use eframe::egui::{
    Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2, epaint::PathShape, pos2,
    vec2,
};

/// Draw icon `name` centred in `r`. Unknown names are drawn as text.
pub fn draw(painter: &Painter, r: Rect, name: &str, c: Color32) {
    let o = r.center();
    let s = Stroke::new(1.5, c);
    let p = |x: f32, y: f32| o + vec2(x, y);
    let line = |pts: &[(f32, f32)]| {
        painter.add(Shape::line(pts.iter().map(|(x, y)| p(*x, *y)).collect(), s));
    };
    let rrect = |x0: f32, y0: f32, x1: f32, y1: f32, rad: f32| {
        painter.rect_stroke(
            Rect::from_min_max(p(x0, y0), p(x1, y1)),
            rad,
            s,
            eframe::egui::StrokeKind::Middle,
        );
    };
    match name {
        "files" | "folder" | "folder-plus" => {
            line(&[
                (-7.0, -5.0),
                (-2.5, -5.0),
                (-1.0, -3.0),
                (7.0, -3.0),
                (7.0, 6.0),
                (-7.0, 6.0),
                (-7.0, -5.0),
            ]);
            if name == "folder-plus" {
                line(&[(0.0, -0.5), (0.0, 4.0)]);
                line(&[(-2.25, 1.75), (2.25, 1.75)]);
            }
        }
        "bookmark" => line(&[
            (-5.0, -7.0),
            (5.0, -7.0),
            (5.0, 7.0),
            (0.0, 3.0),
            (-5.0, 7.0),
            (-5.0, -7.0),
        ]),
        "check" => line(&[(-5.5, 0.5), (-1.5, 4.5), (6.0, -4.5)]),
        "list" => {
            for y in [-5.0, 0.0, 5.0] {
                painter.circle_filled(p(-5.5, y), 1.3, c);
                line(&[(-2.0, y), (7.0, y)]);
            }
        }
        "tag" => {
            line(&[
                (-7.0, -7.0),
                (0.0, -7.0),
                (7.0, 0.0),
                (0.0, 7.0),
                (-7.0, 0.0),
                (-7.0, -7.0),
            ]);
            painter.circle_stroke(p(-3.5, -3.5), 1.3, s);
        }
        "number" => {
            line(&[(-2.0, -7.0), (-4.0, 7.0)]);
            line(&[(4.0, -7.0), (2.0, 7.0)]);
            line(&[(-6.5, -2.5), (6.5, -2.5)]);
            line(&[(-7.0, 2.5), (6.0, 2.5)]);
        }
        "checkbox" => {
            rrect(-6.5, -6.5, 6.5, 6.5, 2.0);
            line(&[(-3.5, 0.0), (-1.0, 3.0), (4.0, -3.0)]);
        }
        "clock" => {
            painter.circle_stroke(o, 7.0, s);
            line(&[(0.0, -4.0), (0.0, 0.0), (3.0, 2.0)]);
        }
        "filter" => {
            line(&[(-7.0, -5.0), (7.0, -5.0)]);
            line(&[(-4.5, 0.0), (4.5, 0.0)]);
            line(&[(-2.0, 5.0), (2.0, 5.0)]);
        }
        "group" => {
            rrect(-7.0, -6.5, 7.0, -1.5, 1.5);
            rrect(-7.0, 1.5, 7.0, 6.5, 1.5);
        }
        "sort" => {
            line(&[(-6.0, -3.0), (-3.5, -6.0), (-1.0, -3.0)]);
            line(&[(-3.5, -6.0), (-3.5, 6.0)]);
            line(&[(1.0, 3.0), (3.5, 6.0), (6.0, 3.0)]);
            line(&[(3.5, 6.0), (3.5, -6.0)]);
        }
        "table" => {
            rrect(-7.0, -6.0, 7.0, 6.0, 1.5);
            line(&[(-7.0, -2.0), (7.0, -2.0)]);
            line(&[(-7.0, 2.0), (7.0, 2.0)]);
            line(&[(-1.5, -6.0), (-1.5, 6.0)]);
        }
        "cards" => {
            rrect(-7.0, -7.0, -1.0, -1.0, 1.5);
            rrect(1.0, -7.0, 7.0, -1.0, 1.5);
            rrect(-7.0, 1.0, -1.0, 7.0, 1.5);
            rrect(1.0, 1.0, 7.0, 7.0, 1.5);
        }
        "kanban" => {
            rrect(-7.0, -7.0, 7.0, 7.0, 2.0);
            line(&[(-3.5, -3.5), (-3.5, 3.5)]);
            line(&[(0.0, -3.5), (0.0, 0.5)]);
            line(&[(3.5, -3.5), (3.5, 2.0)]);
        }
        "base" => {
            painter.add(Shape::ellipse_stroke(p(0.0, -5.0), vec2(6.5, 2.2), s));
            line(&[(-6.5, -5.0), (-6.5, 5.0)]);
            line(&[(6.5, -5.0), (6.5, 5.0)]);
            painter.add(Shape::Path(PathShape::line(
                arc(p(0.0, 5.0), 6.5, 0.0, 180.0)
                    .into_iter()
                    .map(|q| pos2(q.x, o.y + 5.0 + (q.y - o.y - 5.0) * 0.34))
                    .collect(),
                s,
            )));
            painter.add(Shape::Path(PathShape::line(
                arc(p(0.0, 0.0), 6.5, 0.0, 180.0)
                    .into_iter()
                    .map(|q| pos2(q.x, o.y + (q.y - o.y) * 0.34))
                    .collect(),
                s,
            )));
        }
        "search" => {
            painter.circle_stroke(p(-1.5, -1.5), 5.0, s);
            line(&[(2.2, 2.2), (6.5, 6.5)]);
        }
        "sidebar-l" | "sidebar-r" => {
            rrect(-7.5, -6.5, 7.5, 6.5, 2.0);
            let x = if name == "sidebar-l" { -2.5 } else { 2.5 };
            line(&[(x, -6.5), (x, 6.5)]);
        }
        "new-note" => {
            line(&[
                (1.0, -6.5),
                (-6.5, -6.5),
                (-6.5, 6.5),
                (6.5, 6.5),
                (6.5, -1.0),
            ]);
            line(&[
                (-1.5, 2.0),
                (-1.0, -0.5),
                (5.5, -7.0),
                (7.5, -5.0),
                (1.0, 1.5),
                (-1.5, 2.0),
            ]);
        }
        "pencil" => {
            line(&[
                (-6.0, 6.0),
                (-5.0, 2.5),
                (3.5, -6.0),
                (6.0, -3.5),
                (-2.5, 5.0),
                (-6.0, 6.0),
            ]);
            line(&[(1.5, -4.0), (4.0, -1.5)]);
        }
        "canvas" => {
            rrect(-7.0, -7.0, -1.0, 0.0, 1.5);
            rrect(1.0, -7.0, 7.0, -3.0, 1.5);
            rrect(1.0, -1.0, 7.0, 7.0, 1.5);
            rrect(-7.0, 2.0, -1.0, 7.0, 1.5);
        }
        "collapse" => {
            line(&[(-4.0, -7.0), (0.0, -3.0), (4.0, -7.0)]);
            line(&[(-4.0, 7.0), (0.0, 3.0), (4.0, 7.0)]);
        }
        "updown" => {
            line(&[(-3.5, -2.0), (0.0, -5.5), (3.5, -2.0)]);
            line(&[(-3.5, 2.0), (0.0, 5.5), (3.5, 2.0)]);
        }
        "graph" => {
            painter.circle_stroke(p(-4.5, -4.5), 2.2, s);
            painter.circle_stroke(p(4.5, -4.5), 2.2, s);
            painter.circle_stroke(p(0.0, 5.0), 2.2, s);
            line(&[(-3.0, -2.8), (-0.8, 2.9)]);
            line(&[(3.0, -2.8), (0.8, 2.9)]);
        }
        "calendar" => {
            rrect(-6.5, -5.0, 6.5, 6.5, 2.0);
            line(&[(-6.5, -1.0), (6.5, -1.0)]);
            line(&[(-3.0, -7.0), (-3.0, -3.5)]);
            line(&[(3.0, -7.0), (3.0, -3.5)]);
        }
        "template" => {
            rrect(-4.0, -4.0, 7.0, 7.0, 1.5);
            line(&[(-7.0, 3.5), (-7.0, -7.0), (3.5, -7.0)]);
        }
        "terminal" => {
            line(&[(-6.5, -4.5), (-2.0, 0.0), (-6.5, 4.5)]);
            line(&[(0.5, 5.0), (7.0, 5.0)]);
        }
        "switcher" => {
            line(&[
                (-2.0, -7.0),
                (-6.5, -7.0),
                (-6.5, 7.0),
                (6.5, 7.0),
                (6.5, -2.5),
            ]);
            painter.circle_stroke(p(1.5, -2.0), 3.0, s);
            line(&[(3.6, 0.1), (5.8, 2.3)]);
        }
        "book" => {
            line(&[
                (0.0, -4.5),
                (-2.5, -6.0),
                (-7.0, -6.0),
                (-7.0, 5.0),
                (-2.5, 5.0),
                (0.0, 6.5),
                (2.5, 5.0),
                (7.0, 5.0),
                (7.0, -6.0),
                (2.5, -6.0),
                (0.0, -4.5),
                (0.0, 6.5),
            ]);
        }
        "more" => {
            for x in [-5.0, 0.0, 5.0] {
                painter.circle_filled(p(x, 0.0), 1.4, c);
            }
        }
        "gear" => {
            painter.circle_stroke(o, 2.5, s);
            painter.circle_stroke(o, 5.5, s);
            for i in 0..8 {
                let d = Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4);
                painter.line_segment([o + d * 5.5, o + d * 7.5], Stroke::new(2.0, c));
            }
        }
        "help" => {
            painter.circle_stroke(o, 7.0, s);
            painter.text(
                o + vec2(0.0, 0.5),
                Align2::CENTER_CENTER,
                "?",
                FontId::proportional(11.0),
                c,
            );
        }
        "back" | "forward" => {
            let k = if name == "back" { 1.0 } else { -1.0 };
            line(&[(6.0 * k, 0.0), (-6.0 * k, 0.0)]);
            line(&[(-1.5 * k, -4.5), (-6.0 * k, 0.0), (-1.5 * k, 4.5)]);
        }
        "plus" => {
            line(&[(0.0, -6.0), (0.0, 6.0)]);
            line(&[(-6.0, 0.0), (6.0, 0.0)]);
        }
        "sync" => {
            // two arrows that go round
            for (from, to) in [(-160.0_f32, -25.0_f32), (20.0, 155.0)] {
                painter.add(Shape::Path(PathShape::line(arc(o, 6.0, from, to), s)));
                let at = to.to_radians();
                let end = o + vec2(6.0 * at.cos(), 6.0 * at.sin());
                // (the head points the way the arc goes)
                let (along, side) = (
                    vec2(-at.sin(), at.cos()) * 3.0,
                    vec2(at.cos(), at.sin()) * 3.0,
                );
                painter.add(Shape::line(
                    vec![end - along + side, end, end - along - side],
                    s,
                ));
            }
        }
        "history" => {
            // a clock
            painter.circle_stroke(o, 7.0, s);
            line(&[(0.0, -4.0), (0.0, 0.0), (3.0, 2.0)]);
        }
        "git" => {
            // a branch: a line of commits, and one that leaves it
            line(&[(-4.0, -3.3), (-4.0, 3.3)]);
            painter.circle_stroke(p(-4.0, -5.2), 1.9, s);
            painter.circle_stroke(p(-4.0, 5.2), 1.9, s);
            painter.circle_stroke(p(4.5, -2.5), 1.9, s);
            line(&[(4.5, -0.6), (4.5, 0.5), (2.0, 2.5), (-4.0, 2.5)]);
        }
        "agent" => {
            // a speech bubble with a spark in it
            line(&[
                (-7.0, -6.0),
                (7.0, -6.0),
                (7.0, 3.5),
                (-1.0, 3.5),
                (-4.5, 7.0),
                (-4.5, 3.5),
                (-7.0, 3.5),
                (-7.0, -6.0),
            ]);
            line(&[(0.0, -4.0), (0.0, 1.5)]);
            line(&[(-2.75, -1.25), (2.75, -1.25)]);
        }
        "close" => {
            line(&[(-4.5, -4.5), (4.5, 4.5)]);
            line(&[(4.5, -4.5), (-4.5, 4.5)]);
        }
        "backlinks" | "outgoing" => {
            // two chain links
            painter.add(Shape::Path(PathShape::line(
                arc(p(-2.5, 2.5), 3.2, 135.0, 315.0),
                s,
            )));
            painter.add(Shape::Path(PathShape::line(
                arc(p(2.5, -2.5), 3.2, -45.0, 135.0),
                s,
            )));
            line(&[(-2.0, 2.0), (2.0, -2.0)]);
            let (a, b) = if name == "backlinks" {
                ((7.0, 7.0), (3.5, 7.0))
            } else {
                ((3.5, 7.0), (7.0, 7.0))
            };
            line(&[a, b]);
        }
        "tags" => {
            line(&[(-2.0, -7.0), (-4.0, 7.0)]);
            line(&[(4.0, -7.0), (2.0, 7.0)]);
            line(&[(-6.5, -2.5), (6.5, -2.5)]);
            line(&[(-7.0, 2.5), (6.0, 2.5)]);
        }
        "outline" => {
            for (y, x) in [(-5.0, -7.0), (0.0, -3.5), (5.0, -3.5)] {
                line(&[(x, y), (7.0, y)]);
            }
        }
        "chev-right" => line(&[(-1.5, -4.0), (2.5, 0.0), (-1.5, 4.0)]),
        "chev-down" => line(&[(-4.0, -1.5), (0.0, 2.5), (4.0, -1.5)]),
        "up" => line(&[(-5.0, 2.5), (0.0, -2.5), (5.0, 2.5)]),
        "down" => line(&[(-5.0, -2.5), (0.0, 2.5), (5.0, -2.5)]),
        "split" | "split-down" => {
            rrect(-7.0, -6.0, 7.0, 6.0, 2.0);
            if name == "split" {
                line(&[(0.0, -6.0), (0.0, 6.0)]);
            } else {
                line(&[(-7.0, 0.0), (7.0, 0.0)]);
            }
        }
        "stack" => {
            rrect(-3.0, -6.0, 7.0, 6.0, 2.0);
            line(&[(-5.0, -5.0), (-5.0, 5.0)]);
            line(&[(-7.0, -4.0), (-7.0, 4.0)]);
        }
        "window" => {
            rrect(-7.0, -4.0, 4.0, 7.0, 2.0);
            line(&[(0.0, -7.0), (7.0, -7.0), (7.0, 0.0)]);
            line(&[(7.0, -7.0), (1.5, -1.5)]);
        }
        "play" => {
            painter.add(Shape::convex_polygon(
                vec![p(-4.0, -6.0), p(6.0, 0.0), p(-4.0, 6.0)],
                c,
                Stroke::NONE,
            ));
        }
        "pause" => {
            painter.rect_filled(Rect::from_min_max(p(-5.0, -6.0), p(-1.5, 6.0)), 1.0, c);
            painter.rect_filled(Rect::from_min_max(p(1.5, -6.0), p(5.0, 6.0)), 1.0, c);
        }
        "globe" => {
            painter.circle_stroke(o, 7.0, s);
            line(&[(-7.0, 0.0), (7.0, 0.0)]);
            painter.add(Shape::ellipse_stroke(o, vec2(3.0, 7.0), s));
        }
        "slides" => {
            rrect(-7.0, -6.0, 7.0, 3.0, 1.5);
            line(&[(0.0, 3.0), (0.0, 7.0)]);
            line(&[(-3.0, 7.0), (3.0, 7.0)]);
        }
        "pdf" => {
            line(&[
                (-5.0, -7.0),
                (2.0, -7.0),
                (6.0, -3.0),
                (6.0, 7.0),
                (-5.0, 7.0),
                (-5.0, -7.0),
            ]);
            line(&[(2.0, -7.0), (2.0, -3.0), (6.0, -3.0)]);
        }
        "trash" => {
            line(&[(-7.0, -4.5), (7.0, -4.5)]);
            line(&[(-2.5, -4.5), (-2.5, -7.0), (2.5, -7.0), (2.5, -4.5)]);
            line(&[(-5.5, -4.5), (-4.5, 7.0), (4.5, 7.0), (5.5, -4.5)]);
            line(&[(-1.5, -1.5), (-1.5, 4.0)]);
            line(&[(1.5, -1.5), (1.5, 4.0)]);
        }
        _ => {
            painter.text(
                o,
                Align2::CENTER_CENTER,
                name,
                FontId::proportional(15.0),
                c,
            );
        }
    }
}

fn arc(c: Pos2, r: f32, a0: f32, a1: f32) -> Vec<Pos2> {
    (0..=12)
        .map(|i| {
            let a = (a0 + (a1 - a0) * i as f32 / 12.0).to_radians();
            pos2(c.x + r * a.cos(), c.y + r * a.sin())
        })
        .collect()
}
