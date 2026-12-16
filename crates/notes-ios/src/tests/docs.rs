//! The documents the app has open, on the host: a canvas and a base through their
//! operations and getters, with the file each save leaves compared with what the core's
//! own writer makes of the same changes (the window's and the terminal's); the graph, a
//! Mermaid chart and Live Preview against the core's functions.
use super::*;
use notes_core::bases::shown::{Op as ShownOp, Shown};
use notes_core::bases::{Base, expr::Index};
use notes_core::canvas::{Board, Card as CoreCard, Doc, Op as BoardOp};

fn units(s: &str) -> u32 {
    s.encode_utf16().count() as u32
}

/// The UTF-16 units `start` to before `end` of `text`.
fn slice(text: &str, start: u32, end: u32) -> String {
    let all: Vec<u16> = text.encode_utf16().collect();
    String::from_utf16(&all[start as usize..end as usize]).unwrap()
}

// ---------- a canvas ----------

/// A canvas as Obsidian could have written it: numbers with a fraction, sides, fields the
/// app does not know.
const BOARD: &str = r##"{"nodes":[{"id":"g","type":"group","x":-20,"y":-40,"width":900,"height":500,"label":"Pläne 😀","background":"bg.png"},{"id":"a","type":"text","x":0,"y":0.5,"width":200.0,"height":60,"text":"# Eins","color":"3","styleAttributes":{"shape":"pill"}},{"id":"b","type":"file","x":600,"y":0,"width":200,"height":100,"file":"Plan.md","subpath":"#Goals"},{"id":"c","type":"link","x":0,"y":300,"width":200,"height":100,"url":"https://example.org"}],"edges":[{"id":"e1","fromNode":"a","toNode":"b","fromSide":"right","toSide":"left","color":"#ff8000","label":"leads to","toEnd":"arrow"},{"id":"e2","fromNode":"c","toNode":"a"},{"id":"e3","fromNode":"c","toNode":"nowhere"}],"metadata":{"version":"1.0-1.0"}}"##;

fn pt(x: f32, y: f32) -> Point {
    Point { x, y }
}

/// The file the window would have written after these changes of `BOARD`.
fn board_written(ops: Vec<BoardOp>, made: &[String]) -> String {
    let mut board = Board::new(Doc::parse(BOARD).unwrap());
    let mut made = made.iter();
    for op in ops {
        // (a card or arrow that is made gets a name of its own each time: the one the app's got)
        let (cards, arrows) = (board.doc.nodes.len(), board.doc.edges.len());
        if board.apply(op).is_some() {
            let id = made.next().unwrap().clone();
            if board.doc.nodes.len() > cards {
                board.sel = Some(id.clone());
                board.doc.nodes.last_mut().unwrap().id = id;
            } else if board.doc.edges.len() > arrows {
                board.doc.edges.last_mut().unwrap().id = id;
            }
        }
    }
    serde_json::to_string_pretty(&board.doc).unwrap()
}

/// A canvas is shown as flat data: its cards with what they are and their colors, its
/// arrows with their curves, its bounds.
#[test]
fn a_canvas_is_shown_as_flat_data() {
    let run = Run::start(
        "canvas-shown",
        &[("Board.canvas", BOARD), ("Plan.md", "plan\n")],
    );
    assert_eq!(
        run.app.canvas("Board.canvas".into(), 1.0),
        None,
        "no tab shows it yet"
    );
    run.open("Board.canvas");
    assert_eq!(run.app.tabs().tabs[0].kind, TabKind::Canvas);
    let c = run.app.canvas("Board.canvas".into(), 1.0).unwrap();
    let cards: Vec<(&str, &Card, Option<Rgb>)> = c
        .cards
        .iter()
        .map(|k| (k.id.as_str(), &k.card, k.color))
        .collect();
    assert_eq!(
        cards,
        [
            (
                "g",
                &Card::Group {
                    label: "Pläne 😀".into()
                },
                None
            ),
            (
                "a",
                &Card::Text {
                    text: "# Eins".into()
                },
                Some(Rgb {
                    r: 0xe0,
                    g: 0xac,
                    b: 0x00
                })
            ),
            (
                "b",
                &Card::File {
                    file: "Plan.md".into(),
                    subpath: "#Goals".into()
                },
                None
            ),
            (
                "c",
                &Card::Link {
                    url: "https://example.org".into()
                },
                None
            ),
        ]
    );
    assert_eq!(
        c.cards[1].frame,
        Frame {
            x: 0.0,
            y: 0.5,
            width: 200.0,
            height: 60.0
        }
    );
    assert_eq!(c.cards[1].color_name.as_deref(), Some("3"));
    assert_eq!(
        c.bounds,
        Some(Frame {
            x: -20.0,
            y: -40.0,
            width: 900.0,
            height: 500.0
        })
    );
    assert_eq!((&c.selected, &c.editing, &c.linking), (&None, &None, &None));
    // an arrow whose card is not there is not drawn (and stays in the file)
    assert_eq!(
        c.arrows
            .iter()
            .map(|a| (
                a.id.as_str(),
                a.from.as_str(),
                a.to.as_str(),
                a.label.as_deref(),
                a.color
            ))
            .collect::<Vec<_>>(),
        [
            (
                "e1",
                "a",
                "b",
                Some("leads to"),
                Some(Rgb {
                    r: 0xff,
                    g: 0x80,
                    b: 0
                })
            ),
            ("e2", "c", "a", None, None)
        ]
    );
    // its curve is the core's, from the side it names to the side it names
    let doc = Doc::parse(BOARD).unwrap();
    let curve =
        notes_core::canvas::edge_curve(&doc.edges[0], doc.nodes[1].rect(), doc.nodes[2].rect());
    assert_eq!(c.arrows[0].curve, curve.map(Point::from));
    assert_eq!(
        (c.arrows[0].curve[0], c.arrows[0].curve[3]),
        (pt(200.0, 30.5), pt(600.0, 50.0))
    );
    // shown smaller, an arrow bends further for its length: the same ends, other points between
    let small = run.app.canvas("Board.canvas".into(), 0.25).unwrap();
    assert_eq!(
        (small.arrows[0].curve[0], small.arrows[0].curve[3]),
        (pt(200.0, 30.5), pt(600.0, 50.0))
    );
    assert!(small.arrows[0].curve[1].x > c.arrows[0].curve[1].x);
    // (a size that is none is the size of the board)
    assert_eq!(run.app.canvas("Board.canvas".into(), f32::NAN), Some(c));

    // what a gesture hits: a card before the group behind it, a group by its top strip, an arrow near its curve
    let at = |x, y| run.app.canvas_card_at("Board.canvas".into(), pt(x, y));
    assert_eq!(
        [
            at(10.0, 10.0),
            at(400.0, -30.0),
            at(400.0, 200.0),
            at(5000.0, 0.0)
        ],
        [Some(1), Some(0), None, None]
    );
    let arrow = |x, y| {
        run.app
            .canvas_arrow_at("Board.canvas".into(), pt(x, y), 1.0, 6.0)
    };
    assert_eq!(
        [arrow(400.0, 40.0), arrow(400.0, 200.0)],
        [Some("e1".to_string()), None]
    );
    assert_eq!(
        run.app
            .canvas_card_at("Nothing.canvas".into(), pt(0.0, 0.0)),
        None
    );
    run.end();
}

/// What selects and edits changes nothing of the document: the file stays as it was read,
/// byte for byte. A change is saved, and the file is what the window writes for it.
#[test]
fn a_canvas_is_changed_and_saved_as_the_window_saves_it() {
    let run = Run::start("canvas-saved", &[("Board.canvas", BOARD)]);
    run.open("Board.canvas");
    let act = |op: CanvasOp| run.app.canvas_do("Board.canvas".into(), op);
    let shown = || run.app.canvas("Board.canvas".into(), 1.0).unwrap();
    for op in [
        CanvasOp::Select {
            id: Some("a".into()),
        },
        CanvasOp::Edit { id: "a".into() },
    ] {
        assert_eq!(act(op), None);
    }
    assert_eq!(
        (shown().selected.as_deref(), shown().editing.as_deref()),
        (Some("a"), Some("a"))
    );
    // an arrow being drawn, let go nowhere, and one that names a card that is not there
    act(CanvasOp::StartLink {
        from: "a".into(),
        side: Side::Bottom,
    });
    assert_eq!(
        shown().linking,
        Some(Linking {
            from: "a".into(),
            side: Side::Bottom,
            at: pt(100.0, 60.5)
        })
    );
    for op in [
        CanvasOp::EndLink { at: None },
        CanvasOp::EndEdit,
        CanvasOp::Select { id: None },
        CanvasOp::DeleteArrow { id: "none".into() },
        CanvasOp::Move {
            card: 99,
            by: pt(1.0, 1.0),
        },
        CanvasOp::Move {
            card: 1,
            by: pt(f32::NAN, 1.0),
        },
        CanvasOp::Connect {
            from: "a".into(),
            from_side: None,
            to: "none".into(),
            to_side: None,
        },
    ] {
        assert_eq!(act(op), None);
    }
    assert_eq!(shown().linking, None);
    // what sets what is there already is no change either: the color a card has, its text, no way moved
    for op in [
        CanvasOp::Color {
            card: 1,
            color: Some("3".into()),
        },
        CanvasOp::Color {
            card: 2,
            color: None,
        },
        CanvasOp::Move {
            card: 1,
            by: pt(0.0, 0.0),
        },
        CanvasOp::Resize {
            card: 1,
            by: pt(0.0, 0.0),
        },
        CanvasOp::Text {
            card: 1,
            text: "# Eins".into(),
            needs: 60.0,
        },
        CanvasOp::Delete { id: "none".into() },
        CanvasOp::Disconnect { id: "g".into() },
    ] {
        assert_eq!(act(op), None);
    }
    run.app.background();
    assert_eq!(
        run.file("Board.canvas"),
        BOARD,
        "an untouched canvas is not written"
    );
    assert_eq!(
        run.app.doc_text("Board.canvas".into()).as_deref(),
        Some(BOARD)
    );

    // changes: each is in the getter at once, and in the file after the save
    act(CanvasOp::Move {
        card: 1,
        by: pt(10.0, -5.5),
    });
    // (its text is asked for before it is saved: as it will be written, not as it was read)
    assert_eq!(
        run.app.doc_text("Board.canvas".into()),
        Some(board_written(
            vec![BoardOp::Move {
                card: 1,
                by: [10.0, -5.5]
            }],
            &[]
        ))
    );
    assert_eq!(run.file("Board.canvas"), BOARD);
    act(CanvasOp::Resize {
        card: 2,
        by: pt(50.0, -500.0),
    });
    act(CanvasOp::Color {
        card: 3,
        color: Some("#00ff00".into()),
    });
    let text = act(CanvasOp::Add {
        card: Card::Text {
            text: "größer 😀".into(),
        },
        center: pt(1000.0, 1000.0),
    })
    .unwrap();
    assert_eq!(
        (shown().selected, shown().editing),
        (Some(text.clone()), Some(text.clone()))
    );
    act(CanvasOp::Text {
        card: 4,
        text: "größer 😀\nzwei".into(),
        needs: 90.0,
    });
    act(CanvasOp::EndEdit);
    let group = act(CanvasOp::Add {
        card: Card::Group {
            label: "Gruppe".into(),
        },
        center: pt(0.0, 2000.0),
    })
    .unwrap();
    let arrow = act(CanvasOp::Connect {
        from: "a".into(),
        from_side: Some(Side::Top),
        to: text.clone(),
        to_side: None,
    })
    .unwrap();
    act(CanvasOp::StartLink {
        from: "b".into(),
        side: Side::Left,
    });
    let drawn = act(CanvasOp::EndLink {
        at: Some(pt(10.0, 390.0)),
    })
    .unwrap();
    act(CanvasOp::DeleteArrow { id: "e2".into() });
    let c = shown();
    assert_eq!(
        c.cards[1].frame,
        Frame {
            x: 10.0,
            y: -5.0,
            width: 200.0,
            height: 60.0
        }
    );
    assert_eq!(
        c.cards[2].frame,
        Frame {
            x: 600.0,
            y: 0.0,
            width: 250.0,
            height: 40.0
        }
    );
    assert_eq!(
        (c.cards[3].color, &c.cards[4].card, c.cards[4].frame.height),
        (
            Some(Rgb {
                r: 0,
                g: 0xff,
                b: 0
            }),
            &Card::Text {
                text: "größer 😀\nzwei".into()
            },
            90.0
        )
    );
    assert_eq!(
        c.arrows.iter().map(|a| a.id.clone()).collect::<Vec<_>>(),
        ["e1".to_string(), arrow.clone(), drawn.clone()]
    );
    // (let go over the link card, nearest its left side)
    assert_eq!(
        (
            c.arrows[2].from.as_str(),
            c.arrows[2].to.as_str(),
            c.arrows[2].curve[3]
        ),
        ("b", "c", pt(0.0, 350.0))
    );

    run.app.background();
    let side = |s: &str| Some(s.to_string());
    let ops = vec![
        BoardOp::Move {
            card: 1,
            by: [10.0, -5.5],
        },
        BoardOp::Resize {
            card: 2,
            by: [50.0, -500.0],
        },
        BoardOp::Color {
            card: 3,
            color: Some("#00ff00".into()),
        },
        BoardOp::Add {
            card: CoreCard::Text("größer 😀".into()),
            center: [1000.0, 1000.0],
        },
        BoardOp::Text {
            card: 4,
            text: "größer 😀\nzwei".into(),
            needs: 90.0,
        },
        BoardOp::EndEdit,
        BoardOp::Add {
            card: CoreCard::Group("Gruppe".into()),
            center: [0.0, 2000.0],
        },
        BoardOp::Connect {
            from: "a".into(),
            from_side: side("top"),
            to: text.clone(),
            to_side: None,
        },
        BoardOp::StartLink {
            from: "b".into(),
            side: "left",
        },
        BoardOp::EndLink(Some([10.0, 390.0])),
        BoardOp::DeleteArrow("e2".into()),
    ];
    let written = run.file("Board.canvas");
    assert_eq!(
        written,
        board_written(ops, &[text.clone(), group, arrow, drawn])
    );
    // what was not touched is written as it was read: the fraction, the unknown fields, the arrow to nowhere
    assert!(
        written.contains("\"styleAttributes\"")
            && written.contains("\"y\": 0,")
            && written.contains("\"nowhere\"")
            && written.contains("\"version\": \"1.0-1.0\""),
        "{written}"
    );

    // saved by the thread itself as well, shortly after the last change
    run.heard();
    act(CanvasOp::Delete { id: text });
    act(CanvasOp::Disconnect { id: "a".into() });
    run.wait_for(&Effect::Written {
        rel: "Board.canvas".into(),
    });
    let c = shown();
    assert_eq!((c.cards.len(), c.arrows.len(), c.selected), (5, 1, None));
    assert!(!run.file("Board.canvas").contains("größer"));
    run.end();
}

/// Each operation of the app is the core's operation of that name.
#[test]
fn every_canvas_operation_is_the_cores() {
    let s = |x: &str| x.to_string();
    let walked: Vec<(CanvasOp, BoardOp)> = vec![
        (
            CanvasOp::Add {
                card: Card::File {
                    file: s("A.md"),
                    subpath: s("#H"),
                },
                center: pt(1.0, 2.0),
            },
            BoardOp::Add {
                card: CoreCard::File {
                    file: s("A.md"),
                    subpath: s("#H"),
                },
                center: [1.0, 2.0],
            },
        ),
        (
            CanvasOp::Add {
                card: Card::Link { url: s("u") },
                center: pt(0.0, 0.0),
            },
            BoardOp::Add {
                card: CoreCard::Link(s("u")),
                center: [0.0, 0.0],
            },
        ),
        (
            CanvasOp::Add {
                card: Card::Other { kind: s("k") },
                center: pt(0.0, 0.0),
            },
            BoardOp::Add {
                card: CoreCard::Other(s("k")),
                center: [0.0, 0.0],
            },
        ),
        (
            CanvasOp::Select { id: Some(s("a")) },
            BoardOp::Select(Some(s("a"))),
        ),
        (CanvasOp::Edit { id: s("a") }, BoardOp::Edit(s("a"))),
        (CanvasOp::EndEdit, BoardOp::EndEdit),
        (
            CanvasOp::Move {
                card: 3,
                by: pt(1.5, -2.0),
            },
            BoardOp::Move {
                card: 3,
                by: [1.5, -2.0],
            },
        ),
        (
            CanvasOp::Resize {
                card: 4,
                by: pt(-1.0, 2.0),
            },
            BoardOp::Resize {
                card: 4,
                by: [-1.0, 2.0],
            },
        ),
        (
            CanvasOp::Text {
                card: 5,
                text: s("t 😀"),
                needs: 80.0,
            },
            BoardOp::Text {
                card: 5,
                text: s("t 😀"),
                needs: 80.0,
            },
        ),
        (
            CanvasOp::Color {
                card: 6,
                color: Some(s("4")),
            },
            BoardOp::Color {
                card: 6,
                color: Some(s("4")),
            },
        ),
        (CanvasOp::Delete { id: s("a") }, BoardOp::Delete(s("a"))),
        (
            CanvasOp::Disconnect { id: s("a") },
            BoardOp::Disconnect(s("a")),
        ),
        (
            CanvasOp::StartLink {
                from: s("a"),
                side: Side::Left,
            },
            BoardOp::StartLink {
                from: s("a"),
                side: "left",
            },
        ),
        (
            CanvasOp::EndLink {
                at: Some(pt(3.0, 4.0)),
            },
            BoardOp::EndLink(Some([3.0, 4.0])),
        ),
        (
            CanvasOp::Connect {
                from: s("a"),
                from_side: Some(Side::Top),
                to: s("b"),
                to_side: Some(Side::Right),
            },
            BoardOp::Connect {
                from: s("a"),
                from_side: Some(s("top")),
                to: s("b"),
                to_side: Some(s("right")),
            },
        ),
        (
            CanvasOp::DeleteArrow { id: s("e") },
            BoardOp::DeleteArrow(s("e")),
        ),
    ];
    // (a new operation has no place here until it is walked)
    let place = |op: &CanvasOp| match op {
        CanvasOp::Add { .. } => 0,
        CanvasOp::Select { .. } => 1,
        CanvasOp::Edit { .. } => 2,
        CanvasOp::EndEdit => 3,
        CanvasOp::Move { .. } => 4,
        CanvasOp::Resize { .. } => 5,
        CanvasOp::Text { .. } => 6,
        CanvasOp::Color { .. } => 7,
        CanvasOp::Delete { .. } => 8,
        CanvasOp::Disconnect { .. } => 9,
        CanvasOp::StartLink { .. } => 10,
        CanvasOp::EndLink { .. } => 11,
        CanvasOp::Connect { .. } => 12,
        CanvasOp::DeleteArrow { .. } => 13,
        CanvasOp::Undo { .. } => 14,
    };
    let mut seen = [false; 15];
    for (op, core) in walked {
        seen[place(&op)] = true;
        assert_eq!(op.clone().into_core(), Some(core), "{op:?}");
    }
    // (the one that is the app's own, and no change of the core's: `a_canvas_takes_its_changes_back`)
    let undo = CanvasOp::Undo { redo: false };
    seen[place(&undo)] = true;
    assert_eq!(undo.into_core(), None);
    assert_eq!(seen, [true; 15]);
    // a number that is none is no change, and an arrow let go there is let go nowhere
    assert_eq!(
        CanvasOp::Resize {
            card: 0,
            by: pt(f32::INFINITY, 0.0)
        }
        .into_core(),
        None
    );
    assert_eq!(
        CanvasOp::EndLink {
            at: Some(pt(f32::NAN, 0.0))
        }
        .into_core(),
        Some(BoardOp::EndLink(None))
    );
}

/// A change of a canvas is taken back and made again, each in the file after the save;
/// what is typed into one card is one change, and what selects is none.
#[test]
fn a_canvas_takes_its_changes_back() {
    let run = Run::start("canvas-undo", &[("Board.canvas", BOARD)]);
    run.open("Board.canvas");
    let act = |op: CanvasOp| run.app.canvas_do("Board.canvas".into(), op);
    let shown = || run.app.canvas("Board.canvas".into(), 1.0).unwrap();
    let steps = || (shown().can_undo, shown().can_redo);
    let undo = |redo| act(CanvasOp::Undo { redo });
    // nothing to take back: nothing is written
    undo(false);
    undo(true);
    act(CanvasOp::Select {
        id: Some("a".into()),
    });
    act(CanvasOp::Move {
        card: 1,
        by: pt(0.0, 0.0),
    });
    assert_eq!(steps(), (false, false));
    run.app.background();
    assert_eq!(run.file("Board.canvas"), BOARD);

    act(CanvasOp::Move {
        card: 1,
        by: pt(10.0, -5.5),
    });
    act(CanvasOp::Edit { id: "a".into() });
    for text in ["# Eins z", "# Eins zw", "# Eins zwei"] {
        act(CanvasOp::Text {
            card: 1,
            text: text.into(),
            needs: 60.0,
        });
    }
    act(CanvasOp::Delete { id: "c".into() });
    assert_eq!(
        (shown().cards.len(), shown().arrows.len(), steps()),
        (3, 1, (true, false))
    );
    // the card is back with its arrow, then the text as it was before it was typed into, then the place
    undo(false);
    assert_eq!(
        (shown().cards.len(), shown().arrows.len(), steps()),
        (4, 2, (true, true))
    );
    assert_eq!(
        shown().cards[1].card,
        Card::Text {
            text: "# Eins zwei".into()
        }
    );
    undo(false);
    assert_eq!(
        (
            &shown().cards[1].card,
            shown().cards[1].frame.x,
            shown().editing
        ),
        (
            &Card::Text {
                text: "# Eins".into()
            },
            10.0,
            None
        )
    );
    run.app.background();
    assert_eq!(
        run.file("Board.canvas"),
        board_written(
            vec![BoardOp::Move {
                card: 1,
                by: [10.0, -5.5]
            }],
            &[]
        )
    );
    undo(false);
    assert_eq!((shown().cards[1].frame.x, steps()), (0.0, (false, true)));
    undo(true);
    undo(true);
    assert_eq!(
        (&shown().cards[1].card, shown().cards[1].frame.x, steps()),
        (
            &Card::Text {
                text: "# Eins zwei".into()
            },
            10.0,
            (true, true)
        )
    );
    // another change: what was taken back cannot be made again
    act(CanvasOp::Color {
        card: 1,
        color: None,
    });
    assert_eq!(steps(), (true, false));
    undo(true);
    assert_eq!(shown().cards.len(), 4);
    run.app.background();
    let ops = vec![
        BoardOp::Move {
            card: 1,
            by: [10.0, -5.5],
        },
        BoardOp::Text {
            card: 1,
            text: "# Eins zwei".into(),
            needs: 60.0,
        },
        BoardOp::Color {
            card: 1,
            color: None,
        },
    ];
    assert_eq!(run.file("Board.canvas"), board_written(ops, &[]));
    // a card that is made and taken back is not selected any more; the file taken as another wrote it has no steps
    let made = act(CanvasOp::Add {
        card: Card::Link {
            url: "https://example.org/x".into(),
        },
        center: pt(0.0, 0.0),
    });
    assert_eq!(shown().selected, made);
    undo(false);
    assert_eq!((shown().selected, shown().cards.len()), (None, 4));
    run.app.background();
    fs::write(run.root.join("Documents/Vault/Board.canvas"), BOARD).unwrap();
    // (written here a moment ago and now by another: the user says which, and takes the file's)
    run.app.run(Command::Reload);
    assert_eq!(steps(), (true, true));
    run.app.answer_conflict("Board.canvas".into(), true);
    assert_eq!((steps(), shown().cards[1].frame.x), ((false, false), 0.0));
    run.end();
}

/// What is typed into a card in two goes is two changes to take back; only the card that
/// is edited takes text; a canvas read again from its file ends the edit, and one whose
/// card follows a renamed note forgets its steps (they would bring the old path back).
#[test]
fn the_text_of_a_card_is_the_edited_cards_alone() {
    let run = Run::start(
        "canvas-typing",
        &[("Board.canvas", BOARD), ("Plan.md", "plan\n")],
    );
    run.open("Board.canvas");
    let act = |op: CanvasOp| run.app.canvas_do("Board.canvas".into(), op);
    let shown = || run.app.canvas("Board.canvas".into(), 1.0).unwrap();
    let text = |t: &str| CanvasOp::Text {
        card: 1,
        text: t.into(),
        needs: 60.0,
    };
    let held = || shown().cards[1].card.clone();
    // not edited: nothing is taken, of this card or another
    act(text("lost"));
    act(CanvasOp::Edit { id: "a".into() });
    act(CanvasOp::Text {
        card: 3,
        text: "lost".into(),
        needs: 60.0,
    });
    assert_eq!(
        (held(), shown().can_undo),
        (
            Card::Text {
                text: "# Eins".into()
            },
            false
        )
    );
    // two goes at the same card
    act(text("# Eins a"));
    act(text("# Eins ab"));
    act(CanvasOp::EndEdit);
    act(CanvasOp::Edit { id: "a".into() });
    act(text("# Eins abc"));
    act(text("# Eins abcd"));
    act(CanvasOp::Undo { redo: false });
    assert_eq!(
        held(),
        Card::Text {
            text: "# Eins ab".into()
        }
    );
    act(CanvasOp::Undo { redo: false });
    assert_eq!(
        (held(), shown().can_undo),
        (
            Card::Text {
                text: "# Eins".into()
            },
            false
        )
    );
    // a note a card shows is renamed: the card follows, and no step brings the old path back
    act(CanvasOp::Move {
        card: 1,
        by: pt(5.0, 5.0),
    });
    assert!(shown().can_undo);
    run.app.run(Command::Rename {
        rel: "Plan.md".into(),
        name: "Vorhaben".into(),
    });
    assert_eq!(
        (&shown().cards[2].card, shown().can_undo, shown().can_redo),
        (
            &Card::File {
                file: "Vorhaben.md".into(),
                subpath: "#Goals".into()
            },
            false,
            false
        )
    );
    // the file is read again while a card is edited: the edit is over, and what its editor types next is not taken
    run.app.background();
    act(CanvasOp::Edit { id: "a".into() });
    fs::write(run.root.join("Documents/Vault/Board.canvas"), BOARD).unwrap();
    run.app.run(Command::Reload);
    run.app.answer_conflict("Board.canvas".into(), true);
    assert_eq!((shown().editing, shown().selected), (None, None));
    act(text("stale"));
    assert_eq!(
        held(),
        Card::Text {
            text: "# Eins".into()
        }
    );
    run.app.background();
    assert_eq!(run.file("Board.canvas"), BOARD);
    run.end();
}

/// The heads of an arrow are the file's: one where it arrives unless it says none, one
/// where it starts where it says so. A card is no smaller than the core makes it.
#[test]
fn the_ends_of_an_arrow_are_the_files() {
    let board = r##"{"nodes":[{"id":"a","type":"text","x":0,"y":0,"width":200,"height":60,"text":"a"},{"id":"b","type":"text","x":400,"y":0,"width":200,"height":60,"text":"b"}],"edges":[{"id":"plain","fromNode":"a","toNode":"b"},{"id":"none","fromNode":"a","toNode":"b","toEnd":"none"},{"id":"both","fromNode":"a","toNode":"b","fromEnd":"arrow","toEnd":"arrow"},{"id":"back","fromNode":"a","toNode":"b","fromEnd":"arrow","toEnd":"none"}]}"##;
    let run = Run::start("canvas-ends", &[("Board.canvas", board)]);
    run.open("Board.canvas");
    let c = run.app.canvas("Board.canvas".into(), 1.0).unwrap();
    assert_eq!(
        c.arrows
            .iter()
            .map(|a| (a.id.as_str(), a.from_end, a.to_end))
            .collect::<Vec<_>>(),
        [
            ("plain", false, true),
            ("none", false, false),
            ("both", true, true),
            ("back", true, false)
        ]
    );
    let least = canvas_min_size();
    run.app.canvas_do(
        "Board.canvas".into(),
        CanvasOp::Resize {
            card: 0,
            by: pt(-1000.0, -1000.0),
        },
    );
    let small = run.app.canvas("Board.canvas".into(), 1.0).unwrap().cards[0].frame;
    assert_eq!((small.width, small.height), (least.x, least.y));
    run.end();
}

/// A card comes with what it shows: the Markdown of a text card and the note of a file
/// card as blocks, the kind of the file that is there, and a name for all of them.
#[test]
fn the_cards_of_a_canvas_come_with_what_they_show() {
    let board = r##"{"nodes":[{"id":"t","type":"text","x":0,"y":0,"width":200,"height":60,"text":"# Eins\n\nzu [[Plan]]"},{"id":"n","type":"file","x":300,"y":0,"width":200,"height":100,"file":"Plan.md","subpath":"#Goals"},{"id":"p","type":"file","x":600,"y":0,"width":200,"height":100,"file":"pic.png"},{"id":"m","type":"file","x":900,"y":0,"width":200,"height":100,"file":"Gone.md"},{"id":"o","type":"file","x":1200,"y":0,"width":200,"height":100,"file":"../Outside.md"},{"id":"l","type":"link","x":0,"y":300,"width":200,"height":100,"url":"https://example.org"},{"id":"g","type":"group","x":-20,"y":-40,"width":900,"height":500,"label":"Pläne"}],"edges":[]}"##;
    let run = Run::start(
        "canvas-cards",
        &[
            ("Board.canvas", board),
            (
                "Plan.md",
                "intro

# Goals

first goal

# Later

later
",
            ),
            ("pic.png", "no picture"),
        ],
    );
    fs::write(
        run.root.join("Documents/Outside.md"),
        "outside
",
    )
    .unwrap();
    run.open("Board.canvas");
    let c = run.app.canvas("Board.canvas".into(), 1.0).unwrap();
    assert_eq!(
        c.cards.iter().map(|k| k.name.as_str()).collect::<Vec<_>>(),
        [
            "Eins",
            "Plan",
            "pic",
            "Gone",
            "Outside",
            "https://example.org",
            "Pläne"
        ]
    );
    assert_eq!(
        c.cards.iter().map(|k| k.shows).collect::<Vec<_>>(),
        [
            None,
            Some(FileKind::Note),
            Some(FileKind::Picture),
            None,
            None,
            None,
            None
        ]
    );
    let kinds = |k: &CanvasCard| {
        k.blocks
            .iter()
            .map(|b| std::mem::discriminant(&b.kind))
            .collect::<Vec<_>>()
    };
    let heading = std::mem::discriminant(&BlockKind::Heading {
        level: 1,
        spans: vec![],
    });
    assert_eq!(kinds(&c.cards[0]).first(), Some(&heading));
    assert!(c.cards[0].blocks.len() > 1);
    // (the section the card names alone: one heading, not the two of the note)
    assert_eq!(
        (
            kinds(&c.cards[1]).first(),
            kinds(&c.cards[1]).iter().filter(|k| **k == heading).count()
        ),
        (Some(&heading), 1)
    );
    assert!(c.cards[2..].iter().all(|k| k.blocks.is_empty()));
    // the colors a card is given by name are the six the core draws
    let colors = canvas_colors();
    assert_eq!(
        (colors.len(), colors[0], colors[5]),
        (
            6,
            Rgb {
                r: 0xe9,
                g: 0x31,
                b: 0x47
            },
            Rgb {
                r: 0x78,
                g: 0x52,
                b: 0xee
            }
        )
    );
    run.end();
}

/// While a canvas is shown the palette has what its bar does. No other tab has them.
#[test]
fn the_palette_has_what_the_bar_of_a_canvas_does() {
    let run = Run::start(
        "canvas-palette",
        &[
            ("Board.canvas", BOARD),
            ("Bad.canvas", "{ no canvas"),
            ("Note.md", "n\n"),
        ],
    );
    let own = |name: &str| {
        run.app
            .palette(name.into())
            .into_iter()
            .find(|row| row.name == name)
            .map(|row| row.act)
    };
    let act = |act| Some(PaletteAct::Canvas { act });
    run.open("Note.md");
    assert_eq!((own("Canvas: Add card"), own("Canvas: Undo")), (None, None));
    run.open("Board.canvas");
    assert_eq!(
        (
            own("Canvas: Add card"),
            own("Canvas: Add note"),
            own("Canvas: Add link"),
            own("Canvas: Add group")
        ),
        (
            act(CanvasAct::AddCard),
            act(CanvasAct::AddNote),
            act(CanvasAct::AddLink),
            act(CanvasAct::AddGroup)
        )
    );
    assert_eq!(
        (
            own("Canvas: Undo"),
            own("Canvas: Redo"),
            own("Canvas: Zoom in"),
            own("Canvas: Zoom out"),
            own("Canvas: Zoom to fit")
        ),
        (
            act(CanvasAct::Undo),
            act(CanvasAct::Redo),
            act(CanvasAct::ZoomIn),
            act(CanvasAct::ZoomOut),
            act(CanvasAct::ZoomToFit)
        )
    );
    assert_eq!(
        (
            own("Canvas: Edit"),
            own("Canvas: Connect"),
            own("Canvas: Remove connections"),
            own("Canvas: Delete")
        ),
        (
            act(CanvasAct::Edit),
            act(CanvasAct::Connect),
            act(CanvasAct::Disconnect),
            act(CanvasAct::Delete)
        )
    );
    assert_eq!(
        (own("Canvas: Color 6"), own("Canvas: Remove color")),
        (
            act(CanvasAct::Color {
                color: Some("6".into())
            }),
            act(CanvasAct::Color { color: None })
        )
    );
    run.open("Bad.canvas");
    assert_eq!((own("Canvas: Add card"), own("Canvas: Undo")), (None, None));
    run.end();
}

/// A canvas that changed on disk is read again where it is open, and one that is gone
/// leaves; a new one is made and shown.
#[test]
fn an_open_canvas_follows_its_file() {
    let run = Run::start(
        "canvas-reload",
        &[("Board.canvas", BOARD), ("Note.md", "n\n")],
    );
    run.open("Board.canvas");
    run.app.canvas_do(
        "Board.canvas".into(),
        CanvasOp::Select {
            id: Some("a".into()),
        },
    );
    run.heard();
    fs::write(run.root.join("Documents/Vault/Board.canvas"), r#"{"nodes":[{"id":"z","type":"text","x":1,"y":2,"width":3,"height":4,"text":"neu"}],"edges":[]}"#).unwrap();
    run.app.run(Command::Reload);
    assert!(run.heard().contains(&Effect::DocReloaded {
        rel: "Board.canvas".into()
    }));
    let c = run.app.canvas("Board.canvas".into(), 1.0).unwrap();
    assert_eq!(
        c.cards.iter().map(|k| k.id.as_str()).collect::<Vec<_>>(),
        ["z"]
    );
    // it goes with its file where that moves
    run.app.run(Command::Rename {
        rel: "Board.canvas".into(),
        name: "Tafel".into(),
    });
    assert!(
        run.app.canvas("Board.canvas".into(), 1.0).is_none()
            && run.app.canvas("Tafel.canvas".into(), 1.0).is_some()
    );
    // once no tab shows it, nothing is held of it
    run.open("Note.md");
    assert_eq!(run.app.canvas("Tafel.canvas".into(), 1.0), None);
    assert_eq!(run.app.call(|host| host.docs.canvases.len()), 0);

    run.app.run(Command::NewCanvas);
    let tabs = run.app.tabs();
    assert_eq!(
        (
            tabs.tabs[tabs.active as usize].kind,
            tabs.tabs[tabs.active as usize].rel.as_deref()
        ),
        (TabKind::Canvas, Some("Untitled.canvas"))
    );
    assert_eq!(
        run.app
            .canvas("Untitled.canvas".into(), 1.0)
            .map(|c| c.cards.len()),
        Some(0)
    );
    run.end();
}

/// A canvas whose file is no canvas, as it is opened or since it changed on disk (the
/// marks of a conflict after a pull), is not shown and takes no change: its file is never
/// written. Once the file can be read again, it is shown and changed again.
#[test]
fn an_unreadable_canvas_is_not_shown_and_not_changed() {
    let run = Run::start(
        "canvas-unreadable",
        &[
            ("Bad.canvas", "{ no canvas"),
            ("Board.canvas", BOARD),
            ("Plan.md", "plan\n"),
        ],
    );
    let file = |name: &str| run.root.join("Documents/Vault").join(name);
    let add = || CanvasOp::Add {
        card: Card::Text {
            text: "lost".into(),
        },
        center: pt(0.0, 0.0),
    };
    let none = CanvasView {
        cards: vec![],
        arrows: vec![],
        selected: None,
        editing: None,
        linking: None,
        bounds: None,
        can_undo: false,
        can_redo: false,
        unreadable: true,
    };
    run.open("Bad.canvas");
    assert_eq!(
        run.app.canvas("Bad.canvas".into(), 1.0).as_ref(),
        Some(&none)
    );
    assert_eq!(run.app.canvas_do("Bad.canvas".into(), add()), None);
    run.app.background();
    assert_eq!(run.file("Bad.canvas"), "{ no canvas");

    // one that is open, and then is no canvas any more
    run.open("Board.canvas");
    assert_eq!(
        run.app
            .canvas("Board.canvas".into(), 1.0)
            .map(|c| (c.cards.len(), c.unreadable)),
        Some((4, false))
    );
    let torn = format!("<<<<<<< HEAD\n{BOARD}\n=======\n{BOARD}\n>>>>>>> theirs\n");
    fs::write(file("Board.canvas"), &torn).unwrap();
    run.app.run(Command::Reload);
    assert_eq!(
        run.app.canvas("Board.canvas".into(), 1.0).as_ref(),
        Some(&none)
    );
    for op in [
        add(),
        CanvasOp::Move {
            card: 1,
            by: pt(5.0, 5.0),
        },
        CanvasOp::Delete { id: "a".into() },
        CanvasOp::Color {
            card: 1,
            color: None,
        },
    ] {
        assert_eq!(run.app.canvas_do("Board.canvas".into(), op), None);
    }
    assert_eq!(
        run.app
            .canvas_card_at("Board.canvas".into(), pt(10.0, 10.0)),
        None
    );
    assert_eq!(
        run.app
            .canvas_arrow_at("Board.canvas".into(), pt(400.0, 40.0), 1.0, 6.0),
        None
    );
    run.app.background();
    assert_eq!(run.file("Board.canvas"), torn);
    // a note it had a card of is renamed: what it showed last takes no card for that, and nothing waits to be written
    run.app.run(Command::Rename {
        rel: "Plan.md".into(),
        name: "Vorhaben".into(),
    });
    assert!(run.root.join("Documents/Vault/Vorhaben.md").exists());
    assert_eq!(
        run.app.call(|host| (
            host.docs.canvases[std::path::Path::new("Board.canvas")].dirty,
            host.core.vault.dirty().len()
        )),
        (false, 0)
    );
    run.app.background();
    assert_eq!(run.file("Board.canvas"), torn);

    // the file is put right: both are shown as their files have them, and take changes
    fs::write(file("Board.canvas"), BOARD).unwrap();
    fs::write(file("Bad.canvas"), BOARD).unwrap();
    run.app.run(Command::Reload);
    assert_eq!(
        run.app
            .canvas("Board.canvas".into(), 1.0)
            .map(|c| (c.cards.len(), c.unreadable)),
        Some((4, false))
    );
    run.app.canvas_do(
        "Board.canvas".into(),
        CanvasOp::Move {
            card: 1,
            by: pt(10.0, -5.5),
        },
    );
    run.app.background();
    assert_eq!(
        run.file("Board.canvas"),
        board_written(
            vec![BoardOp::Move {
                card: 1,
                by: [10.0, -5.5]
            }],
            &[]
        )
    );
    run.open("Bad.canvas");
    assert_eq!(
        run.app
            .canvas("Bad.canvas".into(), 1.0)
            .map(|c| (c.cards.len(), c.unreadable)),
        Some((4, false))
    );
    run.end();
}

// ---------- a base ----------

const BASE: &str = "filters:\n  and:\n    - file.inFolder(\"Books\")\nformulas:\n  double: pages * 2\nviews:\n  - type: table\n    name: Table\n    order:\n      - file.name\n      - note.status\n      - note.pages\n      - note.done\n      - formula.double\n    sort:\n      - property: note.pages\n        direction: ASC\n    summaries:\n      note.pages: Sum\n  - type: kanban\n    name: Board\n    groupBy:\n      property: note.status\n      direction: ASC\n    order:\n      - file.name\n      - note.pages\n  - type: map\n    name: Map\n    coordinates: note.at\n    markerColor: note.color\n    center: 10, 20\n    minZoom: 3\n  - type: list\n    name: List\n    order:\n      - file.name\n      - note.status\n      - note.pages\n  - type: cards\n    name: Cards\n    image: note.cover\n";

fn base_vault() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Books.base", BASE),
        (
            "Books/Dune.md",
            "---\nstatus: reading\npages: 412\ndone: false\nat: 48.85, 2.29\ncolor: red\ncover: \"#336699\"\n---\ndune\n",
        ),
        (
            "Books/Größe 😀.md",
            "---\nstatus: done\npages: 100\ndone: true\ntags: [a, b]\n---\ngröße\n",
        ),
        ("Books/Zen.md", "---\npages: 7\n---\nzen\n"),
        ("Other.md", "---\nstatus: reading\n---\nnot a book\n"),
    ]
}

/// The file the window would have written after these changes of `BASE`.
fn base_written(ops: Vec<ShownOp>) -> String {
    let (mut base, mut shown) = (Base::parse(BASE), Shown::default());
    for op in ops {
        shown.apply(&mut base, op);
    }
    base.to_text()
}

fn act(run: &Run, op: BaseOp) -> Option<String> {
    run.app.base_do("Books.base".into(), op)
}

fn books(run: &Run) -> BaseView {
    run.app.base("Books.base".into()).unwrap()
}

/// The texts of the rows of a group, cell by cell.
fn texts(group: &BaseGroup) -> Vec<Vec<&str>> {
    group
        .rows
        .iter()
        .map(|r| r.cells.iter().map(|c| c.text.as_str()).collect())
        .collect()
}

/// While a base is shown the palette has what its bar does: each row does it to the base,
/// or names what the app shows first. No other tab has them.
#[test]
fn the_palette_has_what_the_bar_of_a_base_does() {
    let run = Run::start("base-palette", &base_vault());
    let own = |name: &str| {
        run.app
            .palette(name.into())
            .into_iter()
            .find(|row| row.name == name)
            .map(|row| row.act)
    };
    run.open("Other.md");
    assert_eq!(
        (
            own("Bases: Undo"),
            own("Bases: Filter"),
            own("Bases: Layout: Cards")
        ),
        (None, None, None)
    );
    run.open("Books.base");
    assert_eq!(
        own("Bases: Undo"),
        Some(PaletteAct::Base {
            op: BaseOp::Undo { redo: false }
        })
    );
    assert_eq!(
        own("Bases: Redo"),
        Some(PaletteAct::Base {
            op: BaseOp::Undo { redo: true }
        })
    );
    assert_eq!(
        own("Bases: New note"),
        Some(PaletteAct::Base {
            op: BaseOp::NewNote
        })
    );
    assert_eq!(
        own("Bases: Search…"),
        Some(PaletteAct::Base {
            op: BaseOp::Search {
                text: Some(String::new())
            }
        })
    );
    assert_eq!(
        own("Bases: Delete view"),
        Some(PaletteAct::Base {
            op: BaseOp::DeleteView
        })
    );
    assert_eq!(
        (
            own("Bases: Filter"),
            own("Bases: Sort"),
            own("Bases: Group by")
        ),
        (
            Some(PaletteAct::Ask {
                ask: Ask::BaseFilter
            }),
            Some(PaletteAct::Ask { ask: Ask::BaseSort }),
            Some(PaletteAct::Ask { ask: Ask::BaseSort })
        )
    );
    assert_eq!(
        (own("Bases: Properties"), own("Bases: View settings")),
        (
            Some(PaletteAct::Ask {
                ask: Ask::BaseProperties
            }),
            Some(PaletteAct::Ask {
                ask: Ask::BaseSettings
            })
        )
    );
    assert_eq!(
        (own("Bases: Export CSV"), own("Bases: Export Markdown")),
        (
            Some(PaletteAct::Ask {
                ask: Ask::BaseExport
            }),
            Some(PaletteAct::Ask {
                ask: Ask::BaseExportMarkdown
            })
        )
    );
    assert_eq!(
        own("Bases: Add view: Map"),
        Some(PaletteAct::Base {
            op: BaseOp::AddView {
                layout: BaseLayout::Map
            }
        })
    );
    // a row does what it names
    let Some(PaletteAct::Base { op }) = own("Bases: Layout: Cards") else {
        panic!("no such row")
    };
    act(&run, op);
    assert_eq!(books(&run).layout, BaseLayout::Cards);
    // a file that is no base has none of them
    fs::write(run.root.join("Documents/Vault/Bad.base"), "views: [").unwrap();
    run.app.run(Command::Reload);
    run.open("Bad.base");
    assert_eq!((own("Bases: Undo"), own("Bases: Filter")), (None, None));
}

/// A base is shown as flat data in each of its layouts.
#[test]
fn a_base_is_shown_in_its_five_layouts() {
    let run = Run::start("base-shown", &base_vault());
    assert_eq!(
        run.app.base("Books.base".into()),
        None,
        "no tab shows it yet"
    );
    run.open("Books.base");
    assert_eq!(run.app.tabs().tabs[0].kind, TabKind::Base);

    // the table: its columns, the rows in the order of the sort, the cells as text and as what they are
    let b = books(&run);
    assert_eq!(
        b.views
            .iter()
            .map(|v| (v.name.as_str(), v.layout))
            .collect::<Vec<_>>(),
        [
            ("Table", BaseLayout::Table),
            ("Board", BaseLayout::Kanban),
            ("Map", BaseLayout::Map),
            ("List", BaseLayout::List),
            ("Cards", BaseLayout::Cards)
        ]
    );
    assert_eq!(
        (b.view, b.layout, b.total, &b.search, b.errors.len()),
        (0, BaseLayout::Table, 3, &None, 0)
    );
    assert_eq!(
        b.columns
            .iter()
            .map(|c| (c.prop.as_str(), c.label.as_str(), c.sorted))
            .collect::<Vec<_>>(),
        [
            ("file.name", "file name", None),
            ("note.status", "status", None),
            ("note.pages", "pages", Some(false)),
            ("note.done", "done", None),
            ("formula.double", "double", None)
        ]
    );
    assert_eq!(b.columns[2].summary.as_deref(), Some("Sum"));
    assert_eq!(b.groups.len(), 1);
    let g = &b.groups[0];
    assert_eq!(
        (g.label.as_deref(), g.folded, &g.summaries),
        (
            None,
            false,
            &vec![None, None, Some("519".to_string()), None, None]
        )
    );
    assert_eq!(
        texts(g),
        [
            vec!["Zen", "", "7", "", "14"],
            vec!["Größe 😀", "done", "100", "Yes", "200"],
            vec!["Dune", "reading", "412", "No", "824"]
        ]
    );
    let row = &g.rows[1];
    assert_eq!(
        (row.rel.as_str(), row.name.as_str()),
        ("Books/Größe 😀.md", "Größe 😀")
    );
    assert_eq!(
        row.cells
            .iter()
            .map(|c| (&c.look, c.kind, c.key.as_deref(), c.open.as_deref()))
            .collect::<Vec<_>>(),
        [
            (
                &BaseLook::Name,
                BaseValueKind::Text,
                None,
                Some("Books/Größe 😀.md")
            ),
            (&BaseLook::Text, BaseValueKind::Text, Some("status"), None),
            (&BaseLook::Text, BaseValueKind::Number, Some("pages"), None),
            (
                &BaseLook::Check { on: true },
                BaseValueKind::Checkbox,
                Some("done"),
                None
            ),
            (&BaseLook::Text, BaseValueKind::Number, None, None),
        ]
    );
    assert_eq!(g.rows[0].cells[1].kind, BaseValueKind::Empty);
    // what the toolbar shows
    let s = &b.setup;
    assert_eq!(
        (s.limit, s.sort.as_slice(), &s.group, s.groups_by_hand),
        (
            0,
            [BaseSort {
                prop: "note.pages".into(),
                label: "pages".into(),
                desc: false
            }]
            .as_slice(),
            &None,
            false
        )
    );
    assert_eq!(
        s.filter_all,
        [
            BaseFilterRow {
                depth: 0,
                kind: BaseFilterKind::AllOf
            },
            BaseFilterRow {
                depth: 1,
                kind: BaseFilterKind::Condition {
                    prop: "file.folder".into(),
                    op: "is in folder".into(),
                    value: "Books".into(),
                    source: "file.inFolder(\"Books\")".into()
                }
            }
        ]
    );
    assert_eq!(s.filter_view, []);
    assert!(
        s.props.contains(&BaseProp {
            prop: "note.pages".into(),
            label: "pages".into()
        }) && s.props.contains(&BaseProp {
            prop: "formula.double".into(),
            label: "double".into()
        }) && s.props[0].prop == "file.name"
    );
    assert_eq!(
        (s.summaries.len(), s.formulas.as_slice()),
        (
            14,
            [BaseFormula {
                name: "double".into(),
                source: "pages * 2".into()
            }]
            .as_slice()
        )
    );
    assert_eq!(
        (
            s.options.row_height.as_str(),
            s.options.card_size,
            s.options.image_ratio,
            s.options.separator.as_str()
        ),
        ("short", 220.0, 1.0, ",")
    );
    assert_eq!(
        (
            &b.map,
            &b.selection,
            &b.editing,
            &b.draft,
            b.can_undo,
            b.can_redo,
            &b.column_key
        ),
        (&None, &None, &None, &None, false, false, &None)
    );

    // the kanban: a column for each value, the one without a value too
    act(&run, BaseOp::Show { view: 1 });
    let b = books(&run);
    assert_eq!(
        (b.view, b.layout, b.column_key.as_deref()),
        (1, BaseLayout::Kanban, Some("status"))
    );
    assert_eq!(
        b.groups
            .iter()
            .map(|g| (
                g.label.as_deref(),
                g.value.as_str(),
                g.rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>()
            ))
            .collect::<Vec<_>>(),
        [
            (Some("done"), "done", vec!["Größe 😀"]),
            (Some("reading"), "reading", vec!["Dune"]),
            (Some("None"), "", vec!["Zen"])
        ]
    );

    // the map: the rows that have a place, the color a marker names, what the view says of the map
    act(&run, BaseOp::Show { view: 2 });
    let b = books(&run);
    let map = b.map.unwrap();
    assert_eq!(
        map.pins,
        [BasePin {
            rel: "Books/Dune.md".into(),
            name: "Dune".into(),
            lat: 48.85,
            lon: 2.29,
            color: Some(Rgb {
                r: 0xe5,
                g: 0x48,
                b: 0x4d
            })
        }]
    );
    assert_eq!(
        (map.min_zoom, map.max_zoom, map.zoom, map.center, map.height),
        (
            3.0,
            18.0,
            None,
            Some(LatLon {
                lat: 10.0,
                lon: 20.0
            }),
            400.0
        )
    );
    assert_eq!(
        (
            b.setup.options.coordinates.as_deref(),
            b.setup.options.marker_color.as_deref()
        ),
        (Some("note.at"), Some("note.color"))
    );

    // the list: the first property is the item, the others follow it on its line
    act(&run, BaseOp::Show { view: 3 });
    let b = books(&run);
    assert_eq!(b.layout, BaseLayout::List);
    assert_eq!(
        b.groups[0]
            .rows
            .iter()
            .map(|r| (r.name.as_str(), r.rest.as_str()))
            .collect::<Vec<_>>(),
        [
            ("Dune", "reading, 412"),
            ("Größe 😀", "done, 100"),
            ("Zen", "7")
        ]
    );

    // the cards: a cover where the view names a property for it
    act(&run, BaseOp::Show { view: 4 });
    let b = books(&run);
    assert_eq!(
        (b.layout, b.setup.options.image.as_deref()),
        (BaseLayout::Cards, Some("note.cover"))
    );
    assert_eq!(
        b.groups[0]
            .rows
            .iter()
            .map(|r| r.cover.clone())
            .collect::<Vec<_>>(),
        [
            Some(BaseCover::Color {
                color: Rgb {
                    r: 0x33,
                    g: 0x66,
                    b: 0x99
                }
            }),
            Some(BaseCover::Blank),
            Some(BaseCover::Blank)
        ]
    );

    // a view that is not there is not shown; a search narrows the rows, a fold hides a group
    act(&run, BaseOp::Show { view: 9 });
    assert_eq!(books(&run).view, 4);
    act(&run, BaseOp::Show { view: 1 });
    act(
        &run,
        BaseOp::Search {
            text: Some("größe".into()),
        },
    );
    act(
        &run,
        BaseOp::Fold {
            value: "done".into(),
        },
    );
    let b = books(&run);
    assert_eq!(
        (
            b.search.as_deref(),
            b.total,
            b.groups.len(),
            b.groups[0].folded
        ),
        (Some("größe"), 1, 1, true)
    );
    // none of that is of the file: it stays as it was written
    run.app.background();
    assert_eq!(run.file("Books.base"), BASE);
    // the rows as text to hand on
    act(&run, BaseOp::Search { text: None });
    assert_eq!(
        run.app.base_export("Books.base".into(), false).as_deref(),
        Some("file name,pages\nGröße 😀,100\nDune,412\nZen,7\n")
    );
    assert_eq!(
        run.app.base_export("Books.base".into(), true).as_deref(),
        Some(
            "| file name | pages |\n| --- | --- |\n| [[Größe 😀]] | 100 |\n| [[Dune]] | 412 |\n| [[Zen]] | 7 |\n"
        )
    );
    assert_eq!(run.app.base_export("Nothing.base".into(), false), None);
    run.end();
}

/// Each change of the definition is the core's operation of that name, and what is none
/// is told apart.
#[test]
fn every_base_operation_is_the_cores() {
    let s = |x: &str| x.to_string();
    let base = Base::parse(BASE);
    let ix = Index::new(vec![]);
    let res = notes_core::bases::run(&base, 0, &ix, None, "");
    let filter = vec![BaseFilterRow {
        depth: 0,
        kind: BaseFilterKind::Formula {
            source: s("pages > 3"),
        },
    }];
    let walked: Vec<(BaseOp, Option<ShownOp>)> = vec![
        (BaseOp::Show { view: 2 }, Some(ShownOp::Show(2))),
        (
            BaseOp::AddView {
                layout: BaseLayout::Kanban,
            },
            Some(ShownOp::AddView(s("kanban"))),
        ),
        (
            BaseOp::RenameView { name: s("N") },
            Some(ShownOp::RenameView(s("N"))),
        ),
        (BaseOp::DeleteView, Some(ShownOp::DeleteView)),
        (
            BaseOp::MoveView { from: 0, to: 2 },
            Some(ShownOp::MoveView { from: 0, to: 2 }),
        ),
        (
            BaseOp::Layout {
                layout: BaseLayout::Map,
            },
            Some(ShownOp::Layout(s("map"))),
        ),
        (
            BaseOp::Opt {
                key: s("rowHeight"),
                value: Some(s("tall")),
            },
            Some(ShownOp::Opt {
                key: s("rowHeight"),
                value: Some(s("tall")),
            }),
        ),
        (
            BaseOp::CardSize { size: 300.0 },
            Some(ShownOp::CardSize(300.0)),
        ),
        (
            BaseOp::ImageRatio { ratio: 0.5 },
            Some(ShownOp::ImageRatio(0.5)),
        ),
        (BaseOp::Limit { rows: 5 }, Some(ShownOp::Limit(5))),
        (
            BaseOp::SortBy {
                prop: s("p"),
                desc: true,
            },
            Some(ShownOp::SortBy {
                prop: s("p"),
                desc: true,
            }),
        ),
        (
            BaseOp::ToggleSort { prop: s("p") },
            Some(ShownOp::ToggleSort(s("p"))),
        ),
        (
            BaseOp::AddSort { prop: s("p") },
            Some(ShownOp::AddSort(s("p"))),
        ),
        (BaseOp::FlipSort { index: 1 }, Some(ShownOp::FlipSort(1))),
        (
            BaseOp::RemoveSort { index: 1 },
            Some(ShownOp::RemoveSort(1)),
        ),
        (
            BaseOp::Group { prop: Some(s("p")) },
            Some(ShownOp::Group(Some(s("p")))),
        ),
        (BaseOp::FlipGroup, Some(ShownOp::FlipGroup)),
        (
            BaseOp::MoveGroup { from: 0, to: 1 },
            Some(ShownOp::MoveGroup {
                labels: vec![s("")],
                from: 0,
                to: 1,
            }),
        ),
        (BaseOp::ResetGroups, Some(ShownOp::ResetGroups)),
        (
            BaseOp::Filter {
                all_views: false,
                rows: filter,
            },
            Some(ShownOp::Filter {
                all_views: false,
                filter: Some(notes_core::bases::cond::leaf(s("pages > 3"))),
            }),
        ),
        (
            BaseOp::ShowProp { prop: s("p") },
            Some(ShownOp::ShowProp(s("p"))),
        ),
        (BaseOp::HideProp { index: 2 }, Some(ShownOp::HideProp(2))),
        (
            BaseOp::HideColumn { prop: s("p") },
            Some(ShownOp::HideColumn(s("p"))),
        ),
        (
            BaseOp::MoveProp { from: 1, to: 0 },
            Some(ShownOp::MoveProp { from: 1, to: 0 }),
        ),
        (
            BaseOp::Label {
                prop: s("p"),
                name: Some(s("P")),
            },
            Some(ShownOp::Label {
                prop: s("p"),
                name: Some(s("P")),
            }),
        ),
        (
            BaseOp::Width {
                prop: s("p"),
                width: Some(120.0),
            },
            Some(ShownOp::Width {
                prop: s("p"),
                width: Some(120.0),
            }),
        ),
        (
            BaseOp::Summary {
                prop: s("p"),
                name: Some(s("Sum")),
            },
            Some(ShownOp::Summary {
                prop: s("p"),
                name: Some(s("Sum")),
            }),
        ),
        (
            BaseOp::NewSummary {
                prop: s("p"),
                name: s("n"),
                formula: s("f"),
            },
            Some(ShownOp::NewSummary {
                prop: s("p"),
                name: s("n"),
                formula: s("f"),
            }),
        ),
        (
            BaseOp::Formula {
                name: s("n"),
                source: s("x"),
            },
            Some(ShownOp::Formula {
                name: s("n"),
                source: s("x"),
            }),
        ),
        // what is no change of the definition: done to what is shown, to the cells, to the notes
        (BaseOp::Search { text: None }, None),
        (BaseOp::Fold { value: s("v") }, None),
        (
            BaseOp::Select {
                group: 0,
                row: 0,
                column: 0,
                extend: false,
            },
            None,
        ),
        (BaseOp::Key { key: BaseKey::All }, None),
        (
            BaseOp::Edit {
                group: 0,
                row: 0,
                column: 0,
            },
            None,
        ),
        (BaseOp::EditText { text: s("t") }, None),
        (BaseOp::Commit, None),
        (BaseOp::Cancel, None),
        (
            BaseOp::Check {
                group: 0,
                row: 0,
                column: 0,
            },
            None,
        ),
        (BaseOp::DismissDraft, None),
        (BaseOp::Undo { redo: false }, None),
        (
            BaseOp::MoveCard {
                group: 0,
                row: 0,
                to: s("v"),
            },
            None,
        ),
        (BaseOp::NewCard { column: s("v") }, None),
        (BaseOp::NewNote, None),
    ];
    // (a new operation has no place here until it is walked)
    let place = |op: &BaseOp| match op {
        BaseOp::Show { .. } => 0,
        BaseOp::AddView { .. } => 1,
        BaseOp::RenameView { .. } => 2,
        BaseOp::DeleteView => 3,
        BaseOp::MoveView { .. } => 4,
        BaseOp::Layout { .. } => 5,
        BaseOp::Opt { .. } => 6,
        BaseOp::CardSize { .. } => 7,
        BaseOp::ImageRatio { .. } => 8,
        BaseOp::Limit { .. } => 9,
        BaseOp::SortBy { .. } => 10,
        BaseOp::ToggleSort { .. } => 11,
        BaseOp::AddSort { .. } => 12,
        BaseOp::FlipSort { .. } => 13,
        BaseOp::RemoveSort { .. } => 14,
        BaseOp::Group { .. } => 15,
        BaseOp::FlipGroup => 16,
        BaseOp::MoveGroup { .. } => 17,
        BaseOp::ResetGroups => 18,
        BaseOp::Filter { .. } => 19,
        BaseOp::ShowProp { .. } => 20,
        BaseOp::HideProp { .. } => 21,
        BaseOp::HideColumn { .. } => 22,
        BaseOp::MoveProp { .. } => 23,
        BaseOp::Label { .. } => 24,
        BaseOp::Width { .. } => 25,
        BaseOp::Summary { .. } => 26,
        BaseOp::NewSummary { .. } => 27,
        BaseOp::Formula { .. } => 28,
        BaseOp::Search { .. } => 29,
        BaseOp::Fold { .. } => 30,
        BaseOp::Select { .. } => 31,
        BaseOp::Key { .. } => 32,
        BaseOp::Edit { .. } => 33,
        BaseOp::EditText { .. } => 34,
        BaseOp::Commit => 35,
        BaseOp::Check { .. } => 36,
        BaseOp::DismissDraft => 37,
        BaseOp::Undo { .. } => 38,
        BaseOp::MoveCard { .. } => 39,
        BaseOp::NewCard { .. } => 40,
        BaseOp::NewNote => 41,
        BaseOp::Cancel => 42,
    };
    let mut seen = [false; 43];
    for (op, core) in walked {
        seen[place(&op)] = true;
        // (the core's operation is not compared by itself: as it prints)
        assert_eq!(
            format!("{:?}", op.definition(&base, 0, &res)),
            format!("{core:?}"),
            "{op:?}"
        );
    }
    assert_eq!(seen, [true; 43]);
    // a view that is not there, and a number that is none, are no change
    for op in [
        BaseOp::Show { view: 5 },
        BaseOp::ImageRatio { ratio: f32::NAN },
        BaseOp::Width {
            prop: s("p"),
            width: Some(f32::INFINITY),
        },
    ] {
        assert!(op.definition(&base, 0, &res).is_none(), "{op:?}");
    }
    // the keys of the cells are the core's as well
    use notes_core::bases::shown::Key;
    let keys: Vec<(BaseKey, Key)> = vec![
        (
            BaseKey::Move {
                rows: -1,
                columns: i32::MAX,
                extend: true,
            },
            Key::Move {
                rows: -1,
                cols: i32::MAX as isize,
                extend: true,
            },
        ),
        (BaseKey::Next { back: true }, Key::Next { back: true }),
        (BaseKey::All, Key::All),
        (BaseKey::Row, Key::Row),
        (BaseKey::Column, Key::Column),
        (BaseKey::Leave, Key::Leave),
        (BaseKey::Enter, Key::Enter),
        (BaseKey::Clear, Key::Clear),
        (BaseKey::Copy, Key::Copy),
        (BaseKey::Paste { text: s("a\tb") }, Key::Paste(s("a\tb"))),
    ];
    assert_eq!(keys.len(), 10);
    for (key, core) in keys {
        assert_eq!(Key::from(key), core);
    }
    assert_eq!(base_filter_ops().len(), 14);
}

/// A change of the definition is written to the file of the base at once, as the window
/// writes it.
#[test]
fn a_base_is_changed_and_saved_as_the_window_saves_it() {
    let run = Run::start("base-saved", &base_vault());
    run.open("Books.base");
    let s = |x: &str| x.to_string();
    let mut made: Vec<ShownOp> = vec![];
    let mut change = |op: BaseOp, core: ShownOp| {
        act(&run, op);
        made.push(core);
        assert_eq!(
            run.file("Books.base"),
            base_written(made.clone()),
            "{:?}",
            made.last()
        );
    };
    change(
        BaseOp::ToggleSort {
            prop: s("note.pages"),
        },
        ShownOp::ToggleSort(s("note.pages")),
    );
    assert_eq!(
        books(&run).groups[0]
            .rows
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        ["Dune", "Größe 😀", "Zen"]
    );
    change(
        BaseOp::Group {
            prop: Some(s("note.status")),
        },
        ShownOp::Group(Some(s("note.status"))),
    );
    // two of the groups as they are shown change places
    let labels: Vec<String> = books(&run).groups.iter().map(|g| g.value.clone()).collect();
    assert_eq!(labels, ["done", "reading", ""]);
    change(
        BaseOp::MoveGroup { from: 0, to: 2 },
        ShownOp::MoveGroup {
            labels,
            from: 0,
            to: 2,
        },
    );
    assert_eq!(
        books(&run)
            .groups
            .iter()
            .map(|g| g.value.clone())
            .collect::<Vec<_>>(),
        ["", "reading", "done"]
    );
    assert!(books(&run).setup.groups_by_hand);
    change(
        BaseOp::HideColumn {
            prop: s("formula.double"),
        },
        ShownOp::HideColumn(s("formula.double")),
    );
    change(
        BaseOp::Label {
            prop: s("note.pages"),
            name: Some(s("Seiten 😀")),
        },
        ShownOp::Label {
            prop: s("note.pages"),
            name: Some(s("Seiten 😀")),
        },
    );
    change(
        BaseOp::Width {
            prop: s("note.pages"),
            width: Some(88.4),
        },
        ShownOp::Width {
            prop: s("note.pages"),
            width: Some(88.4),
        },
    );
    let b = books(&run);
    assert_eq!(
        (
            b.columns.len(),
            b.columns[2].label.as_str(),
            b.columns[2].width
        ),
        (4, "Seiten 😀", Some(88.0))
    );
    change(BaseOp::Limit { rows: 2 }, ShownOp::Limit(2));
    assert_eq!((books(&run).setup.limit, books(&run).total), (2, 2));
    change(BaseOp::Limit { rows: 0 }, ShownOp::Limit(0));
    // a filter made in the form: a condition and a formula in a group
    let form = vec![
        BaseFilterRow {
            depth: 0,
            kind: BaseFilterKind::AnyOf,
        },
        BaseFilterRow {
            depth: 1,
            kind: BaseFilterKind::Condition {
                prop: s("note.status"),
                op: s("is"),
                value: s("done"),
                source: String::new(),
            },
        },
        BaseFilterRow {
            depth: 1,
            kind: BaseFilterKind::Formula {
                source: s("pages > 400"),
            },
        },
        BaseFilterRow {
            depth: 1,
            kind: BaseFilterKind::Formula { source: s("  ") },
        },
    ];
    let cond = notes_core::bases::cond::leaf;
    change(
        BaseOp::Filter {
            all_views: false,
            rows: form.clone(),
        },
        ShownOp::Filter {
            all_views: false,
            filter: Some(notes_core::bases::Filter::Or(vec![
                cond(s("status == \"done\"")),
                cond(s("pages > 400")),
            ])),
        },
    );
    let b = books(&run);
    assert_eq!(b.total, 2);
    // it is shown as it was made (without what was empty), and comes back as it is written
    assert_eq!(b.setup.filter_view.len(), 3);
    assert_eq!(
        b.setup.filter_view[1].kind,
        BaseFilterKind::Condition {
            prop: s("status"),
            op: s("is"),
            value: s("done"),
            source: s("status == \"done\"")
        }
    );
    change(
        BaseOp::Filter {
            all_views: false,
            rows: b.setup.filter_view.clone(),
        },
        ShownOp::Filter {
            all_views: false,
            filter: Some(notes_core::bases::Filter::Or(vec![
                cond(s("status == \"done\"")),
                cond(s("pages > 400")),
            ])),
        },
    );
    change(
        BaseOp::Filter {
            all_views: true,
            rows: b.setup.filter_all.clone(),
        },
        ShownOp::Filter {
            all_views: true,
            filter: Some(notes_core::bases::Filter::And(vec![cond(s(
                "file.inFolder(\"Books\")",
            ))])),
        },
    );
    change(
        BaseOp::Filter {
            all_views: false,
            rows: vec![],
        },
        ShownOp::Filter {
            all_views: false,
            filter: None,
        },
    );
    // a new view is shown; the one shown is renamed, laid out anew, moved and deleted
    change(
        BaseOp::AddView {
            layout: BaseLayout::Cards,
        },
        ShownOp::AddView(s("cards")),
    );
    let b = books(&run);
    assert_eq!(
        (b.view, b.views.len(), b.views[5].name.as_str()),
        (5, 6, "Cards 2")
    );
    // (the core's own steps follow the view that is shown: the same ones are made here)
    let mut shown = Shown {
        view: 5,
        ..Default::default()
    };
    let mut expect = Base::parse(&run.file("Books.base"));
    for (op, core) in [
        (
            BaseOp::RenameView { name: s("Karten") },
            ShownOp::RenameView(s("Karten")),
        ),
        (
            BaseOp::Layout {
                layout: BaseLayout::List,
            },
            ShownOp::Layout(s("list")),
        ),
        (
            BaseOp::Opt {
                key: s("markers"),
                value: Some(s("number")),
            },
            ShownOp::Opt {
                key: s("markers"),
                value: Some(s("number")),
            },
        ),
        (BaseOp::CardSize { size: 300.0 }, ShownOp::CardSize(300.0)),
        (BaseOp::ImageRatio { ratio: 0.5 }, ShownOp::ImageRatio(0.5)),
        (
            BaseOp::Formula {
                name: s("half"),
                source: s("pages / 2"),
            },
            ShownOp::Formula {
                name: s("half"),
                source: s("pages / 2"),
            },
        ),
        (
            BaseOp::NewSummary {
                prop: s("note.pages"),
                name: s("Most"),
                formula: s("values.max()"),
            },
            ShownOp::NewSummary {
                prop: s("note.pages"),
                name: s("Most"),
                formula: s("values.max()"),
            },
        ),
        (
            BaseOp::MoveView { from: 5, to: 0 },
            ShownOp::MoveView { from: 5, to: 0 },
        ),
        (BaseOp::DeleteView, ShownOp::DeleteView),
    ] {
        act(&run, op);
        shown.apply(&mut expect, core.clone());
        assert_eq!(run.file("Books.base"), expect.to_text(), "{core:?}");
    }
    let b = books(&run);
    assert_eq!(
        (b.view, b.views.len(), b.views[0].name.as_str()),
        (0, 5, "Table")
    );
    assert!(
        b.setup.formulas.iter().any(|f| f.name == "half") && b.setup.summaries.contains(&s("Most"))
    );
    run.end();
}

/// The cells of a table: selected, edited, ticked, pasted and cleared; each change of a
/// property is in its note, and is taken back and made again.
#[test]
fn the_cells_of_a_base_edit_the_notes_with_undo_and_redo() {
    let run = Run::start("base-cells", &base_vault());
    run.open("Books.base");
    let dune = || run.file("Books/Dune.md");
    let was = dune();
    // (the rows: Zen, Größe, Dune; the columns: name, status, pages, done, double)
    act(
        &run,
        BaseOp::Select {
            group: 0,
            row: 2,
            column: 1,
            extend: false,
        },
    );
    assert_eq!(
        books(&run).selection,
        Some(BaseSelection {
            group: 0,
            anchor_row: 2,
            anchor_column: 1,
            row: 2,
            column: 1
        })
    );
    // a cell that is not there is not selected, and nothing is edited in it
    act(
        &run,
        BaseOp::Select {
            group: 0,
            row: 9,
            column: 1,
            extend: false,
        },
    );
    act(
        &run,
        BaseOp::Select {
            group: 3,
            row: 0,
            column: 0,
            extend: false,
        },
    );
    act(
        &run,
        BaseOp::Edit {
            group: 0,
            row: 2,
            column: 77,
        },
    );
    assert_eq!(
        (books(&run).selection.map(|s| s.row), books(&run).editing),
        (Some(2), None)
    );

    // the editor opens with the property as the note spells it, holds what is typed, and sets it when it is left
    act(
        &run,
        BaseOp::Edit {
            group: 0,
            row: 2,
            column: 1,
        },
    );
    assert_eq!(
        books(&run).editing,
        Some(BaseEditing {
            group: 0,
            row: 2,
            column: 1,
            text: "reading".into()
        })
    );
    act(
        &run,
        BaseOp::EditText {
            text: "gelesen 😀".into(),
        },
    );
    // (no key reaches the cells while one is edited)
    act(
        &run,
        BaseOp::Key {
            key: BaseKey::Clear,
        },
    );
    assert_eq!(
        books(&run).editing.map(|e| e.text),
        Some("gelesen 😀".to_string())
    );
    act(&run, BaseOp::Commit);
    let b = books(&run);
    assert_eq!(
        (
            b.editing,
            b.groups[0].rows[2].cells[1].text.as_str(),
            b.can_undo,
            b.can_redo
        ),
        (None, "gelesen 😀", true, false)
    );
    assert_eq!(dune(), was.replace("status: reading", "status: gelesen 😀"));
    // an editor that is given up changes nothing, also where what it holds is not what
    // the note has once it is trimmed: no note, no draft, nothing more to take back
    let held = dune();
    act(
        &run,
        BaseOp::Edit {
            group: 0,
            row: 2,
            column: 1,
        },
    );
    act(
        &run,
        BaseOp::EditText {
            text: "  typed and given up ".into(),
        },
    );
    act(&run, BaseOp::Cancel);
    let b = books(&run);
    assert_eq!(
        (
            b.editing,
            b.draft,
            b.groups[0].rows[2].cells[1].text.as_str(),
            dune() == held
        ),
        (None, None, "gelesen 😀", true)
    );
    // a formula's cell and the name are not edited
    act(
        &run,
        BaseOp::Edit {
            group: 0,
            row: 2,
            column: 4,
        },
    );
    assert_eq!(books(&run).editing, None);

    // a checkbox is ticked; the keys move, copy, paste and clear
    act(
        &run,
        BaseOp::Check {
            group: 0,
            row: 2,
            column: 3,
        },
    );
    assert!(dune().contains("done: true"));
    act(
        &run,
        BaseOp::Select {
            group: 0,
            row: 1,
            column: 1,
            extend: false,
        },
    );
    act(
        &run,
        BaseOp::Key {
            key: BaseKey::Move {
                rows: 1,
                columns: 1,
                extend: true,
            },
        },
    );
    assert_eq!(
        books(&run).selection,
        Some(BaseSelection {
            group: 0,
            anchor_row: 1,
            anchor_column: 1,
            row: 2,
            column: 2
        })
    );
    assert_eq!(
        act(&run, BaseOp::Key { key: BaseKey::Copy }).as_deref(),
        Some("done\t100\ngelesen 😀\t412")
    );
    act(
        &run,
        BaseOp::Key {
            key: BaseKey::Paste {
                text: "open\t1\nopen\t2".into(),
            },
        },
    );
    let b = books(&run);
    // (the rows are sorted by their pages: they stand in a new order, and the selection went with its notes)
    assert_eq!(
        texts(&b.groups[0]),
        [
            vec!["Größe 😀", "open", "1", "Yes", "2"],
            vec!["Dune", "open", "2", "Yes", "4"],
            vec!["Zen", "", "7", "", "14"]
        ]
    );
    assert_eq!(
        b.selection,
        Some(BaseSelection {
            group: 0,
            anchor_row: 0,
            anchor_column: 1,
            row: 1,
            column: 2
        })
    );
    act(
        &run,
        BaseOp::Key {
            key: BaseKey::Leave,
        },
    );
    assert_eq!(books(&run).selection, None);

    // undo takes back the paste as one step, then the tick, then the edit; redo makes them again
    act(&run, BaseOp::Undo { redo: false });
    assert_eq!(
        texts(&books(&run).groups[0])[2],
        ["Dune", "gelesen 😀", "412", "Yes", "824"]
    );
    act(&run, BaseOp::Undo { redo: false });
    act(&run, BaseOp::Undo { redo: false });
    let b = books(&run);
    assert_eq!((dune(), b.can_undo, b.can_redo), (was.clone(), false, true));
    act(&run, BaseOp::Undo { redo: false });
    act(&run, BaseOp::Undo { redo: true });
    assert_eq!(dune(), was.replace("status: reading", "status: gelesen 😀"));
    // a property that was edited since is left as it is: that step is passed over
    run.set_text(
        "Books/Dune.md",
        &was.replace("status: reading", "status: anders"),
    );
    act(&run, BaseOp::Undo { redo: false });
    assert!(run.text("Books/Dune.md").contains("status: anders"));
    assert!(!books(&run).can_undo);

    // an editor whose cell leaves the view keeps what was typed as a draft
    act(
        &run,
        BaseOp::Edit {
            group: 0,
            row: 0,
            column: 2,
        },
    );
    act(&run, BaseOp::EditText { text: "8".into() });
    act(&run, BaseOp::Show { view: 3 });
    let b = books(&run);
    assert_eq!(
        (b.editing, b.draft),
        (
            None,
            Some(BaseDraft {
                note: "Zen".into(),
                key: "pages".into(),
                text: "8".into()
            })
        )
    );
    act(&run, BaseOp::DismissDraft);
    assert_eq!(books(&run).draft, None);
    // the definition of the base was not touched by any of it
    assert_eq!(run.file("Books.base"), BASE);
    run.end();
}

/// The cards of a kanban are moved between its columns, and new notes are made for them.
#[test]
fn the_cards_of_a_kanban_are_moved_and_made() {
    let run = Run::start("base-kanban", &base_vault());
    run.open("Books.base");
    act(&run, BaseOp::Show { view: 1 });
    // (the columns: done, reading, none)
    act(
        &run,
        BaseOp::MoveCard {
            group: 2,
            row: 0,
            to: "reading".into(),
        },
    );
    assert!(run.file("Books/Zen.md").contains("status: reading"));
    act(
        &run,
        BaseOp::MoveCard {
            group: 1,
            row: 0,
            to: String::new(),
        },
    );
    assert!(!run.file("Books/Dune.md").contains("status"));
    act(
        &run,
        BaseOp::MoveCard {
            group: 7,
            row: 0,
            to: "x".into(),
        },
    );
    let columns = |run: &Run| {
        books(run)
            .groups
            .iter()
            .map(|g| {
                (
                    g.value.clone(),
                    g.rows.iter().map(|r| r.name.clone()).collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        columns(&run),
        [
            ("done".to_string(), vec!["Größe 😀".to_string()]),
            ("reading".into(), vec!["Zen".into()]),
            (String::new(), vec!["Dune".into()])
        ]
    );

    // a new card is a note in the folder of the base, with the value of its column; it is shown
    act(
        &run,
        BaseOp::NewCard {
            column: "done".into(),
        },
    );
    assert_eq!(run.file("Untitled.md"), "---\nstatus: done\n---\n");
    assert_eq!(
        run.app
            .tabs()
            .tabs
            .iter()
            .filter_map(|t| t.rel.clone())
            .collect::<Vec<_>>(),
        ["Books.base", "Untitled.md"]
    );
    run.app.run(Command::SelectTab { index: 0 });
    act(&run, BaseOp::NewNote);
    assert_eq!(run.file("Untitled 1.md"), "");
    run.end();
}

/// A base that changed on disk is read again where it is open; bases are made, inserted
/// into a note and shown inside one.
#[test]
fn an_open_base_follows_its_file_and_bases_are_made_and_embedded() {
    let run = Run::start("base-reload", &base_vault());
    run.open("Books.base");
    act(&run, BaseOp::Show { view: 1 });
    run.heard();
    fs::write(
        run.root.join("Documents/Vault/Books.base"),
        BASE.replace("name: Board", "name: Tafel"),
    )
    .unwrap();
    run.app.run(Command::Reload);
    assert!(run.heard().contains(&Effect::DocReloaded {
        rel: "Books.base".into()
    }));
    let b = books(&run);
    assert_eq!((b.view, b.views[1].name.as_str()), (1, "Tafel"));
    // what is no base is shown as that, and nothing is done to it
    fs::write(run.root.join("Documents/Vault/Bad.base"), "views: [").unwrap();
    run.app.run(Command::Reload);
    run.open("Bad.base");
    let bad = run.app.base("Bad.base".into()).unwrap();
    assert_eq!(
        (bad.groups.len(), bad.errors.len(), bad.unreadable),
        (0, 1, true)
    );
    run.app.base_do(
        "Bad.base".into(),
        BaseOp::AddView {
            layout: BaseLayout::List,
        },
    );
    run.app.background();
    assert_eq!(run.file("Bad.base"), "views: [");

    // a new base beside the file shown, and one inserted into a note
    run.open("Books/Dune.md");
    run.app.run(Command::NewBase { folder: None });
    let tabs = run.app.tabs();
    assert_eq!(
        (
            tabs.tabs[tabs.active as usize].kind,
            tabs.tabs[tabs.active as usize].rel.as_deref()
        ),
        (TabKind::Base, Some("Books/Untitled.base"))
    );
    assert_eq!(run.file("Books/Untitled.base"), notes_core::bases::NEW_BASE);
    assert_eq!(
        run.app
            .base("Books/Untitled.base".into())
            .map(|b| b.columns.len()),
        Some(2)
    );
    run.open("Other.md");
    run.app.run(Command::InsertBase { at: None });
    let note = run.app.note("Other.md".into()).unwrap();
    let source = note
        .blocks
        .iter()
        .find_map(|b| {
            if let BlockKind::Base { source } = &b.kind {
                Some(source.clone())
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(source, notes_core::bases::NEW_BASE.trim_end());

    // inside a note: of its source, by the name of a view, read only (no property to edit, no card to move)
    let text = run.app.doc_text("Books.base".into()).unwrap();
    let inside = run.app.embedded_base(
        "Other.md".into(),
        text.clone(),
        Some("List".into()),
        String::new(),
    );
    // (a base lists the files of its folder: the three notes and the base that was made there)
    assert_eq!(
        (
            inside.view,
            inside.layout,
            inside.groups[0]
                .rows
                .iter()
                .map(|r| r.name.as_str())
                .collect::<Vec<_>>()
        ),
        (
            3,
            BaseLayout::List,
            vec!["Dune", "Größe 😀", "Zen", "Untitled"]
        )
    );
    assert!(
        inside.groups[0]
            .rows
            .iter()
            .all(|r| r.cells.iter().all(|c| c.key.is_none()))
    );
    let board = run.app.embedded_base(
        "Other.md".into(),
        text.clone(),
        Some("Tafel".into()),
        "zen".into(),
    );
    assert_eq!(
        (
            board.layout,
            board.column_key,
            board.total,
            board.search.as_deref()
        ),
        (BaseLayout::Kanban, None, 1, Some("zen"))
    );
    assert_eq!(
        run.app
            .embedded_base(
                "Other.md".into(),
                text,
                Some("No such view".into()),
                String::new()
            )
            .view,
        0
    );
    // `this` is the note it stands in
    let this = run.app.embedded_base(
        "Other.md".into(),
        "filters: file.name == this.file.name\nviews:\n  - type: table\n".into(),
        None,
        String::new(),
    );
    assert_eq!(
        this.groups[0]
            .rows
            .iter()
            .map(|r| r.rel.as_str())
            .collect::<Vec<_>>(),
        ["Other.md"]
    );
    run.end();
}

/// A base whose file is no base since it changed on disk shows no row and takes no change:
/// not of its file, and not of a note through a cell or a card of what it showed before.
#[test]
fn an_unreadable_base_is_not_shown_and_changes_nothing() {
    // (it tells of a formula that fails already: that stays, behind what is told of the file)
    let base = BASE.replace("double: pages * 2", "double: pages +* 2");
    let files: Vec<(&str, &str)> = base_vault()
        .into_iter()
        .map(|(name, text)| {
            if name == "Books.base" {
                (name, base.as_str())
            } else {
                (name, text)
            }
        })
        .collect();
    let run = Run::start("base-unreadable", &files);
    run.open("Books.base");
    let dune = run.file("Books/Dune.md");
    let failing = books(&run).errors;
    assert!(!failing.is_empty());
    let torn = format!("<<<<<<< HEAD\n{base}=======\n{base}>>>>>>> theirs\n");
    fs::write(run.root.join("Documents/Vault/Books.base"), &torn).unwrap();
    run.app.run(Command::Reload);
    let b = books(&run);
    assert_eq!(
        (
            b.unreadable,
            b.groups.len(),
            b.columns.len(),
            b.total,
            b.errors.len()
        ),
        (true, 0, 0, 0, failing.len() + 1)
    );
    assert!(
        b.errors[0].contains("Books.base")
            && b.errors[0].contains("could not be read")
            && b.errors[1..] == failing[..],
        "{:?}",
        b.errors
    );
    for op in [
        BaseOp::Check {
            group: 0,
            row: 2,
            column: 3,
        },
        BaseOp::Select {
            group: 0,
            row: 2,
            column: 1,
            extend: false,
        },
        BaseOp::Key {
            key: BaseKey::Clear,
        },
        BaseOp::Edit {
            group: 0,
            row: 2,
            column: 1,
        },
        BaseOp::AddView {
            layout: BaseLayout::List,
        },
        BaseOp::Show { view: 1 },
        BaseOp::MoveCard {
            group: 1,
            row: 0,
            to: "done".into(),
        },
        BaseOp::NewNote,
    ] {
        assert_eq!(act(&run, op), None);
    }
    let b = books(&run);
    assert_eq!((b.view, b.selection, b.editing), (0, None, None));
    assert_eq!(run.app.base_export("Books.base".into(), false), None);
    run.app.background();
    assert_eq!(
        (run.file("Books.base"), run.file("Books/Dune.md")),
        (torn, dune)
    );
    assert!(!run.root.join("Documents/Vault/Untitled.md").exists());

    // the file is put right: the base is shown as it has it, and its cells work again
    fs::write(run.root.join("Documents/Vault/Books.base"), BASE).unwrap();
    run.app.run(Command::Reload);
    let b = books(&run);
    assert_eq!((b.unreadable, b.total, b.errors.len()), (false, 3, 0));
    act(
        &run,
        BaseOp::Check {
            group: 0,
            row: 2,
            column: 3,
        },
    );
    assert!(run.file("Books/Dune.md").contains("done: true"));
    act(
        &run,
        BaseOp::ToggleSort {
            prop: "note.pages".into(),
        },
    );
    assert_eq!(
        run.file("Books.base"),
        base_written(vec![ShownOp::ToggleSort("note.pages".into())])
    );
    run.end();
}

// ---------- the graph ----------

/// The graph is the core's: the same dots and links, at the same places after the same
/// steps; it is kept from call to call, and follows a rename.
#[test]
fn the_graph_steps_as_the_cores() {
    let run = Run::start(
        "graph",
        &[
            ("A.md", "[[B]] and [[C]]\n"),
            ("B.md", "[[C]]\n"),
            ("C.md", "c\n"),
            ("Größe 😀.md", "alone\n"),
        ],
    );
    run.app.run(Command::ShowGraph { new_tab: false });
    assert_eq!(run.app.tabs().tabs[0].kind, TabKind::Graph);
    // the core's own graph of this vault, stepped beside the app's
    let core = |steps: usize| {
        run.app.call(move |host| {
            let mut g = notes_core::graph::Graph::of(&host.core.vault, None);
            (0..steps).for_each(|_| {
                g.step();
            });
            (g.pos.clone(), g.edges.clone(), g.deg.clone(), g.settled)
        })
    };
    let g = run.app.graph_step(0);
    let (pos, edges, deg, _) = core(0);
    assert_eq!(
        g.nodes
            .iter()
            .map(|n| (n.rel.as_str(), n.name.as_str(), n.links))
            .collect::<Vec<_>>(),
        [
            ("A.md", "A", 2),
            ("B.md", "B", 2),
            ("C.md", "C", 2),
            ("Größe 😀.md", "Größe 😀", 0)
        ]
    );
    assert_eq!(
        g.nodes.iter().map(|n| [n.at.x, n.at.y]).collect::<Vec<_>>(),
        pos
    );
    assert_eq!(
        g.edges.iter().map(|e| (e.from, e.to)).collect::<Vec<_>>(),
        edges
    );
    assert_eq!(
        (g.edges.len(), deg, g.settled),
        (3, vec![2.0, 2.0, 2.0, 0.0], false)
    );
    // (a dot is as large as the core's)
    assert_eq!(
        g.nodes.iter().map(|n| n.radius).collect::<Vec<_>>(),
        run.app.call(|host| (0..4)
            .map(|i| notes_core::graph::Graph::of(&host.core.vault, None).radius(i))
            .collect::<Vec<_>>())
    );
    assert_eq!(g.nodes[3].radius, 4.0);
    // (the note that was shown before the graph)
    assert_eq!(g.current, Some(0));

    // three steps, then seven more: ten of the core's
    run.app.graph_step(3);
    let g = run.app.graph_step(7);
    assert_eq!(
        g.nodes.iter().map(|n| [n.at.x, n.at.y]).collect::<Vec<_>>(),
        core(10).0
    );
    // a renamed note keeps its dot where it stands
    let stood = g.nodes[1].at;
    run.app.run(Command::Rename {
        rel: "B.md".into(),
        name: "Zett".into(),
    });
    let g = run.app.graph_step(0);
    assert_eq!((g.nodes[3].rel.as_str(), g.nodes[3].at), ("Zett.md", stood));
    // it comes to rest, and a step more moves nothing
    let mut g = run.app.graph_step(64);
    for _ in 0..200 {
        if g.settled {
            break;
        }
        g = run.app.graph_step(64);
    }
    assert!(g.settled);
    assert_eq!(run.app.graph_step(5), g);
    run.end();
}

// ---------- Mermaid ----------

/// A chart is read, measured by the app and laid out by the core: the same boxes and lines
/// the core makes of these sizes.
#[test]
fn a_mermaid_chart_is_laid_out_as_the_core_lays_it_out() {
    let source = "graph LR\nA[Größe 😀] --> B{Is it?}\nB -->|yes| C((x))\nB -.-> D(round)\nA ==> D";
    let chart = mermaid_chart(source.into()).unwrap();
    assert_eq!(
        chart
            .nodes
            .iter()
            .map(|n| (n.label.as_str(), n.shape))
            .collect::<Vec<_>>(),
        [
            ("Größe 😀", MermaidShape::Rect),
            ("Is it?", MermaidShape::Diamond),
            ("x", MermaidShape::Circle),
            ("round", MermaidShape::Round)
        ]
    );
    assert_eq!(
        chart
            .edges
            .iter()
            .map(|e| (e.from, e.to, e.label.as_str(), e.dashed, e.thick, e.arrow))
            .collect::<Vec<_>>(),
        [
            (0, 1, "", false, false, true),
            (1, 2, "yes", false, false, true),
            (1, 3, "", true, false, true),
            (0, 3, "", false, true, true)
        ]
    );
    let sizes = [[70.0, 18.0], [44.5, 18.0], [9.0, 18.0], [40.0, 36.0]];
    let l = mermaid_layout(
        source.into(),
        sizes
            .iter()
            .map(|[width, height]| Size {
                width: *width,
                height: *height,
            })
            .collect(),
    )
    .unwrap();
    // the core's own, measuring each label as the app did
    let parsed = notes_core::mermaid::parse(source).unwrap();
    let core = notes_core::mermaid::layout(&parsed, |label| {
        sizes[parsed.nodes.iter().position(|n| n.label == label).unwrap()]
    });
    assert_eq!([l.size.width, l.size.height], core.size);
    assert_eq!(
        l.boxes
            .iter()
            .map(|b| ([b.center.x, b.center.y], [b.size.width, b.size.height]))
            .collect::<Vec<_>>(),
        core.boxes
            .iter()
            .map(|b| (b.center, b.size))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        l.lines
            .iter()
            .map(|line| [[line.from.x, line.from.y], [line.to.x, line.to.y]])
            .collect::<Vec<_>>(),
        core.lines
    );
    assert_eq!((l.boxes.len(), l.lines.len()), (4, 4));
    // sizes that are missing or none are no size; what is no flowchart is none
    assert!(
        mermaid_layout(
            source.into(),
            vec![Size {
                width: f32::NAN,
                height: -1.0
            }]
        )
        .is_some()
    );
    assert_eq!(
        (
            mermaid_chart("pie\n\"a\": 1".into()),
            mermaid_layout("pie".into(), vec![])
        ),
        (None, None)
    );
}

// ---------- Live Preview ----------

const LIVE: &str = "---\ntitle: ä\n---\n# Größe 😀\n\nerste *Zeile* 😀\nzweite\n\n- eins\n- zwei\n\n```\ncode 😀\n```\n";

fn edit(start: u32, count: u32) -> LiveEdit {
    LiveEdit { start, count }
}

/// The lines a tap opens, what the note becomes when the editor changed, and how the
/// editor follows a reload: lines by their number, places in UTF-16 units.
#[test]
fn live_preview_opens_types_and_follows() {
    let text = || LIVE.to_string();
    // every line is of a block that is where it says, and holds what it says
    for line in 0..15 {
        let b = live_block(text(), line);
        assert!(
            b.edit.start <= line.min(14) && line.min(14) < b.edit.start + b.edit.count,
            "{line}: {b:?}"
        );
        assert_eq!(slice(LIVE, b.start, b.end), b.text, "{line}");
    }
    let head = live_block(text(), 3);
    assert_eq!(
        head,
        LiveBlock {
            edit: edit(3, 1),
            start: 17,
            end: 27,
            text: "# Größe 😀".into()
        }
    );
    // the properties and a code block stay whole; a blank line is a block of its own
    assert_eq!(
        (
            live_block(text(), 1).edit,
            live_block(text(), 12).edit,
            live_block(text(), 4)
        ),
        (
            edit(0, 3),
            edit(11, 3),
            LiveBlock {
                edit: edit(4, 1),
                start: 28,
                end: 28,
                text: String::new()
            }
        )
    );
    assert_eq!(live_block(text(), 99).edit, edit(14, 1));

    // typing: the note with the editor's text in place of its lines
    let typed = live_typed(text(), edit(3, 1), "# Größer 😀\nneu".into(), false);
    assert_eq!(
        (typed.text.as_str(), typed.edit, &typed.next),
        (
            LIVE.replace("# Größe 😀", "# Größer 😀\nneu").as_str(),
            edit(3, 2),
            &None
        )
    );
    // its lines deleted as a whole: they leave the note, and the line that follows opens
    let gone = live_typed(text(), edit(5, 1), String::new(), true);
    assert_eq!(gone.text, LIVE.replace("erste *Zeile* 😀\n", ""));
    assert_eq!(
        gone.next,
        Some(LiveBlock {
            edit: edit(5, 1),
            start: 29,
            end: 35,
            text: "zweite".into()
        })
    );

    // a reload: the lines follow their text, show what took its place, or are gone
    let moved = format!("oben\n{LIVE}");
    assert_eq!(
        live_follow(edit(5, 2), "erste *Zeile* 😀\nzweite".into(), text(), moved),
        LiveFollow::Moved { edit: edit(6, 2) }
    );
    assert_eq!(
        live_follow(
            edit(5, 1),
            "erste *Zeile* 😀".into(),
            text(),
            LIVE.replace("erste", "letzte")
        ),
        LiveFollow::Shows {
            text: "letzte *Zeile* 😀".into()
        }
    );
    assert_eq!(
        live_follow(edit(5, 1), "erste".into(), text(), "kurz\n".into()),
        LiveFollow::Gone
    );
    // a property set above one of two lines that are alike: it stays the one it was
    let twice = "# A\n- [ ] TODO\n# B\n- [ ] TODO\n";
    assert_eq!(
        live_follow(
            edit(3, 1),
            "- [ ] TODO".into(),
            twice.into(),
            format!("---\ndue:\n---\n{twice}")
        ),
        LiveFollow::Moved { edit: edit(6, 1) }
    );
    assert_eq!(live_below(text()).map(|b| b.edit), Some(edit(14, 1)));
    assert_eq!(live_below("no blank line at the end".into()), None);
    // no blank line there: one is added, and is what opens
    let added = live_append("no blank line at the end".into());
    assert_eq!(
        (added.text.as_str(), added.edit, &added.next),
        ("no blank line at the end\n", edit(1, 1), &None)
    );
    assert_eq!(
        live_block(added.text, added.edit.start),
        LiveBlock {
            edit: edit(1, 1),
            start: 25,
            end: 25,
            text: String::new()
        }
    );
}

/// The cursor leaves the editor at its edges for the block beside it, and a selection
/// grows over the blocks beside it.
#[test]
fn live_preview_steps_and_grows() {
    let text = || LIVE.to_string();
    // where the cursor is in the editor: behind an emoji it is two units further
    let buf = "ä😀\nb";
    let at = |cursor| live_edge(buf.into(), cursor);
    assert_eq!(
        at(0),
        LiveEdge {
            top: true,
            bottom: false,
            start: true,
            end: false
        }
    );
    assert_eq!(
        at(3),
        LiveEdge {
            top: true,
            bottom: false,
            start: false,
            end: false
        }
    );
    assert_eq!(
        at(4),
        LiveEdge {
            top: false,
            bottom: true,
            start: false,
            end: false
        }
    );
    assert_eq!(
        at(5),
        LiveEdge {
            top: false,
            bottom: true,
            start: false,
            end: true
        }
    );

    let step = |from: LiveEdit, to, folds: &[u32]| {
        live_step(text(), from, to, folds.to_vec()).map(|b| (b.edit, b.text))
    };
    assert_eq!(
        step(edit(5, 1), LiveTo::Below, &[]),
        Some((edit(6, 1), "zweite".into()))
    );
    assert_eq!(
        step(edit(5, 1), LiveTo::Above, &[]),
        Some((edit(4, 1), String::new()))
    );
    assert_eq!(
        step(edit(5, 1), LiveTo::First, &[]),
        Some((edit(3, 1), "# Größe 😀".into()))
    );
    assert_eq!(
        step(edit(5, 1), LiveTo::Last, &[]),
        Some((edit(14, 1), String::new()))
    );
    // the properties are not walked into, and what a fold hides is passed over
    assert_eq!(step(edit(3, 1), LiveTo::Above, &[]), None);
    assert_eq!(step(edit(3, 1), LiveTo::Below, &[3]), None);
    assert_eq!(
        step(edit(6, 1), LiveTo::Below, &[8, 99]),
        Some((edit(7, 1), String::new()))
    );
    assert_eq!(
        step(edit(11, 3), LiveTo::Above, &[]),
        Some((edit(10, 1), String::new()))
    );

    // growing: over the block below, the one above (the cursor moves by what was put before it), all
    let grow = |from: LiveEdit, up, down, all| live_grow(text(), from, up, down, all, vec![]);
    assert_eq!(
        grow(edit(5, 1), false, true, false),
        Some(LiveGrown {
            edit: edit(5, 2),
            text: "erste *Zeile* 😀\nzweite".into(),
            shift: 0
        })
    );
    assert_eq!(
        grow(edit(6, 1), true, false, false),
        Some(LiveGrown {
            edit: edit(5, 2),
            text: "erste *Zeile* 😀\nzweite".into(),
            shift: units("erste *Zeile* 😀\n")
        })
    );
    assert_eq!(units("erste *Zeile* 😀\n"), 17);
    let all = grow(edit(6, 1), false, false, true).unwrap();
    assert_eq!(
        (all.edit, all.shift, all.text.as_str()),
        (
            edit(3, 12),
            units("# Größe 😀\n\nerste *Zeile* 😀\n"),
            &LIVE[18..]
        )
    );
    assert_eq!(grow(edit(3, 12), true, true, true), None);
}

/// What is found in a note, in UTF-16 units; the step from hit to hit, and the replacement.
#[test]
fn find_steps_and_replaces() {
    let text = "Größe 😀 größe GRÖSSE";
    let found = find(text.into(), "GRÖSSE".to_lowercase().replace("ss", "ß"));
    assert_eq!(
        found,
        [
            TextRange { start: 0, end: 5 },
            TextRange { start: 9, end: 14 }
        ]
    );
    assert_eq!(
        found
            .iter()
            .map(|r| slice(text, r.start, r.end))
            .collect::<Vec<_>>(),
        ["Größe", "größe"]
    );
    assert_eq!(find(text.into(), String::new()), []);
    assert_eq!(
        [
            find_step(1, 2, 1),
            find_step(0, 2, -1),
            find_step(5, 2, 0),
            find_step(3, 0, 1)
        ],
        [0, 1, 1, 0]
    );
    assert_eq!(
        find_replace(text.into(), "größe".into(), "X".into(), Some(1)),
        "Größe 😀 X GRÖSSE"
    );
    assert_eq!(
        find_replace(text.into(), "größe".into(), "X".into(), None),
        "X 😀 X GRÖSSE"
    );
    assert_eq!(
        find_replace(text.into(), "größe".into(), "X".into(), Some(7)),
        text
    );
}

/// The shown text of a span, where it is shown as it is written.
fn shown(span: &Span) -> Option<&str> {
    match span {
        Span::Text { text }
        | Span::Bold { text }
        | Span::Italic { text }
        | Span::Code { text }
        | Span::Strike { text }
        | Span::Highlight { text } => Some(text),
        Span::Tag { tag } => Some(tag),
        Span::Url { label, .. } => Some(label),
        Span::Wiki { .. } | Span::Math { .. } | Span::Footnote { .. } | Span::InlineNote { .. } => {
            None
        }
    }
}

/// The spans of a block in the order `Block::places` has them, and for a code block its text.
fn pieces(kind: &BlockKind) -> Vec<Option<&str>> {
    fn of(spans: &[Span]) -> Vec<Option<&str>> {
        spans.iter().map(shown).collect()
    }
    match kind {
        BlockKind::Heading { spans, .. }
        | BlockKind::Footnote { spans, .. }
        | BlockKind::Quote { spans }
        | BlockKind::Item { spans, .. }
        | BlockKind::Text { spans } => spans.iter().map(shown).collect(),
        BlockKind::Callout { title, body, .. } => of(title)
            .into_iter()
            .chain(body.iter().flat_map(|line| of(line)))
            .collect(),
        BlockKind::Table { rows } => rows.iter().flatten().flat_map(|cell| of(cell)).collect(),
        BlockKind::Code { text, .. } => vec![Some(text.as_str())],
        _ => vec![],
    }
}

/// A tap on drawn text becomes a cursor in its Markdown: each span of a block says where
/// in the note what it shows is written, also behind characters that are two units.
#[test]
fn a_tap_on_a_drawn_block_is_a_place_in_its_markdown() {
    let run = Run::start("places", &[("Note.md", NOTE), ("Other.md", "o\n")]);
    let note = run.app.note("Note.md".into()).unwrap();
    let all: Vec<u16> = note.text.encode_utf16().collect();
    let mut told = 0;
    for block in &note.blocks {
        let pieces = pieces(&block.kind);
        assert_eq!(block.places.len(), pieces.len(), "{block:?}");
        for (place, piece) in block.places.iter().zip(&pieces) {
            // what is told is where that text stands; nothing is told of what is shown otherwise
            let Some(at) = place else { continue };
            let piece: Vec<u16> = piece
                .unwrap_or_else(|| panic!("{block:?}"))
                .encode_utf16()
                .collect();
            assert_eq!(
                &all[*at as usize..*at as usize + piece.len()],
                &piece[..],
                "{block:?}"
            );
            told += 1;
        }
    }
    assert_eq!(told, 31, "every piece that is written as it is shown");
    let block = |line: u32| note.blocks.iter().find(|b| b.line == line).unwrap();
    // the heading: behind "# ", in the editor that opens on its line
    let opened = live_block(note.text.clone(), 5);
    assert_eq!(
        (opened.text.as_str(), block(5).places.as_slice()),
        ("# Überschrift 😀", [Some(opened.start + 2)].as_slice())
    );
    // a tap 3 units into "bold" is a cursor 3 units behind where it is written in the editor's text
    let line = block(7);
    let BlockKind::Text { spans } = &line.kind else {
        panic!()
    };
    let bold = spans
        .iter()
        .position(|s| {
            *s == Span::Bold {
                text: "bold".into(),
            }
        })
        .unwrap();
    let opened = live_block(note.text.clone(), 7);
    let cursor = line.places[bold].unwrap() - opened.start + 3;
    assert_eq!(slice(&opened.text, 0, cursor), "Text with **bol");
    // as `live_tap` says it, from what each span shows; no further than the span goes
    let lens: Vec<u32> = spans.iter().map(|s| shown(s).map_or(1, units)).collect();
    let tap = |span: usize, into: u32| {
        live_tap(
            line.places.clone(),
            lens.clone(),
            span as u32,
            into,
            opened.start,
            opened.end,
        )
    };
    assert_eq!(tap(bold, 3), cursor);
    assert_eq!(slice(&opened.text, 0, tap(bold, 99)), "Text with **bold");
    // the label of a link is not written where it is shown; a cell of a table is a copy
    let wiki = spans
        .iter()
        .position(|s| matches!(s, Span::Wiki { .. }))
        .unwrap();
    assert_eq!(line.places[wiki], None);
    // (a tap on it: behind the span before it; on a cell: at the end of the table's lines)
    assert_eq!(
        tap(wiki, 2),
        line.places[wiki - 1].unwrap() + lens[wiki - 1] - opened.start
    );
    let table = live_block(note.text.clone(), 19);
    assert_eq!(
        live_tap(
            block(19).places.clone(),
            vec![1; 4],
            2,
            0,
            table.start,
            table.end
        ),
        table.end - table.start
    );
    // (nothing before it has a place: before the first that has one behind it)
    assert_eq!(
        live_tap(vec![None, Some(12), Some(20)], vec![3, 4, 2], 0, 1, 10, 30),
        2
    );
    // (a place of another text, as of a note inside this one, stays inside the lines)
    assert_eq!(
        (
            live_tap(vec![Some(99)], vec![4], 0, 2, 10, 30),
            live_tap(vec![Some(3)], vec![4], 0, 0, 10, 30),
            live_tap(vec![], vec![], 0, 0, 10, 30)
        ),
        (20, 0, 20)
    );
    assert!(block(19).places.iter().all(Option::is_none) && block(19).places.len() == 4);
    // a list item behind its marker, a code block at its first line, the lines of a callout
    assert_eq!(
        slice(
            &note.text,
            block(10).places[0].unwrap() - 6,
            block(10).places[0].unwrap()
        ),
        "- [x] "
    );
    assert_eq!(
        slice(
            &note.text,
            block(23).places[0].unwrap() - 8,
            block(23).places[0].unwrap()
        ),
        "```rust\n"
    );
    assert_eq!(block(16).places.iter().filter(|p| p.is_some()).count(), 2);
    run.end();
}
