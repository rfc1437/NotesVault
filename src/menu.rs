//! The application menu bar: native on macOS (muda), a menu button in the window elsewhere.
//! Both are built from the same list; picking an item queues its id for `App::menu_command`.
use eframe::egui;
use std::cell::RefCell;
use std::sync::{Arc, Mutex};

/// System-provided entries (macOS only; skipped in the in-window menu).
#[derive(Clone, Copy)]
pub enum Os {
    About,
    Services,
    Hide,
    HideOthers,
    ShowAll,
    Quit,
    Minimize,
    Zoom,
    Fullscreen,
    Front,
}

pub enum M {
    /// id, label, shortcut ("CmdOrCtrl+Shift+F" style, "" for none)
    I(&'static str, &'static str, &'static str),
    /// an item with a check mark: id, label, shortcut (the state is kept in step by `sync`)
    Check(&'static str, &'static str, &'static str),
    /// a submenu
    Sub(&'static str, Vec<M>),
    /// recently opened files (filled at run time)
    Recent,
    /// the system's share services (filled at start-up)
    Share,
    Sep,
    Os(#[cfg_attr(not(target_os = "macos"), allow(dead_code))] Os),
}
use M::*;

pub type Queue = Arc<Mutex<Vec<String>>>;

/// The menus of the original app, entry by entry.
pub fn menus() -> Vec<(&'static str, Vec<M>)> {
    vec![
        (
            "Notes Vault",
            vec![
                Os(Os::About),
                Sep,
                I("settings", "Preferences…", "CmdOrCtrl+,"),
                Sep,
                Os(Os::Services),
                Sep,
                Os(Os::Hide),
                Os(Os::HideOthers),
                Os(Os::ShowAll),
                Sep,
                Os(Os::Quit),
            ],
        ),
        (
            "File",
            vec![
                I("new_note", "New Note", "CmdOrCtrl+N"),
                I(
                    "new_note_right",
                    "New Note to the Right",
                    "CmdOrCtrl+Shift+N",
                ),
                I("new_tab", "New Tab", "CmdOrCtrl+T"),
                I("new_window", "New Window", ""),
                Sep,
                I("switcher", "Open Quickly…", "CmdOrCtrl+O"),
                I("open_file", "Open File…", ""),
                Sep,
                I("manage_vaults", "Open Vault…", ""),
                Sub("Open Recent", vec![Recent]),
                Sep,
                I("close_tab", "Close Tab", "CmdOrCtrl+W"),
                I("close_window", "Close Window", "CmdOrCtrl+Shift+W"),
                Sep,
                Sub("Share", vec![Share]),
                I("export_pdf", "Export To PDF…", ""),
            ],
        ),
        (
            "Edit",
            vec![
                I("undo", "Undo", "CmdOrCtrl+Z"),
                I("redo", "Redo", "CmdOrCtrl+Shift+Z"),
                Sep,
                I("cut", "Cut", "CmdOrCtrl+X"),
                I("copy", "Copy", "CmdOrCtrl+C"),
                I("paste", "Paste", "CmdOrCtrl+V"),
                I("paste_plain", "Paste and Match Style", "CmdOrCtrl+Shift+V"),
                I("delete_sel", "Delete", ""),
                I("select_all", "Select All", "CmdOrCtrl+A"),
                Sep,
                I("find", "Find", "CmdOrCtrl+F"),
                I("replace", "Replace", "CmdOrCtrl+Alt+F"),
                Sep,
                Sub(
                    "Substitutions",
                    vec![
                        I("show_subst", "Show Substitutions", ""),
                        Sep,
                        Check("smart_quotes", "Smart Quotes", ""),
                        Check("smart_dashes", "Smart Dashes", ""),
                        Check("text_replace", "Text Replacement", ""),
                    ],
                ),
                Sub(
                    "Speech",
                    vec![
                        I("speak", "Start Speaking", ""),
                        I("stop_speak", "Stop Speaking", ""),
                    ],
                ),
            ],
        ),
        (
            "Insert",
            vec![
                I("ins_wikilink", "Link", ""),
                I("ins_link", "Markdown Link", "CmdOrCtrl+K"),
                I("ins_callout", "Callout", ""),
                I("quote", "Quote", ""),
                Sep,
                I("ins_code", "Code Block", ""),
                I("ins_math", "Math Block", ""),
                I("ins_table", "Table", ""),
                I("ins_footnote", "Footnote", ""),
                Sep,
                I("bullet", "Bullet List", ""),
                I("number", "Numbered List", ""),
                I("task", "Task List", "CmdOrCtrl+L"),
                Sep,
                I("ins_attachment", "Insert Attachment…", ""),
                Sep,
                Sub(
                    "Folding",
                    vec![
                        I("fold_all", "Fold All", ""),
                        I("unfold_all", "Unfold All", ""),
                        Sep,
                        I("fold_more", "Fold More", ""),
                        I("fold_less", "Fold Less", ""),
                    ],
                ),
            ],
        ),
        (
            "Format",
            vec![
                I("h1", "Heading 1", ""),
                I("h2", "Heading 2", ""),
                I("h3", "Heading 3", ""),
                I("h4", "Heading 4", ""),
                I("h5", "Heading 5", ""),
                I("h6", "Heading 6", ""),
                I("h0", "Body", ""),
                Sep,
                I("bold", "Bold", "CmdOrCtrl+B"),
                I("italic", "Italics", "CmdOrCtrl+I"),
                I("code", "Code", ""),
                I("highlight", "Highlight", ""),
                Sep,
                I("strike", "Strikethrough", ""),
                I("math", "Math", ""),
                I("comment", "Comment", "CmdOrCtrl+/"),
            ],
        ),
        (
            "View",
            vec![
                Check("reading", "Reading View", "CmdOrCtrl+E"),
                Check("live_source", "Source Mode", ""),
                Sep,
                Check("left", "Left Sidebar", ""),
                Check("right", "Right Sidebar", ""),
                Sep,
                Check("ribbon", "Ribbon", ""),
                Sep,
                I("split_right", "Split Right", ""),
                I("split_down", "Split Down", ""),
                Sep,
                I("back", "Navigate Back", "CmdOrCtrl+Alt+Left"),
                I("forward", "Navigate Forward", "CmdOrCtrl+Alt+Right"),
                Sep,
                I("zoom_reset", "Actual Size", "CmdOrCtrl+0"),
                I("zoom_in", "Zoom In", "CmdOrCtrl+="),
                I("zoom_out", "Zoom Out", "CmdOrCtrl+-"),
                Sep,
                I("reload", "Force Reload", ""),
                I("devtools", "Toggle Developer Tools", "CmdOrCtrl+Alt+I"),
                Sep,
                Os(Os::Fullscreen),
            ],
        ),
        (
            "Window",
            vec![
                Os(Os::Minimize),
                Os(Os::Zoom),
                Sep,
                I("pop_out", "Move To New Window", ""),
                Sep,
                Check("on_top", "Always on Top", ""),
                Os(Os::Front),
            ],
        ),
        (
            "Help",
            vec![
                I("help", "Open Help", ""),
                I("docs", "Online Documentation", ""),
                I("release_notes", "Release Notes", ""),
                Sep,
                I("homepage", "Homepage", ""),
                I("community", "Community", ""),
                Sep,
                I("debug_info", "Show Debug Info", ""),
                I("sandbox", "Open Sandbox Vault", ""),
            ],
        ),
    ]
}

thread_local! {
    /// (id, label) of recently opened files
    static RECENT: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
    #[cfg(target_os = "macos")]
    static RECENT_MENU: RefCell<Option<muda::Submenu>> = const { RefCell::new(None) };
    /// check-mark items with the (checked, enabled) state last shown
    #[cfg(target_os = "macos")]
    static CHECKS: RefCell<Vec<Check>> = const { RefCell::new(Vec::new()) };
}

/// A check-mark item of the menu: its id, the item, and the (checked, enabled) state last shown.
#[cfg(target_os = "macos")]
type Check = (&'static str, muda::CheckMenuItem, (bool, bool));

/// Show the app's current state in the check-mark items: (id, checked, enabled).
/// Called every frame; only changed items are touched.
pub fn sync(states: &[(&str, bool, bool)]) {
    #[cfg(target_os = "macos")]
    CHECKS.with(|c| {
        for (id, item, shown) in c.borrow_mut().iter_mut() {
            if let Some(&(_, on, en)) = states.iter().find(|s| s.0 == *id)
                && *shown != (on, en)
            {
                item.set_checked(on);
                item.set_enabled(en);
                *shown = (on, en);
            }
        }
    });
    #[cfg(not(target_os = "macos"))]
    let _ = states;
}

/// Fill File ▸ Open Recent: (id, label) pairs, newest first.
pub fn set_recent(items: Vec<(String, String)>) {
    #[cfg(target_os = "macos")]
    RECENT_MENU.with(|m| {
        if let Some(sub) = &*m.borrow() {
            while sub.remove_at(0).is_some() {}
            fill_recent(sub, &items);
        }
    });
    RECENT.with(|r| *r.borrow_mut() = items);
}

#[cfg(target_os = "macos")]
fn fill_recent(sub: &muda::Submenu, items: &[(String, String)]) {
    use muda::{MenuItem, PredefinedMenuItem};
    for (id, label) in items {
        let _ = sub.append(&MenuItem::with_id(id.as_str(), label, true, None));
    }
    if !items.is_empty() {
        let _ = sub.append(&PredefinedMenuItem::separator());
    }
    let _ = sub.append(&MenuItem::with_id(
        "clear_recent",
        crate::i18n::tr("Clear Recent"),
        !items.is_empty(),
        None,
    ));
}

/// Install the native menu bar and return the queue its clicks land in.
/// `checked` gives the start state of check-mark items.
#[cfg(target_os = "macos")]
pub fn install(ctx: egui::Context, checked: &dyn Fn(&str) -> bool) -> Queue {
    use muda::{
        CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu,
        accelerator::Accelerator,
    };
    fn fill(sub: &Submenu, items: Vec<M>, checked: &dyn Fn(&str) -> bool) {
        for m in items {
            let _ = match m {
                I(id, label, acc) => {
                    let acc: Option<Accelerator> = if acc.is_empty() {
                        None
                    } else {
                        acc.parse().ok()
                    };
                    sub.append(&MenuItem::with_id(id, crate::i18n::tr(label), true, acc))
                }
                Check(id, label, acc) => {
                    let acc: Option<Accelerator> = if acc.is_empty() {
                        None
                    } else {
                        acc.parse().ok()
                    };
                    let item =
                        CheckMenuItem::with_id(id, crate::i18n::tr(label), true, checked(id), acc);
                    CHECKS.with(|c| c.borrow_mut().push((id, item.clone(), (checked(id), true))));
                    sub.append(&item)
                }
                Sub(title, items) => {
                    let s = Submenu::new(crate::i18n::tr(title), true);
                    fill(&s, items, checked);
                    sub.append(&s)
                }
                Recent => {
                    RECENT.with(|r| fill_recent(sub, &r.borrow()));
                    RECENT_MENU.with(|m| *m.borrow_mut() = Some(sub.clone()));
                    Ok(())
                }
                Share => {
                    let names = crate::sys::share_services();
                    for (i, n) in names.iter().enumerate() {
                        let _ = sub.append(&MenuItem::with_id(format!("share:{i}"), n, true, None));
                    }
                    if !names.is_empty() {
                        let _ = sub.append(&PredefinedMenuItem::separator());
                    }
                    sub.append(&MenuItem::with_id(
                        "copy_uri",
                        crate::i18n::tr("Copy NotesVault URL"),
                        true,
                        None,
                    ))
                }
                Sep => sub.append(&PredefinedMenuItem::separator()),
                Os(o) => sub.append(&match o {
                    Os::About => PredefinedMenuItem::about(Some("About Notes Vault"), None),
                    Os::Services => PredefinedMenuItem::services(None),
                    Os::Hide => PredefinedMenuItem::hide(Some("Hide Notes Vault")),
                    Os::HideOthers => PredefinedMenuItem::hide_others(None),
                    Os::ShowAll => PredefinedMenuItem::show_all(None),
                    Os::Quit => PredefinedMenuItem::quit(Some("Quit Notes Vault")),
                    Os::Minimize => PredefinedMenuItem::minimize(None),
                    Os::Zoom => PredefinedMenuItem::maximize(Some("Zoom")),
                    Os::Fullscreen => PredefinedMenuItem::fullscreen(Some("Toggle Full Screen")),
                    Os::Front => PredefinedMenuItem::bring_all_to_front(None),
                }),
            };
        }
    }
    let queue: Queue = Arc::default();
    let bar = Menu::new();
    for (title, items) in menus() {
        let sub = Submenu::new(crate::i18n::tr(title), true);
        fill(&sub, items, checked);
        let _ = bar.append(&sub);
    }
    bar.init_for_nsapp();
    // the menu must live as long as the app
    std::mem::forget(bar);
    let q = queue.clone();
    MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
        q.lock().unwrap().push(e.id.0.clone());
        ctx.request_repaint();
    }));
    queue
}

/// "CmdOrCtrl+Shift+F" -> "Ctrl+Shift+F" for the in-window menu.
fn shortcut_text(acc: &str) -> String {
    acc.replace("CmdOrCtrl", "Ctrl")
}

fn egui_items(ui: &mut egui::Ui, items: Vec<M>, queue: &Queue, checked: &dyn Fn(&str) -> bool) {
    let push = |ui: &mut egui::Ui, id: &str| {
        queue.lock().unwrap().push(id.to_string());
        ui.close();
    };
    for m in items {
        match m {
            I(id, label, acc) => {
                if ui
                    .add(
                        egui::Button::new(crate::i18n::tr(label)).shortcut_text(shortcut_text(acc)),
                    )
                    .clicked()
                {
                    push(ui, id);
                }
            }
            Check(id, label, acc) => {
                if ui
                    .add(
                        egui::Button::selectable(checked(id), crate::i18n::tr(label))
                            .shortcut_text(shortcut_text(acc)),
                    )
                    .clicked()
                {
                    push(ui, id);
                }
            }
            Sub(title, items) => {
                ui.menu_button(crate::i18n::tr(title), |ui| {
                    egui_items(ui, items, queue, checked)
                });
            }
            Recent => {
                let items = RECENT.with(|r| r.borrow().clone());
                for (id, label) in &items {
                    if ui.button(label).clicked() {
                        push(ui, id);
                    }
                }
                if ui
                    .add_enabled(
                        !items.is_empty(),
                        egui::Button::new(crate::i18n::tr("Clear Recent")),
                    )
                    .clicked()
                {
                    push(ui, "clear_recent");
                }
            }
            Share => {
                if ui.button(crate::i18n::tr("Copy NotesVault URL")).clicked() {
                    push(ui, "copy_uri");
                }
            }
            Sep => {
                ui.separator();
            }
            Os(_) => {}
        }
    }
}

/// The same menus as a button inside the window (Windows / Linux).
pub fn egui_menu(ui: &mut egui::Ui, queue: &Queue, checked: &dyn Fn(&str) -> bool) {
    let (r, resp) = ui.allocate_exact_size(egui::Vec2::splat(28.0), egui::Sense::click());
    crate::icons::draw(ui.painter(), r, "outline", ui.visuals().text_color());
    let hovered = resp.hovered();
    let open = egui::Popup::menu(&resp).show(|ui| {
        for (title, items) in menus().into_iter().skip(1) {
            ui.menu_button(crate::i18n::tr(title), |ui| {
                egui_items(ui, items, queue, checked)
            });
        }
        ui.separator();
        if ui.button(crate::i18n::tr("Preferences…")).clicked() {
            queue.lock().unwrap().push("settings".into());
            ui.close();
        }
        if ui.button(crate::i18n::tr("Quit")).clicked() {
            queue.lock().unwrap().push("quit".into());
            ui.close();
        }
    });
    // clicking here must not cost the editor its focus and selection
    crate::complete::set_app_menu(hovered || open.is_some());
}

/// The menu shortcuts as (id, modifiers, key), the ones with more modifiers first. Off macOS
/// nothing else handles them. Left out: what the text editor and egui do themselves.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn shortcuts() -> Vec<(&'static str, egui::Modifiers, egui::Key)> {
    fn walk(items: Vec<M>, out: &mut Vec<(&'static str, egui::Modifiers, egui::Key)>) {
        for m in items {
            match m {
                I(id, _, acc) | Check(id, _, acc)
                    if !acc.is_empty()
                        && ![
                            "undo",
                            "redo",
                            "cut",
                            "copy",
                            "paste",
                            "select_all",
                            "zoom_reset",
                            "zoom_in",
                            "zoom_out",
                        ]
                        .contains(&id) =>
                {
                    let mut mods = egui::Modifiers::NONE;
                    let mut key = None;
                    for part in acc.split('+') {
                        match part {
                            "CmdOrCtrl" => mods |= egui::Modifiers::COMMAND,
                            "Shift" => mods |= egui::Modifiers::SHIFT,
                            "Alt" => mods |= egui::Modifiers::ALT,
                            k => key = egui::Key::from_name(k),
                        }
                    }
                    out.extend(key.map(|k| (id, mods, k)));
                }
                Sub(_, s) => walk(s, out),
                _ => {}
            }
        }
    }
    let mut out = vec![];
    for (_, items) in menus() {
        walk(items, &mut out);
    }
    out.sort_by_key(|(_, m, _)| !(m.shift as u8 + m.alt as u8));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Every shortcut must be one the menu library understands.
    #[test]
    fn shortcuts_parse() {
        fn walk(items: &[M], out: &mut Vec<&'static str>) {
            for m in items {
                match m {
                    I(_, _, a) | Check(_, _, a) if !a.is_empty() => out.push(a),
                    Sub(_, s) => walk(s, out),
                    _ => {}
                }
            }
        }
        let mut accs = vec![];
        for (_, items) in menus() {
            walk(&items, &mut accs);
        }
        #[cfg(target_os = "macos")]
        for a in &accs {
            assert!(a.parse::<muda::accelerator::Accelerator>().is_ok(), "{a}");
        }
        assert!(accs.contains(&"CmdOrCtrl+/"));
        // ... and one the in-window menu understands (9 are left to the editor and egui)
        let s = shortcuts();
        assert_eq!(s.len(), accs.len() - 9);
        assert!(s.contains(&("bold", egui::Modifiers::COMMAND, egui::Key::B)));
        assert!(s.contains(&("comment", egui::Modifiers::COMMAND, egui::Key::Slash)));
    }
}
