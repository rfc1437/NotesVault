//! The trash view (`Tab::Trash`): what is in the vault's `.trash` as the core read it
//! (`Core::trash`), each item with where a restore puts it, and a preview of the one
//! selected that cannot be edited. Restore, delete for good and empty are commands of the
//! core; the two that cannot be undone are asked first (`purge_ui`). No frame reads the
//! disk here: the list is the core's, and the previews are those of the file views, read on
//! threads of their own (`files`, `media`).
use super::*;
use notes_core::vault::{TRASH, Trashed};

#[derive(Default)]
pub(crate) struct TrashView {
    /// the name of the item selected
    sel: Option<String>,
    /// the items as last shown: what was previewed of one that changed is read anew
    seen: Vec<Trashed>,
    /// what removes from the trash for good, while the user is asked
    pub(crate) confirm: Option<Command>,
}

/// What a list row says below the name of an item: where a restore puts it, and how large
/// it is.
fn row_detail(item: &Trashed) -> String {
    let tr = crate::i18n::tr;
    let size = if item.dir {
        tr("{} files").replace("{}", &item.files.len().to_string())
    } else {
        notes_core::content::size_text(item.size)
    };
    format!(
        "{} · {size}",
        tr("Restores to “{}”").replace("{}", &rel_str(&item.back_to()))
    )
}

/// What a Markdown link `[label](place)` of an item of the trash that came from `from` means
/// (`Rx::local`): the wiki link to the file of the vault it names from there; none for a web
/// address, which the browser is given; else "", which leads nowhere (`Vault::trash_link`),
/// so that no other address goes to the system.
pub(crate) fn local_link(v: &notes_core::vault::Vault, from: &Path, place: &str) -> Option<String> {
    let place_low = place.trim_start().to_lowercase();
    let web = ["http://", "https://"]
        .iter()
        .any(|s| place_low.starts_with(s));
    (!web).then(|| v.url_link(from, place).unwrap_or_default())
}

impl App {
    /// The trash tab: the items on the left, the one selected on the right.
    pub(crate) fn trash_ui(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>, p: &Pal) {
        // (the window came to the front: another program may have changed the trash. Read
        // here, not asked of the pane: that would focus it)
        if ui.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::WindowFocused(true)))
        }) {
            self.core.trash_stale = true;
        }
        // (what went to the trash since, from this pane or another, a merge, a script)
        self.core.fresh_trash();
        let vault = self
            .core
            .vault
            .folder()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        // what changed in the trash is not shown as it was read before
        if self.trash.seen != self.core.trash {
            for i in &self.trash.seen {
                let abs = vault.join(TRASH).join(&i.name);
                crate::files::forget(&abs);
                media::forget(&abs);
                // (egui keeps a picture by its address: another of the name is shown anew)
                crate::files::forget_picture(ui.ctx(), &crate::md::file_uri(&abs));
            }
            self.trash.seen = self.core.trash.clone();
        }
        // (lent to the drawing, which issues commands and changes nothing of the core)
        let items = std::mem::take(&mut self.core.trash);
        self.trash_list_ui(ui, &items, &vault, acts, p);
        self.core.trash = items;
    }

    fn trash_list_ui(
        &mut self,
        ui: &mut egui::Ui,
        items: &[Trashed],
        vault: &Path,
        acts: &mut Vec<Act>,
        p: &Pal,
    ) {
        let tr = crate::i18n::tr;
        if !self
            .trash
            .sel
            .as_ref()
            .is_some_and(|s| items.iter().any(|i| i.name == *s))
        {
            self.trash.sel = items.first().map(|i| i.name.clone());
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.label(bold(RichText::new(tr("Trash")).size(20.0)));
            ui.label(
                RichText::new(tr("{} items").replace("{}", &items.len().to_string()))
                    .color(p.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(16.0);
                if ui
                    .add_enabled(!items.is_empty(), egui::Button::new(tr("Empty trash")))
                    .clicked()
                {
                    acts.push(Act::Cmd(Command::EmptyTrash));
                }
            });
        });
        if let Some(said) = &self.core.trash_said {
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                ui.label(RichText::new(said).color(p.muted));
            });
        }
        ui.add_space(6.0);
        if items.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                ui.label(RichText::new(tr("The trash is empty.")).color(p.muted));
            });
            return;
        }
        let sel = self.trash.sel.clone();
        let mut pick = None;
        let list_w = 300.0f32.min(ui.available_width() * 0.45);
        ui.horizontal_top(|ui| {
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.set_width(list_w);
                egui::ScrollArea::vertical()
                    .id_salt("trash list")
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        for item in items {
                            let on = sel.as_deref() == Some(item.name.as_str());
                            let text = format!("{}\n{}", item.name, row_detail(item));
                            let r = ui.add_sized(
                                [list_w, 0.0],
                                egui::Button::selectable(on, text).truncate(),
                            );
                            if r.clicked() {
                                pick = Some(item.name.clone());
                            }
                        }
                    });
            });
            ui.separator();
            ui.vertical(|ui| {
                let Some(item) = items.iter().find(|i| Some(&i.name) == sel.as_ref()) else {
                    return;
                };
                ui.horizontal(|ui| {
                    if ui.button(tr("Restore")).clicked() {
                        acts.push(Act::Cmd(Command::RestoreTrashed(item.name.clone())));
                    }
                    if ui.button(tr("Delete for good")).clicked() {
                        acts.push(Act::Cmd(Command::DeleteTrashed(item.name.clone())));
                    }
                    ui.label(
                        RichText::new(
                            tr("Restores to “{}”").replace("{}", &rel_str(&item.back_to())),
                        )
                        .size(12.5)
                        .color(p.muted),
                    );
                });
                ui.add_space(6.0);
                let item = item.clone();
                self.trash_preview(ui, &item, vault, p, acts);
            });
        });
        if pick.is_some() {
            self.trash.sel = pick;
        }
    }

    /// What the item shows: a note as in the reading view, a file in its view, a folder as
    /// the list of its files. Nothing of it can be edited, and no tab shows it.
    fn trash_preview(
        &mut self,
        ui: &mut egui::Ui,
        item: &Trashed,
        vault: &Path,
        p: &Pal,
        acts: &mut Vec<Act>,
    ) {
        use notes_core::content::{Kind, kind};
        let rel = Path::new(TRASH).join(&item.name);
        let abs = vault.join(&rel);
        let size = self.font_size;
        if item.dir {
            egui::ScrollArea::vertical()
                .id_salt(("trash folder", &item.name))
                .auto_shrink(false)
                .show(ui, |ui| {
                    for f in &item.files {
                        ui.label(RichText::new(rel_str(f)).color(p.text));
                    }
                });
            return;
        }
        if notes_core::content::extension(&item.name) == "md" {
            return self.trash_document(ui, item, vault, p, acts);
        }
        match kind(&item.name) {
            Kind::Pdf | Kind::Audio => media::view(ui, &abs, p),
            // (a web page as its source too: no page of the trash is opened)
            Kind::Text(lang) => crate::files::text_view(ui, &abs, lang, size, p),
            Kind::Sheets => crate::files::book_view(ui, &abs, size, p),
            Kind::Document | Kind::Slides => self.trash_document(ui, item, vault, p, acts),
            Kind::Image => crate::files::image_view(ui, &abs, p),
            // (name, size and date only: no other program is handed a file of the trash)
            Kind::Other => {
                crate::files::other_view(ui, &abs, p, false);
            }
        }
    }

    /// A note or document of the trash as it reads. A link opens only a file that is in the
    /// vault (`Vault::trash_link`): from here nothing is made. A Markdown link is read from
    /// the folder the item came from (`Trashed::back_to`) and is a wiki link there, or
    /// nothing; only a web address is left to the browser.
    fn trash_document(
        &mut self,
        ui: &mut egui::Ui,
        item: &Trashed,
        vault: &Path,
        p: &Pal,
        acts: &mut Vec<Act>,
    ) {
        let rel = Path::new(TRASH).join(&item.name);
        let mut mine = vec![];
        self.document_view(ui, &rel, vault, p, &mut mine, Some(&item.back_to()));
        acts.extend(mine.into_iter().filter(|a| match a {
            Act::OpenLink(t) => self.core.vault.trash_link(t).is_some(),
            _ => true,
        }));
    }

    /// The question before something is removed from the trash for good: what, and that it
    /// cannot be undone. Cancel changes nothing.
    pub(crate) fn purge_ui(&mut self, ctx: &egui::Context) {
        let tr = crate::i18n::tr;
        let Some(cmd) = self.trash.confirm.clone() else {
            return;
        };
        let n = self.core.trash.len();
        let (title, text) = match &cmd {
            Command::DeleteTrashed(name) => (
                tr("Delete for good"),
                tr("“{}” is deleted for good. This cannot be undone.").replace("{}", name),
            ),
            _ if n == 0 => (tr("Empty trash"), tr("The trash is empty.").to_string()),
            _ if n == 1 => (
                tr("Empty trash"),
                tr("1 item in the trash is deleted for good. This cannot be undone.").to_string(),
            ),
            _ => (
                tr("Empty trash"),
                tr("{} items in the trash are deleted for good. This cannot be undone.")
                    .replace("{}", &n.to_string()),
            ),
        };
        let mut go = false;
        let mut cancel = false;
        let m = egui::Modal::new(Id::unique("purge")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.label(bold(RichText::new(title).size(17.0)));
            ui.add_space(8.0);
            ui.label(text);
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                go = ui
                    .add_enabled(
                        n > 0,
                        egui::Button::new(RichText::new(tr("Delete")).color(Color32::WHITE))
                            .fill(Color32::from_rgb(0xc0, 0x39, 0x2b)),
                    )
                    .clicked();
                cancel = ui.button(tr("Cancel")).clicked();
            });
        });
        if go || cancel || m.should_close() {
            self.trash.confirm = None;
        }
        if go {
            self.run_cmd(cmd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extras::review_tests::click_label;
    use notes_core::test_hooks::{TestDir, Work};

    const SIZE: Vec2 = Vec2::new(1000.0, 700.0);

    /// A vault with notes, two of them in the trash, and the app on it.
    fn trashed(name: &str) -> (TestDir, App) {
        let dir = TestDir::new(&format!("nv-trash-{name}"));
        for (f, t) in [
            ("A.md", "# Alpha heading\n\nhello"),
            ("Sub/B.md", "bee"),
            ("Keep.md", "keep"),
        ] {
            fs::create_dir_all(dir.join(f).parent().unwrap()).unwrap();
            fs::write(dir.join(f), t).unwrap();
        }
        let mut app = App::new();
        app.open_vault(dir.to_path_buf());
        *app.core.vault.watch_mut() = None;
        app.open("Keep.md".into(), false);
        app.run_cmd(Command::Trash("A.md".into()));
        app.run_cmd(Command::Trash("Sub/B.md".into()));
        (dir, app)
    }

    /// One frame of the whole window of `size`: what it gave.
    fn frame(
        app: &mut App,
        ctx: &egui::Context,
        size: Vec2,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        ctx.enable_accesskit();
        let input = egui::RawInput {
            focused: true,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        let mut frame = eframe::Frame::_new_kittest();
        let mut out = ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame));
        out.textures_delta.clear();
        out
    }

    /// The widgets of a frame that have a name, where they stand, and their roles.
    fn named(out: &egui::FullOutput) -> Vec<(String, Rect, egui::accesskit::Role)> {
        let nodes = out
            .platform_output
            .accesskit_update
            .as_ref()
            .map(|u| u.nodes.clone())
            .unwrap_or_default();
        nodes
            .iter()
            .filter_map(|(_, n)| {
                let b = n.bounds()?;
                let r = Rect::from_min_max(
                    egui::pos2(b.x0 as f32, b.y0 as f32),
                    egui::pos2(b.x1 as f32, b.y1 as f32),
                );
                Some((n.label().unwrap_or_default().to_string(), r, n.role()))
            })
            .collect()
    }

    /// The texts a frame painted.
    fn texts(out: &egui::FullOutput) -> Vec<String> {
        fn collect(shape: &egui::Shape, texts: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => texts.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, texts)),
                _ => {}
            }
        }
        let mut v = vec![];
        out.shapes.iter().for_each(|s| collect(&s.shape, &mut v));
        v
    }

    /// Click the text `label` the window paints (`click_label`).
    fn click(app: &mut App, ctx: &egui::Context, label: &str) -> bool {
        let mut frame = eframe::Frame::_new_kittest();
        click_label(ctx, label, |ui| eframe::App::ui(app, ui, &mut frame))
    }

    /// The trash is the last button of the ribbon, below all the others, in a tall window
    /// and a low one; a click on it opens the trash, which lists what is in it and shows the
    /// note selected as it reads, with no editor and in no tab of a file.
    #[test]
    fn the_ribbon_ends_with_the_trash_which_opens_its_view() {
        let (_dir, mut app) = trashed("ribbon");
        let ctx = egui::Context::default();
        let others = [
            "Open quick switcher",
            "Open graph view",
            "Create new canvas",
            "Open today's daily note",
            "Insert template",
            "Open command palette",
            "Create new base",
        ];
        let mut at = Pos2::ZERO;
        for size in [Vec2::new(1000.0, 420.0), SIZE] {
            frame(&mut app, &ctx, size, vec![]);
            let seen = named(&frame(&mut app, &ctx, size, vec![]));
            let y = |l: &str| {
                seen.iter()
                    .find(|(n, ..)| n == l)
                    .unwrap_or_else(|| panic!("no {l} in {seen:?}"))
                    .1
            };
            let trash = y("Open trash");
            assert!(
                others.iter().all(|o| y(o).bottom() <= trash.top()),
                "{size:?}"
            );
            assert!(trash.bottom() > size.y - 60.0, "{trash:?} in {size:?}");
            at = trash.center();
        }
        for pressed in [true, false] {
            let click = egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(
                &mut app,
                &ctx,
                SIZE,
                vec![egui::Event::PointerMoved(at), click],
            );
        }
        assert_eq!(app.tab(), Tab::Trash);
        frame(&mut app, &ctx, SIZE, vec![]);
        crate::loads::settle();
        let out = frame(&mut app, &ctx, SIZE, vec![]);
        let painted = texts(&out);
        for name in [
            "A.md\nRestores to “A.md” · ",
            "B.md\nRestores to “Sub/B.md” · ",
        ] {
            assert!(
                painted.iter().any(|t| t.starts_with(name)),
                "{name} in {painted:?}"
            );
        }
        assert!(painted.iter().any(|t| t == "Alpha heading"), "{painted:?}");
        // (nothing to type into, and no tab of a file)
        use egui::accesskit::Role;
        assert!(
            !named(&out)
                .iter()
                .any(|(_, _, r)| matches!(r, Role::TextInput | Role::MultilineTextInput)),
        );
        assert!(app.live_edit.is_none() && app.current().is_none());
        assert!(app.core.vault.note(Path::new(".trash/A.md")).is_none());
    }

    /// Delete for good and empty are asked first, naming what goes; cancel changes nothing.
    #[test]
    fn deleting_for_good_is_asked_first() {
        let (dir, mut app) = trashed("ask");
        let ctx = egui::Context::default();
        app.run_cmd(Command::Show {
            tab: Tab::Trash,
            new_tab: true,
        });
        frame(&mut app, &ctx, SIZE, vec![]);
        assert!(click(&mut app, &ctx, "Delete for good"));
        assert_eq!(
            app.trash.confirm,
            Some(Command::DeleteTrashed("A.md".into()))
        );
        // (a dialog is drawn from its second frame on)
        frame(&mut app, &ctx, SIZE, vec![]);
        let painted = texts(&frame(&mut app, &ctx, SIZE, vec![]));
        assert!(
            painted
                .iter()
                .any(|t| t == "“A.md” is deleted for good. This cannot be undone."),
            "{painted:?}"
        );
        assert!(click(&mut app, &ctx, "Cancel"));
        assert!(app.trash.confirm.is_none() && dir.join(".trash/A.md").exists());
        click(&mut app, &ctx, "Delete for good");
        assert!(click(&mut app, &ctx, "Delete"));
        assert!(!dir.join(".trash/A.md").exists() && dir.join(".trash/B.md").exists());

        // empty, from the view and from the palette: asked with the count
        assert!(click(&mut app, &ctx, "Empty trash"));
        // (a dialog is drawn from its second frame on)
        frame(&mut app, &ctx, SIZE, vec![]);
        let painted = texts(&frame(&mut app, &ctx, SIZE, vec![]));
        assert!(
            painted
                .iter()
                .any(|t| t == "1 item in the trash is deleted for good. This cannot be undone."),
            "{painted:?}"
        );
        click(&mut app, &ctx, "Cancel");
        assert!(dir.join(".trash/B.md").exists());
        let (_, _, act) = crate::commands()
            .into_iter()
            .find(|(n, ..)| *n == "Empty trash")
            .unwrap();
        app.apply(act, &ctx);
        assert_eq!(app.trash.confirm, Some(Command::EmptyTrash));
        frame(&mut app, &ctx, SIZE, vec![]);
        assert!(click(&mut app, &ctx, "Delete"));
        assert!(
            app.core.trash.is_empty() && fs::read_dir(dir.join(".trash")).unwrap().count() == 0
        );
        assert_eq!(fs::read_to_string(dir.join("Keep.md")).unwrap(), "keep");
    }

    /// Restore puts the note back into the vault's lists, where it came from, and says so;
    /// the palette opens the trash too.
    #[test]
    fn restore_puts_the_note_back() {
        let (dir, mut app) = trashed("restore");
        let ctx = egui::Context::default();
        let (_, _, open) = crate::commands()
            .into_iter()
            .find(|(n, ..)| *n == "Open trash")
            .unwrap();
        app.apply(open, &ctx);
        assert_eq!(app.tab(), Tab::Trash);
        frame(&mut app, &ctx, SIZE, vec![]);
        assert!(click(&mut app, &ctx, "B.md\nRestores to “Sub/B.md” · 3 B"));
        assert!(click(&mut app, &ctx, "Restore"));
        assert_eq!(fs::read_to_string(dir.join("Sub/B.md")).unwrap(), "bee");
        assert!(app.core.vault.note(Path::new("Sub/B.md")).is_some());
        let painted = texts(&frame(&mut app, &ctx, SIZE, vec![]));
        assert!(
            painted.iter().any(|t| t == "“B.md” is back as “Sub/B.md”."),
            "{painted:?}"
        );
        assert_eq!(app.core.trash.len(), 1);
    }

    /// A file of a kind without a view shows its name, size and date, and nothing hands it
    /// to another program, which could change it in the trash.
    #[test]
    fn a_file_without_a_view_is_not_handed_out() {
        let (dir, mut app) = trashed("other");
        fs::write(dir.join("old.doc"), "doc").unwrap();
        app.open_vault(dir.to_path_buf());
        *app.core.vault.watch_mut() = None;
        app.run_cmd(Command::Trash("old.doc".into()));
        app.run_cmd(Command::Show {
            tab: Tab::Trash,
            new_tab: true,
        });
        let ctx = egui::Context::default();
        frame(&mut app, &ctx, SIZE, vec![]);
        assert!(click(
            &mut app,
            &ctx,
            "old.doc\nRestores to “old.doc” · 3 B"
        ));
        frame(&mut app, &ctx, SIZE, vec![]);
        crate::loads::settle();
        let painted = texts(&frame(&mut app, &ctx, SIZE, vec![]));
        assert!(painted.iter().any(|t| t == "Size: 3 B"), "{painted:?}");
        assert!(
            !painted.iter().any(|t| t == "Open in default app"),
            "{painted:?}"
        );
    }

    /// A link in a note of the trash opens what it leads to where that is in the vault, and
    /// makes nothing: not the note it names, not one in the trash, not one for a heading.
    #[test]
    fn links_in_the_trash_make_nothing() {
        let (dir, mut app) = trashed("links");
        let text = "[[Missing]]\n\n[[#Alpha]]\n\n[[.trash/New]]\n\n[[Keep]]\n";
        fs::write(dir.join("L.md"), text).unwrap();
        app.open_vault(dir.to_path_buf());
        *app.core.vault.watch_mut() = None;
        app.run_cmd(Command::Trash("L.md".into()));
        app.run_cmd(Command::Show {
            tab: Tab::Trash,
            new_tab: true,
        });
        let ctx = egui::Context::default();
        frame(&mut app, &ctx, SIZE, vec![]);
        assert!(click(&mut app, &ctx, "L.md\nRestores to “L.md” · 50 B"));
        frame(&mut app, &ctx, SIZE, vec![]);
        crate::loads::settle();
        let painted = texts(&frame(&mut app, &ctx, SIZE, vec![]));
        for link in ["Missing", "Alpha", ".trash/New"] {
            assert!(click(&mut app, &ctx, link), "{link} in {painted:?}");
            assert_eq!(app.tab(), Tab::Trash, "{link}");
        }
        let made: Vec<_> = ["Missing.md", ".md", ".trash/New.md", ".trash/.md"]
            .into_iter()
            .filter(|f| dir.join(f).exists())
            .collect();
        assert!(made.is_empty(), "{made:?}");
        assert!(click(&mut app, &ctx, "Keep"));
        assert_eq!(app.tab(), Tab::Note("Keep.md".into()));
    }

    /// The trash shown in one pane lists what is deleted in another, also by a merge.
    #[test]
    fn the_trash_in_another_pane_lists_what_goes_there() {
        let (dir, mut app) = trashed("panes");
        fs::write(dir.join("M.md"), "merged").unwrap();
        fs::write(dir.join("T.md"), "target").unwrap();
        app.open_vault(dir.to_path_buf());
        *app.core.vault.watch_mut() = None;
        app.run_cmd(Command::Show {
            tab: Tab::Trash,
            new_tab: true,
        });
        app.split(false);
        app.open("Keep.md".into(), false);
        let ctx = egui::Context::default();
        let listed = |app: &mut App, name: &str| {
            frame(app, &ctx, SIZE, vec![]);
            let painted = texts(&frame(app, &ctx, SIZE, vec![]));
            painted
                .iter()
                .any(|t| t.starts_with(&format!("{name}\nRestores to")))
        };
        assert!(!listed(&mut app, "Keep.md"));
        app.run_cmd(Command::Trash("Keep.md".into()));
        assert!(listed(&mut app, "Keep.md"));
        app.open("M.md".into(), false);
        app.run_cmd(Command::MergeInto("T.md".into()));
        assert!(!dir.join("M.md").exists());
        assert!(listed(&mut app, "M.md"));
    }

    /// The window coming to the front reads the trash again, and is no click on its pane:
    /// the note beside it keeps the focus, its edit and its tab, also with stacked tabs.
    #[test]
    fn coming_to_the_front_leaves_the_focus_where_it_is() {
        let (_dir, mut app) = trashed("front");
        let ctx = egui::Context::default();
        app.run_cmd(Command::Show {
            tab: Tab::Trash,
            new_tab: true,
        });
        app.split(false);
        app.open("Keep.md".into(), false);
        app.core.ws.default_mode = Mode::Source;
        app.run_cmd(Command::SetMode(Mode::Source));
        for _ in 0..2 {
            frame(&mut app, &ctx, SIZE, vec![]);
        }
        let before = (app.focus, app.tab(), app.live_edit.is_some());
        assert_eq!(before.1, Tab::Note("Keep.md".into()));
        fs::write(_dir.join(".trash/New.md"), "new").unwrap();
        frame(&mut app, &ctx, SIZE, vec![egui::Event::WindowFocused(true)]);
        frame(&mut app, &ctx, SIZE, vec![]);
        assert_eq!((app.focus, app.tab(), app.live_edit.is_some()), before);
        assert!(app.core.trash.iter().any(|t| t.name == "New.md"));
        // stacked: the trash and the note in one pane, the note the active tab
        app.close_pane();
        app.run_cmd(Command::Show {
            tab: Tab::Trash,
            new_tab: true,
        });
        app.open("Keep.md".into(), true);
        app.apply(Act::ToggleStacked, &ctx);
        for _ in 0..2 {
            frame(&mut app, &ctx, SIZE, vec![]);
        }
        assert_eq!(app.tab(), Tab::Note("Keep.md".into()));
        frame(&mut app, &ctx, SIZE, vec![egui::Event::WindowFocused(true)]);
        frame(&mut app, &ctx, SIZE, vec![]);
        assert_eq!(app.tab(), Tab::Note("Keep.md".into()));
    }

    /// The question before a removal for good is a dialog (no web page is drawn over it),
    /// and it is not asked of another vault opened meanwhile.
    #[test]
    fn the_question_is_a_dialog_of_its_vault() {
        let (dir, mut app) = trashed("dialog");
        let ctx = egui::Context::default();
        let (_, _, empty) = crate::commands()
            .into_iter()
            .find(|(n, ..)| *n == "Empty trash")
            .unwrap();
        assert!(!app.dialog_open());
        app.apply(empty, &ctx);
        assert!(app.trash.confirm.is_some() && app.dialog_open());
        app.open_vault(dir.to_path_buf());
        assert!(app.trash.confirm.is_none() && !app.dialog_open());
    }

    /// A picture deleted for good is not shown for another of its name trashed later.
    #[test]
    fn a_name_used_again_shows_the_new_picture() {
        let (dir, mut app) = trashed("picture");
        let ctx = egui::Context::default();
        crate::svg::install(&ctx);
        let png = |w: u32| {
            let mut out = vec![];
            image::RgbaImage::new(w, 1)
                .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
                .unwrap();
            out
        };
        // frames until the picture's size is shown, at most a few seconds
        let shown = |app: &mut App, want: &str| {
            for _ in 0..400 {
                if texts(&frame(app, &ctx, SIZE, vec![]))
                    .iter()
                    .any(|t| t == want)
                {
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            false
        };
        fs::write(dir.join("image.png"), png(2)).unwrap();
        app.open_vault(dir.to_path_buf());
        *app.core.vault.watch_mut() = None;
        app.run_cmd(Command::Trash("image.png".into()));
        app.run_cmd(Command::Show {
            tab: Tab::Trash,
            new_tab: true,
        });
        app.trash.sel = Some("image.png".into());
        assert!(shown(&mut app, "2 × 1"));
        app.run_cmd(Command::DeleteTrashed("image.png".into()));
        frame(&mut app, &ctx, SIZE, vec![]);
        fs::write(dir.join("image.png"), png(3)).unwrap();
        app.open_vault(dir.to_path_buf());
        *app.core.vault.watch_mut() = None;
        app.run_cmd(Command::Trash("image.png".into()));
        app.run_cmd(Command::Show {
            tab: Tab::Trash,
            new_tab: true,
        });
        app.trash.sel = Some("image.png".into());
        assert!(shown(&mut app, "3 × 1"));
    }

    /// A Markdown link of a note in the trash is read from the folder the note came from,
    /// and followed as a wiki link there: to a file of the vault, else nowhere (no address
    /// for the system); a web address still goes to the browser.
    #[test]
    fn markdown_links_in_the_trash_are_read_from_where_the_note_was() {
        let (dir, mut app) = trashed("mdlinks");
        let text = "[Keep](Keep.md)\n\n[Missing](Missing.md)\n\n[Near](Near.md)\n\n[Here](./Keep.md)\n\n[Web](https://example.org/x)\n";
        fs::create_dir_all(dir.join("Sub")).unwrap();
        fs::write(dir.join("Sub/L.md"), text).unwrap();
        fs::write(dir.join("Sub/Near.md"), "near").unwrap();
        fs::write(dir.join("Near.md"), "top").unwrap();
        fs::write(dir.join("T.md"), "[Keep](Keep.md)\n").unwrap();
        app.open_vault(dir.to_path_buf());
        *app.core.vault.watch_mut() = None;
        app.run_cmd(Command::Trash("Sub/L.md".into()));
        app.run_cmd(Command::Trash("T.md".into()));
        let ctx = egui::Context::default();
        let show = |app: &mut App, name: &str| {
            app.run_cmd(Command::Show {
                tab: Tab::Trash,
                new_tab: false,
            });
            app.trash.sel = Some(name.into());
            frame(app, &ctx, SIZE, vec![]);
            crate::loads::settle();
            frame(app, &ctx, SIZE, vec![]);
        };
        // a click on the text `label`: what the frame asked of the system
        let press = |app: &mut App, label: &str| {
            let out = frame(app, &ctx, SIZE, vec![]);
            let at = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("no {label} in {:?}", texts(&out)));
            frame(app, &ctx, SIZE, vec![egui::Event::PointerMoved(at)]);
            let mut urls = vec![];
            for pressed in [true, false] {
                let click = egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                };
                let out = frame(app, &ctx, SIZE, vec![click]);
                urls.extend(
                    out.platform_output
                        .commands
                        .into_iter()
                        .filter_map(|c| match c {
                            egui::OutputCommand::OpenUrl(u) => Some(u.url),
                            _ => None,
                        }),
                );
            }
            urls
        };
        show(&mut app, "L.md");
        assert_eq!(press(&mut app, "Missing"), Vec::<String>::new());
        assert_eq!(app.tab(), Tab::Trash);
        assert!(!dir.join("Missing.md").exists() && !dir.join("Sub/Missing.md").exists());
        assert_eq!(press(&mut app, "Web"), ["https://example.org/x"]);
        assert_eq!(app.tab(), Tab::Trash);
        assert!(press(&mut app, "Near").is_empty());
        assert_eq!(app.tab(), Tab::Note("Sub/Near.md".into()));
        // (from Sub: ./Keep.md is no file there)
        show(&mut app, "L.md");
        assert!(press(&mut app, "Here").is_empty());
        assert_eq!(app.tab(), Tab::Trash);
        show(&mut app, "T.md");
        assert!(press(&mut app, "Keep").is_empty());
        assert_eq!(app.tab(), Tab::Note("Keep.md".into()));
    }

    /// The trash view reads nothing from the disk while it is only drawn.
    #[test]
    fn the_view_reads_nothing_at_rest() {
        let (_dir, mut app) = trashed("rest");
        let ctx = egui::Context::default();
        app.run_cmd(Command::Show {
            tab: Tab::Trash,
            new_tab: true,
        });
        for _ in 0..2 {
            frame(&mut app, &ctx, SIZE, vec![]);
        }
        crate::loads::settle();
        for _ in 0..2 {
            frame(&mut app, &ctx, SIZE, vec![]);
        }
        let before = Work::now();
        for _ in 0..3 {
            frame(&mut app, &ctx, SIZE, vec![]);
        }
        let work = before.since();
        assert_eq!((work.reads, work.stats, work.writes), (0, 0, 0));
    }
}
