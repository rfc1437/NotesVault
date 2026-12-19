//! A map view without its map: which rows have a place on it, in what color, and the zoom
//! levels the view allows. The map itself is the frontend's.
use super::expr::{Env, Index, Value, display};
use super::{Base, Results, View, prop_expr};

/// Position and zoom of a map view, kept while it is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapState {
    pub lat: f64,
    pub lon: f64,
    pub zoom: f64,
    /// still showing the automatic view, made for this size (width, height)
    pub auto: Option<[f32; 2]>,
}

/// Beyond the last tile level (19) the tiles are drawn larger: up to 8 times.
pub const MAX_ZOOM: f64 = 22.0;

/// `"48.85, 2.29"`, `[48.85, 2.29]` or `["48.85", "2.29"]`.
pub fn coords(v: &Value, ix: &Index) -> Option<(f64, f64)> {
    let num = |v: &Value| -> Option<f64> {
        match v {
            Value::Num(n) => Some(*n),
            other => display(ix, other).trim().parse().ok(),
        }
    };
    let (lat, lon) = match v {
        Value::List(l) if l.len() >= 2 => (num(&l[0])?, num(&l[1])?),
        other => {
            let s = display(ix, other);
            let (a, b) = s.split_once(',')?;
            (a.trim().parse().ok()?, b.trim().parse().ok()?)
        }
    };
    ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then_some((lat, lon))
}

/// The zoom levels a view allows and the one it opens with, of its `minZoom`, `maxZoom` and
/// `defaultZoom`: numbers that are finite, within what tiles there are, the least no more
/// than the most, and the first zoom between them. What is not such a number counts as not given.
pub fn zooms(view: &View) -> (f64, f64, Option<f64>) {
    let get = |k: &str| {
        view.opt_f(k)
            .map(|z| z as f64)
            .filter(|z| z.is_finite())
            .map(|z| z.clamp(0.0, MAX_ZOOM))
    };
    let (a, b) = (
        get("minZoom").unwrap_or(1.0),
        get("maxZoom").unwrap_or(18.0),
    );
    let (min, max) = (a.min(b), a.max(b));
    (min, max, get("defaultZoom").map(|z| z.clamp(min, max)))
}

/// The color a marker names, as red, green and blue: `#rgb`, `#rrggbb` or one of a few
/// names. `None` for anything else, so the caller draws it in its own color.
pub fn marker_color(s: &str) -> Option<[u8; 3]> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix('#') {
        let h = if h.len() == 3 {
            h.chars().flat_map(|c| [c, c]).collect()
        } else {
            h.to_string()
        };
        if let Ok(n) = u32::from_str_radix(&h, 16) {
            return Some([(n >> 16) as u8, (n >> 8) as u8, n as u8]);
        }
    }
    Some(match s.to_lowercase().as_str() {
        "red" => [0xe5, 0x48, 0x4d],
        "orange" => [0xf0, 0x8c, 0x2e],
        "yellow" => [0xe0, 0xb9, 0x2b],
        "green" => [0x3f, 0xa3, 0x5b],
        "blue" => [0x3b, 0x82, 0xf6],
        "purple" => [0x8b, 0x5c, 0xf6],
        "pink" => [0xe8, 0x5d, 0xa6],
        "black" => [0, 0, 0],
        "white" => [0xff, 0xff, 0xff],
        _ => return None,
    })
}

/// A row with a place on the map.
#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    /// the row of the index
    pub row: usize,
    pub lat: f64,
    pub lon: f64,
    /// the color its `markerColor` names (`marker_color`), if it names one
    pub color: Option<[u8; 3]>,
}

/// What the property `prop` is for a row of the index (nothing where it fails).
pub fn value_of(base: &Base, ix: &Index, row: usize, prop: &str) -> Value {
    let mut env = Env {
        ix,
        row,
        this: None,
        formulas: &base.formulas,
        vars: vec![],
        depth: 0,
    };
    env.eval(&prop_expr(prop)).unwrap_or(Value::Null)
}

/// The rows of a view that have coordinates (its `coordinates` property), in the order they
/// are shown. `None` where the view names no such property.
pub fn pins(base: &Base, view: &View, res: &Results, ix: &Index) -> Option<Vec<Pin>> {
    #[cfg(any(test, feature = "test-hooks"))]
    crate::test_hooks::bump(&crate::test_hooks::MAP_PINS);
    let cprop = view.opt("coordinates")?;
    let color = view.opt("markerColor");
    let pin = |r: &super::OutRow| {
        let (lat, lon) = coords(&value_of(base, ix, r.row, &cprop), ix)?;
        Some(Pin {
            row: r.row,
            lat,
            lon,
            color: color
                .as_ref()
                .and_then(|c| marker_color(&display(ix, &value_of(base, ix, r.row, c)))),
        })
    };
    Some(
        res.groups
            .iter()
            .flat_map(|g| g.rows.iter())
            .filter_map(pin)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bases::expr::Row;
    use crate::bases::run;

    #[test]
    fn rows_with_coordinates_are_pins() {
        let s = |t: &str| Value::Str(t.into());
        let row = |n: &str, props: Vec<(&str, Value)>| Row {
            path: format!("{n}.md"),
            name: format!("{n}.md"),
            basename: n.into(),
            ext: "md".into(),
            props: props.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
            ..Default::default()
        };
        let ix = Index::new(vec![
            row("Paris", vec![("at", s("48.85, 2.29")), ("color", s("red"))]),
            row("Nowhere", vec![("at", s("soon"))]),
            row(
                "Suva",
                vec![
                    ("at", Value::List(vec![s("-17.7"), Value::Num(178.4)])),
                    ("color", s("#0f0")),
                ],
            ),
            row("Off", vec![("at", s("91, 0"))]),
            row("Plain", vec![("at", s("0,0")), ("color", s("mauve"))]),
        ]);
        let b = Base::parse(
            "views:\n  - type: map\n    coordinates: note.at\n    markerColor: note.color\n    sort:\n      - property: file.name\n        direction: DESC\n  - type: map\n",
        );
        let res = run(&b, 0, &ix, None, "");
        let got = pins(&b, &b.views[0], &res, &ix).unwrap();
        assert_eq!(
            got,
            [
                Pin {
                    row: 2,
                    lat: -17.7,
                    lon: 178.4,
                    color: Some([0, 0xff, 0])
                },
                Pin {
                    row: 4,
                    lat: 0.0,
                    lon: 0.0,
                    color: None
                },
                Pin {
                    row: 0,
                    lat: 48.85,
                    lon: 2.29,
                    color: Some([0xe5, 0x48, 0x4d])
                }
            ]
        );
        assert_eq!(
            pins(&b, &b.views[1], &run(&b, 1, &ix, None, ""), &ix),
            None,
            "no property to take them from"
        );
        assert_eq!(
            [
                marker_color(" #1a2B3c "),
                marker_color("White"),
                marker_color("#12345g"),
                marker_color("")
            ],
            [Some([0x1a, 0x2b, 0x3c]), Some([0xff; 3]), None, None]
        );
        assert_eq!(
            coords(&Value::Str("48.8, 2.3".into()), &ix),
            Some((48.8, 2.3))
        );
        assert_eq!(coords(&Value::Str("hello".into()), &ix), None);
        let view = |y: &str| Base::parse(&format!("views:\n  - type: map\n{y}")).views[0].clone();
        assert_eq!(zooms(&view("")), (1.0, 18.0, None));
        assert_eq!(
            zooms(&view(
                "    minZoom: 12\n    maxZoom: 3\n    defaultZoom: 15\n"
            )),
            (3.0, 12.0, Some(12.0))
        );
        assert_eq!(
            zooms(&view(
                "    minZoom: 4\n    defaultZoom: -50\n    maxZoom: 1e30\n"
            )),
            (4.0, MAX_ZOOM, Some(4.0))
        );
    }
}
