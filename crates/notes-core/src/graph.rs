//! The graph view without its drawing: one dot per note, where it stands, the links between
//! them, and the forces that move the dots until they rest. A frontend draws the dots at
//! `pos`, pans and zooms, and calls `step` once per frame while the graph is not settled.
use crate::paths;
use crate::vault::{LINKS, Made, Vault};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A place or a force on the plane of the graph: x and y.
pub type Vec2 = [f32; 2];

fn add(a: Vec2, b: Vec2) -> Vec2 {
    [a[0] + b[0], a[1] + b[1]]
}
fn sub(a: Vec2, b: Vec2) -> Vec2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn mul(a: Vec2, by: f32) -> Vec2 {
    [a[0] * by, a[1] * by]
}
fn div(a: Vec2, by: f32) -> Vec2 {
    [a[0] / by, a[1] / by]
}
fn length(a: Vec2) -> f32 {
    a[0].hypot(a[1])
}

/// The graph: one dot per note, where it stands, and the links between them. Made once for a
/// state of the notes and their links, then only moved: nothing is looked up by path or
/// searched for while it is drawn.
pub struct Graph {
    made: Made,
    /// the notes, in the order of the list: so a dot keeps its place when the list changes
    rels: Vec<PathBuf>,
    /// where each dot stands, in the order of `Vault::notes`; the middle of the graph is 0, 0
    pub pos: Vec<Vec2>,
    vel: Vec<Vec2>,
    /// one per link, by the positions of its two notes
    pub edges: Vec<(u32, u32)>,
    /// how many links each note has
    pub deg: Vec<f32>,
    /// nothing moves any more: no forces are worked out until the graph is made anew
    pub settled: bool,
}

impl Graph {
    /// The graph of the notes of `vault` and their links. `was` is the graph as it was shown
    /// until now: it is given back as it is when neither the notes nor their links changed,
    /// and otherwise the dots of the notes it had stay where they stood.
    pub fn of(vault: &Vault, was: Option<Graph>) -> Graph {
        let made = vault.made_of(LINKS);
        let was = match was {
            Some(g) if g.made == made => return g,
            was => was,
        };
        let stood: HashMap<PathBuf, Vec2> = was
            .map(|g| g.rels.into_iter().zip(g.pos).collect())
            .unwrap_or_default();
        let notes = vault.notes();
        let n = notes.len().max(1);
        let spiral = |i: usize| {
            let (sin, cos) = (i as f32 / n as f32 * std::f32::consts::TAU).sin_cos();
            mul([cos, sin], 60.0 + 8.0 * i as f32)
        };
        let pos: Vec<Vec2> = notes
            .iter()
            .enumerate()
            .map(|(i, note)| stood.get(&note.rel).copied().unwrap_or_else(|| spiral(i)))
            .collect();
        let (mut edges, mut deg) = (vec![], vec![0.0; pos.len()]);
        for (i, note) in notes.iter().enumerate() {
            for j in vault
                .targets(note)
                .iter()
                .filter_map(|to| vault.note_at(to))
                .filter(|j| *j != i)
            {
                edges.push((i as u32, j as u32));
                deg[i] += 1.0;
                deg[j] += 1.0;
            }
        }
        Graph {
            made,
            rels: notes.iter().map(|n| n.rel.clone()).collect(),
            vel: vec![[0.0; 2]; pos.len()],
            pos,
            edges,
            deg,
            settled: false,
        }
    }

    /// The file or folder `from` is at `to` now: the dots stay where they are under their
    /// new names.
    pub fn moved(&mut self, from: &Path, to: &Path) {
        for rel in &mut self.rels {
            if let Some(n) = paths::moved(rel, from, to) {
                *rel = n;
            }
        }
    }

    /// How large the dot of the note `i` is drawn, as its radius where nothing is zoomed: a
    /// note with more links has a larger dot.
    pub fn radius(&self, i: usize) -> f32 {
        4.0 + self.deg[i].sqrt() * 1.5
    }

    /// One step of the forces: the dots push each other away, a link pulls its two dots
    /// together, and all are drawn to the middle. False once nothing moves any more (the
    /// graph is `settled`, and a further step does nothing).
    pub fn step(&mut self) -> bool {
        if self.settled {
            return false;
        }
        let mut force = repulsion(&self.pos);
        for (f, pos) in force.iter_mut().zip(&self.pos) {
            *f = sub(*f, mul(*pos, 0.01)); // towards the middle
        }
        for &(a, b) in &self.edges {
            let (a, b) = (a as usize, b as usize);
            let d = sub(self.pos[b], self.pos[a]);
            let f = mul(mul(d, 0.02), 1.0 - 70.0 / length(d).max(1.0));
            force[a] = add(force[a], f);
            force[b] = sub(force[b], f);
        }
        let mut moving = false;
        for ((v, pos), f) in self.vel.iter_mut().zip(&mut self.pos).zip(force) {
            *v = mul(add(*v, f), 0.6);
            moving |= length(*v) > 0.05;
            *pos = add(*pos, *v);
        }
        self.settled = !moving;
        moving
    }
}

/// How strongly the dot at `p` is pushed away by `mass` dots at `from`.
fn push(p: Vec2, from: Vec2, mass: f32) -> Vec2 {
    let d = sub(p, from);
    let dist2 = (d[0] * d[0] + d[1] * d[1]).max(25.0);
    mul(mul(div(d, dist2.sqrt()), 2500.0 / dist2), mass)
}

/// The force that pushes each dot away from all the others. Up to a good thousand dots
/// every pair is worked out. Beyond that the plane is divided into squares within squares
/// (Barnes and Hut): a square that is far away, for its size, pushes as one dot of its
/// weight, which makes n·log n of n².
fn repulsion(pos: &[Vec2]) -> Vec<Vec2> {
    let mut force = vec![[0.0; 2]; pos.len()];
    if pos.len() <= 1200 {
        for i in 0..pos.len() {
            for j in i + 1..pos.len() {
                let f = push(pos[i], pos[j], 1.0);
                force[i] = add(force[i], f);
                force[j] = sub(force[j], f);
            }
        }
        return force;
    }
    // a square: its middle and half its side, the dots in it (their sum, their number), its
    // four quarters once it is divided (0: not there), and the dot that is alone in it
    struct Cell {
        mid: Vec2,
        half: f32,
        sum: Vec2,
        mass: f32,
        kids: [u32; 4],
        dot: u32,
    }
    const NONE: u32 = u32::MAX;
    fn cell(mid: Vec2, half: f32) -> Cell {
        Cell {
            mid,
            half,
            sum: [0.0; 2],
            mass: 0.0,
            kids: [0; 4],
            dot: NONE,
        }
    }
    /// The quarter of the square `at` that `q` lies in, made if it is not there yet.
    fn quarter(cells: &mut Vec<Cell>, at: usize, q: Vec2) -> usize {
        let (mid, half) = (cells[at].mid, cells[at].half / 2.0);
        let (right, low) = (q[0] > mid[0], q[1] > mid[1]);
        let k = right as usize + 2 * low as usize;
        if cells[at].kids[k] == 0 {
            cells.push(cell(
                add(
                    mid,
                    [
                        if right { half } else { -half },
                        if low { half } else { -half },
                    ],
                ),
                half,
            ));
            cells[at].kids[k] = (cells.len() - 1) as u32;
        }
        cells[at].kids[k] as usize
    }
    let (lo, hi) = pos
        .iter()
        .fold(([f32::MAX; 2], [f32::MIN; 2]), |(lo, hi), p| {
            (
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            )
        });
    let side = sub(hi, lo);
    let mut cells = vec![cell(
        div(add(lo, hi), 2.0),
        (side[0].max(side[1]) / 2.0).max(1.0),
    )];
    for (i, p) in pos.iter().enumerate() {
        let mut at = 0;
        loop {
            cells[at].sum = add(cells[at].sum, *p);
            cells[at].mass += 1.0;
            if cells[at].mass == 1.0 {
                cells[at].dot = i as u32; // alone in this square
                break;
            }
            if cells[at].half < 0.01 {
                break; // dots on one spot: they stay one weight
            }
            // the square is divided: the dot that was alone in it goes one step down first
            let alone = std::mem::replace(&mut cells[at].dot, NONE);
            if alone != NONE {
                let q = pos[alone as usize];
                let k = quarter(&mut cells, at, q);
                cells[k].sum = add(cells[k].sum, q);
                cells[k].mass += 1.0;
                cells[k].dot = alone;
            }
            at = quarter(&mut cells, at, *p);
        }
    }
    let mut todo = vec![];
    for (i, p) in pos.iter().enumerate() {
        todo.push(0u32);
        while let Some(at) = todo.pop() {
            let c = &cells[at as usize];
            let weight = div(c.sum, c.mass);
            if c.dot == i as u32 {
                // the dot itself
            } else if c.dot != NONE || c.half * 2.0 < 0.8 * length(sub(*p, weight)) {
                force[i] = add(force[i], push(*p, weight, c.mass)); // one other dot, or a square far away
            } else if c.kids == [0; 4] {
                // dots on one spot; this one may be among them
                let off = sub(c.mid, *p);
                let among = off[0].abs().max(off[1].abs()) <= c.half;
                force[i] = add(force[i], push(*p, weight, c.mass - among as u8 as f32));
            } else {
                todo.extend(c.kids.iter().filter(|k| **k != 0));
            }
        }
    }
    force
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// `got` is `want`, as far as the sine and the root of another machine may differ.
    fn same(got: &[Vec2], want: &[Vec2]) {
        assert_eq!(got.len(), want.len());
        for (i, (g, w)) in got.iter().zip(want).enumerate() {
            assert!(
                (g[0] - w[0]).abs() < 1e-3 && (g[1] - w[1]).abs() < 1e-3,
                "dot {i}: {g:?}, not {w:?}"
            );
        }
    }

    /// The numbers are those of the graph view of the window as it was before its layout
    /// came here: the same vault, the same steps, the same places.
    #[test]
    fn a_vault_is_laid_out_as_the_window_did() {
        let dir = std::env::temp_dir().join(format!("nv-core-graph-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub")).unwrap();
        // links both ways, twice, to itself, to no note, into a folder; a note with none
        for (f, t) in [
            (
                "Alpha.md",
                "[[Beta]] and [[Gamma]], [[Alpha]] itself, [[Nowhere]]",
            ),
            ("Beta.md", "[[Gamma]] [[sub/Delta]]"),
            ("Gamma.md", "[[Alpha]]"),
            ("sub/Delta.md", "[[Epsilon]] [[Beta]]"),
            ("Epsilon.md", "no links"),
            ("Zeta.md", "[[Epsilon]] [[Epsilon]]"),
            ("Lonely.md", "alone"),
        ] {
            fs::write(dir.join(f), t).unwrap();
        }
        let mut vault = Vault::open(dir.clone());
        let mut g = Graph::of(&vault, None);
        assert_eq!(
            g.edges,
            [
                (0, 1),
                (0, 3),
                (1, 3),
                (1, 5),
                (3, 0),
                (5, 2),
                (5, 1),
                (6, 2),
                (6, 2)
            ]
        );
        assert_eq!(g.deg, [3.0, 4.0, 3.0, 3.0, 0.0, 3.0, 2.0]);
        assert_eq!((g.radius(1), g.radius(4)), (7.0, 4.0));
        assert!(g.step());
        same(
            &g.pos,
            &[
                [58.48437, 0.011270035],
                [40.98524, 51.356327],
                [-15.78449, 70.659584],
                [-73.48074, 36.058796],
                [-82.78826, -39.896446],
                [-21.273323, -94.03021],
                [66.02525, -81.95309],
            ],
        );
        for _ in 1..40 {
            g = Graph::of(&vault, Some(g)); // nothing changed: the graph as it is
            g.step();
        }
        same(
            &g.pos,
            &[
                [49.149883, 2.0565047],
                [28.899612, 58.06582],
                [-1.1456766, 11.022744],
                [-43.642406, 42.130093],
                [-92.18065, -43.90758],
                [-10.38193, -41.270134],
                [53.849876, -60.18249],
            ],
        );

        // a note comes: it is the third of the list; the others stay where they stood
        fs::write(dir.join("Come.md"), "[[Lonely]] [[Zeta]]").unwrap();
        vault.rescan();
        g = Graph::of(&vault, Some(g));
        assert_eq!(
            g.edges,
            [
                (0, 1),
                (0, 4),
                (1, 4),
                (1, 6),
                (2, 5),
                (2, 7),
                (4, 0),
                (6, 3),
                (6, 1),
                (7, 3),
                (7, 3)
            ]
        );
        assert_eq!(g.deg, [3.0, 4.0, 2.0, 3.0, 3.0, 1.0, 3.0, 3.0]);
        for _ in 0..20 {
            g.step();
        }
        assert!(!g.settled);
        same(
            &g.pos,
            &[
                [56.14436, 3.1692345],
                [38.109028, 52.07072],
                [-13.751977, 64.34124],
                [-1.9421792, 3.77474],
                [-46.290928, 33.16815],
                [-84.06545, -24.471397],
                [-9.579606, -49.14501],
                [49.756466, -49.880997],
            ],
        );

        // until nothing moves any more
        let mut steps = 60;
        while g.step() {
            steps += 1;
        }
        assert!(g.settled && !g.step());
        assert_eq!(steps + 1, 754);
        same(
            &g.pos,
            &[
                [48.356125, 97.31928],
                [-5.5295353, 51.0963],
                [-77.148605, -32.798073],
                [53.023075, -80.78571],
                [76.78658, 28.696495],
                [-87.819, 43.793503],
                [15.504571, -17.704477],
                [-23.173468, -89.61664],
            ],
        );

        // a renamed note keeps its dot
        let at = g.pos[5];
        g.moved(Path::new("Lonely.md"), Path::new("Apart.md"));
        vault.rename(Path::new("Lonely.md"), "Apart", &mut ());
        g = Graph::of(&vault, Some(g));
        assert_eq!(g.pos[vault.note_at(Path::new("Apart.md")).unwrap()], at);
        let _ = fs::remove_dir_all(dir);
    }

    /// Beyond a good thousand dots the far ones push as one: the forces the window had.
    #[test]
    fn many_dots_push_as_the_window_had_it() {
        let mut pos: Vec<Vec2> = (0..1500)
            .map(|i| {
                let (sin, cos) = (i as f32 * 0.37).sin_cos();
                add(
                    mul([cos, sin], 20.0 + 3.0 * i as f32),
                    [(i % 7) as f32, (i % 11) as f32],
                )
            })
            .collect();
        let f = repulsion(&pos);
        same(
            &[0, 1, 2, 700, 1499].map(|i| f[i]),
            &[
                [-3.9757972, -35.184517],
                [14.966137, -4.8762994],
                [14.90172, 7.2360973],
                [0.021970041, -0.048459828],
                [-0.7754896, 1.0249904],
            ],
        );
        // five dots on one spot among them
        for i in 0..5 {
            pos[100 + i] = pos[100];
        }
        let f = repulsion(&pos);
        same(
            &[0, 100, 104, 1499].map(|i| f[i]),
            &[
                [-3.9762225, -35.09748],
                [1.4585361, -1.2558992],
                [1.4585361, -1.2574251],
                [-0.7755092, 1.0248827],
            ],
        );
    }
}
