//! Scripts in the window: the editor of a script (`Tab::Script`) and what its last run
//! printed (`Tab::Output`), shown as Markdown while it runs. The text of an open script is
//! held here (`App::scripts`, lent to the core with the canvases and bases: `watch::OpenDocs`)
//! and saved by the vault like every edit; running, stopping and what a script may do are
//! those of `notes_script`, which the core asks (`notes_core::script::Host`).
use super::*;
use notes_script::State;
use notes_script::highlight::Kind;

/// The colour of a part of a script (`notes_script::highlight`) in the palette `p`.
pub(crate) fn syntax_color(kind: Kind, p: &Pal) -> Color32 {
    // ponytail: strings, numbers and names are one green, orange and blue for all light and
    // one for all dark themes; give `Pal` colours of its own for them if a theme asks for it
    let dark = [p.bg.r(), p.bg.g(), p.bg.b()]
        .into_iter()
        .map(u32::from)
        .sum::<u32>()
        < 384;
    let c = |d: u32, l: u32| {
        let h = if dark { d } else { l };
        Color32::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8)
    };
    match kind {
        Kind::Keyword => p.accent,
        Kind::Comment => p.faint,
        Kind::String => c(0x98c379, 0x3a7d2c),
        Kind::Number | Kind::Decorator => c(0xd19a66, 0xa35a00),
        Kind::Def => c(0x61afef, 0x1f5fbf),
    }
}

/// The text of a script as its editor shows it: in the fixed-width font, each part in the
/// colour of what it is.
pub(crate) fn python_job(text: &str, size: f32, p: &Pal) -> LayoutJob {
    let mut job = LayoutJob::default();
    let format = |color: Color32| TextFormat {
        font_id: FontId::monospace(size),
        color,
        ..Default::default()
    };
    let mut at = 0;
    for (a, b, kind) in notes_script::highlight::spans(text) {
        // (never back: a part is appended once, whatever the reader says of where it is)
        if a < at || b > text.len() {
            continue;
        }
        job.append(&text[at..a], 0.0, format(p.text));
        job.append(&text[a..b], 0.0, format(syntax_color(kind, p)));
        at = b;
    }
    job.append(&text[at..], 0.0, format(p.text));
    job
}

impl App {
    /// The editor of the script at `rel`: its text in a fixed-width font, as it is typed.
    pub(crate) fn script_view(&mut self, ui: &mut egui::Ui, rel: &Path, p: &Pal) {
        let Some(mut text) = self.scripts.text(rel).map(str::to_string) else {
            return;
        };
        let size = self.font_size;
        let id = self.editor_id(ui.ctx(), "script", rel);
        // a tab key indents by four blanks, as the lines of a new script are: Python takes
        // tabs and blanks in one block for an error
        if ui.memory(|m| m.has_focus(id)) {
            ui.input_mut(|i| {
                for e in &mut i.events {
                    if matches!(e, egui::Event::Key { key: Key::Tab, pressed: true, modifiers, .. } if modifiers.is_none()) {
                        *e = egui::Event::Text("    ".into());
                    }
                }
            });
        }
        egui::ScrollArea::both()
            .id_salt(("script", rel))
            .auto_shrink(false)
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin {
                        left: 24,
                        right: 24,
                        top: 8,
                        bottom: 120,
                    })
                    .show(ui, |ui| {
                        // ponytail: coloured anew every frame, as a note is; keep the job by the text's revision if long scripts get slow
                        let mut lay = |ui: &egui::Ui, b: &dyn egui::TextBuffer, wrap: f32| {
                            let mut job = python_job(b.as_str(), size, p);
                            job.wrap.max_width = wrap;
                            ui.fonts_mut(|f| f.layout_job(job))
                        };
                        let r = ui.add(
                            egui::TextEdit::multiline(&mut text)
                                .id(id)
                                .font(FontId::monospace(size))
                                .text_color(p.text)
                                .frame(egui::Frame::NONE)
                                .desired_width(f32::INFINITY)
                                .desired_rows(30)
                                .lock_focus(true)
                                .layouter(&mut lay),
                        );
                        if r.changed() && self.scripts.edit(rel, text) {
                            // pending like any edit: saved shortly, held back by a conflict
                            self.core.vault.edit_doc(rel);
                        }
                    });
            });
    }

    /// What the last run of the script at `rel` printed, as Markdown (links, tags and web
    /// addresses in it are followed as in a note), under how the run stands and what can be
    /// done about it. While the script runs, what it prints is added block by block
    /// (`notes_script::committed`); nothing of it is kept in the vault.
    pub(crate) fn output_view(
        &mut self,
        ui: &mut egui::Ui,
        rel: &Path,
        vault: &Path,
        p: &Pal,
        acts: &mut Vec<Act>,
    ) {
        let tr = crate::i18n::tr;
        let size = self.font_size;
        let avail = ui.available_width();
        let width = if self.readable {
            700.0f32.min(avail - 48.0)
        } else {
            avail - 80.0
        };
        let side = ((avail - width) / 2.0).max(16.0);
        let run = notes_script::run_of(&self.core, rel)
            .map(|r| (r.text().to_string(), r.status(), r.state.clone()));
        let cmd = |acts: &mut Vec<Act>, c: Command| acts.push(Act::Cmd(c));
        ui.horizontal(|ui| {
            ui.add_space(side);
            match &run {
                None => {
                    ui.label(RichText::new(tr("This script was not run yet.")).color(p.muted));
                }
                Some((_, status, state)) => {
                    let color = if matches!(state, State::Failed(_)) {
                        p.accent
                    } else {
                        p.muted
                    };
                    ui.label(RichText::new(status).color(color));
                    if matches!(state, State::Running) {
                        ui.spinner();
                    }
                }
            }
            ui.add_space(8.0);
            match run.as_ref().map(|r| &r.2) {
                Some(State::Asking(_)) => {
                    if ui.button(tr("Allow")).clicked() {
                        cmd(
                            acts,
                            Command::AllowScript {
                                rel: rel.to_path_buf(),
                                allow: true,
                            },
                        );
                    }
                    if ui.button(tr("Stop")).clicked() {
                        cmd(
                            acts,
                            Command::AllowScript {
                                rel: rel.to_path_buf(),
                                allow: false,
                            },
                        );
                    }
                }
                // what the script asks the user: a choice of its options, or a text to type
                Some(State::Input(q)) => {
                    let answer = |acts: &mut Vec<Act>, answer: String| {
                        cmd(
                            acts,
                            Command::AnswerScript {
                                rel: rel.to_path_buf(),
                                answer,
                            },
                        )
                    };
                    if q.options.is_empty() {
                        // (the text typed so far is this question's: another one starts with its own default)
                        let id = ui.scope_id().with((
                            "script answer",
                            rel,
                            &q.text,
                            self.core.ws.active,
                        ));
                        let typed = ui.data_mut(|d| d.get_temp::<String>(id));
                        // (the field has the keys when the question comes up, and is left like any other)
                        let fresh = typed.is_none();
                        let mut text = typed.unwrap_or_else(|| q.default.clone());
                        let field = ui.add(
                            egui::TextEdit::singleline(&mut text)
                                .id(id.with("field"))
                                .desired_width(240.0),
                        );
                        if fresh {
                            field.request_focus();
                        }
                        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                        if ui.button(tr("OK")).clicked() || entered {
                            ui.data_mut(|d| d.remove::<String>(id));
                            answer(acts, text);
                        } else {
                            ui.data_mut(|d| d.insert_temp(id, text));
                        }
                    } else {
                        for option in &q.options {
                            if ui.button(option).clicked() {
                                answer(acts, option.clone());
                            }
                        }
                    }
                    if ui.button(tr("Stop")).clicked() {
                        cmd(acts, Command::StopScript(Some(rel.to_path_buf())));
                    }
                }
                Some(State::Running) => {
                    if ui.button(tr("Stop")).clicked() {
                        cmd(acts, Command::StopScript(Some(rel.to_path_buf())));
                    }
                }
                _ => {
                    if ui.button(tr("Run again")).clicked() {
                        cmd(acts, Command::RunScript(Some(rel.to_path_buf())));
                    }
                }
            }
            if ui.button(tr("Open script")).clicked() {
                acts.push(Act::Open(rel.to_path_buf(), false));
            }
        });
        ui.separator();
        let mut clicks = vec![];
        // (while the script runs, the view follows what is printed as long as it is at its
        // end, and stays where the user scrolled to; a finished output is read from its top)
        let running = matches!(
            run.as_ref().map(|r| &r.2),
            Some(State::Running | State::Asking(_) | State::Input(_))
        );
        let text = run.map(|r| r.0).unwrap_or_default();
        egui::ScrollArea::vertical()
            .id_salt(("output", rel))
            .auto_shrink(false)
            .stick_to_bottom(running)
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.add_space(side);
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        ui.add_space(12.0);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let lines: Vec<&str> = text.split('\n').collect();
                        let resolve = |t: &str| self.core.vault.resolve(t);
                        let rx = Rx {
                            lines: &lines,
                            ..Rx::new(p, size, vault, &resolve)
                        };
                        md::render(ui, &lines, 0, &rx, &mut clicks);
                        ui.add_space(60.0);
                    });
                });
            });
        for c in clicks {
            match c {
                Click::Link(t) => acts.push(Act::OpenLink(t)),
                Click::Open(f) => acts.push(Act::Open(f, false)),
                Click::Tag(t) => acts.push(Act::Search(t)),
                Click::Url(u) => acts.push(Act::OpenWeb(u)),
                // (a task box or a heading of the output belongs to no note: nothing to check or fold)
                Click::Task(_) | Click::Fold(_) | Click::ExportCsv(_) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The editor of a script shows all of its text, a keyword, a string and a comment each
    /// in a colour of its own, and what is plain in the colour of text.
    #[test]
    fn a_script_is_coloured_in_its_editor() {
        let p = md::pal(true);
        let text = "import vault  # notes\nprint(\"ü\", 1)\n";
        let job = python_job(text, 14.0, &p);
        assert_eq!(job.text, text);
        let color = |part: &str| {
            let at = text.find(part).unwrap();
            job.sections
                .iter()
                .find(|s| s.byte_range.start.0 <= at && at < s.byte_range.end.0)
                .unwrap()
                .format
                .color
        };
        assert_eq!(
            (
                color("import"),
                color("vault"),
                color("# notes"),
                color("print")
            ),
            (p.accent, p.text, p.faint, p.text)
        );
        let colors = [
            color("import"),
            color("\"ü\""),
            color("# notes"),
            color("1)"),
            color("vault"),
        ];
        assert!(
            colors
                .iter()
                .enumerate()
                .all(|(i, c)| colors[..i].iter().all(|d| d != c)),
            "{colors:?}"
        );
        assert_eq!(python_job("", 14.0, &p).text, "");
    }

    /// What a script asks the user is answered in its output tab: a choice by the button of
    /// an option, a text by the field (which starts with the default) and OK.
    #[test]
    fn what_a_script_asks_is_answered_in_its_output_tab() {
        use crate::extras::review_tests::click_label;
        use notes_script::{Question, Run};
        let rel = Path::new("Scripts/a.py");
        let mut app = App::new();
        let ask = |app: &mut App, options: &[&str], default: &str| {
            let q = Question {
                text: "Which notes?".into(),
                options: options.iter().map(|o| o.to_string()).collect(),
                default: default.into(),
            };
            notes_script::scripts_mut(&mut app.core)
                .unwrap()
                .runs
                .put(Run::stand_in(rel.into(), "so far\n", State::Input(q)));
        };
        let click = |app: &mut App, label: &str| {
            let (ctx, mut acts) = (egui::Context::default(), vec![]);
            let found = click_label(&ctx, label, |ui| {
                app.output_view(ui, rel, Path::new(""), &md::pal(true), &mut acts)
            });
            let answers: Vec<String> = acts
                .into_iter()
                .filter_map(|a| {
                    if let Act::Cmd(Command::AnswerScript { answer, .. }) = a {
                        Some(answer)
                    } else {
                        None
                    }
                })
                .collect();
            (found, answers)
        };
        ask(&mut app, &["all", "open"], "");
        assert_eq!(click(&mut app, "open"), (true, vec!["open".to_string()]));
        assert!(
            click(&mut app, "Which notes?").1.is_empty(),
            "the question is no button"
        );
        ask(&mut app, &[], "Weekly");
        assert_eq!(click(&mut app, "OK"), (true, vec!["Weekly".to_string()]));
    }

    /// A `.py` file opens in the script editor (it is never handed to the system's Python);
    /// what is typed there is saved by the vault, with the line ends its file has; its tab
    /// and its text follow a rename; and nothing is held of it once its tab is closed.
    #[test]
    fn a_script_is_opened_edited_saved_and_followed() {
        let base = std::env::temp_dir().join(format!("nv-gui-script-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("Scripts")).unwrap();
        let dir = base.canonicalize().unwrap();
        fs::write(dir.join("Scripts/a.py"), "print(1)\r\n").unwrap();
        fs::write(dir.join("Note.md"), "n").unwrap();
        let mut app = App::new();
        app.core.sessions.clear();
        assert!(app.switch_vault(dir.clone()));
        let (a, b) = (PathBuf::from("Scripts/a.py"), PathBuf::from("Scripts/b.py"));
        app.open(a.clone(), true);
        assert_eq!(app.tab(), Tab::Script(a.clone()));
        assert_eq!(app.scripts.text(&a), Some("print(1)\n"));
        assert!(app.scripts.edit(&a, "print(2)\n".into()));
        app.core.vault.edit_doc(&a);
        app.flush();
        assert_eq!(fs::read_to_string(dir.join(&a)).unwrap(), "print(2)\r\n");
        app.run_cmd(Command::Rename {
            rel: a.clone(),
            name: "b".into(),
        });
        assert_eq!(
            (app.tab(), app.scripts.text(&b), app.scripts.is_open(&a)),
            (Tab::Script(b.clone()), Some("print(2)\n"), false)
        );
        assert_eq!(fs::read_to_string(dir.join(&b)).unwrap(), "print(2)\r\n");
        app.run_cmd(Command::CloseTab(None));
        assert!(!app.scripts.is_open(&b), "a closed script is let go");
        let _ = fs::remove_dir_all(base);
    }
}
