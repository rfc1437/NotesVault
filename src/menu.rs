//! The application menu bar: native on macOS (muda), a menu button in the window elsewhere.
//! Both are built from the same list; picking an item queues its id for `App::menu_command`.
use eframe::egui;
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
    CloseWindow,
    Minimize,
    Zoom,
    Fullscreen,
    Front,
}

pub enum M {
    /// id, label, shortcut ("CmdOrCtrl+Shift+F" style, "" for none)
    I(&'static str, &'static str, &'static str),
    Sep,
    Os(Os),
}
use M::*;

pub type Queue = Arc<Mutex<Vec<String>>>;

pub fn menus() -> Vec<(&'static str, Vec<M>)> {
    vec![
        (
            "Notes Vault",
            vec![Os(Os::About), Sep, I("settings", "Settings…", "CmdOrCtrl+,"), Sep, Os(Os::Services), Sep, Os(Os::Hide), Os(Os::HideOthers), Os(Os::ShowAll), Sep, Os(Os::Quit)],
        ),
        (
            "File",
            vec![
                I("new_tab", "New tab", "CmdOrCtrl+T"),
                I("new_note", "New note", "CmdOrCtrl+N"),
                I("new_canvas", "New canvas", ""),
                I("new_folder", "New folder", ""),
                I("new_base", "New base", ""),
                I("unique_note", "New unique note", ""),
                I("random_note", "Open random note", ""),
                I("daily", "Open today's daily note", ""),
                Sep,
                I("switcher", "Quick switcher…", "CmdOrCtrl+O"),
                I("open_vault", "Open vault…", "CmdOrCtrl+Shift+O"),
                I("manage_vaults", "Manage vaults…", ""),
                Sep,
                I("bookmark", "Bookmark current file", ""),
                I("copy_uri", "Copy NotesVault URL", ""),
                I("merge", "Merge with another file…", ""),
                I("extract", "Extract selection to new note", ""),
                I("recovery", "File recovery…", ""),
                I("rename", "Rename file", ""),
                I("delete", "Delete file", ""),
                Sep,
                I("close_tab", "Close tab", "CmdOrCtrl+W"),
                Os(Os::CloseWindow),
                I("quit", "Quit", "CmdOrCtrl+Q"),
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
                I("select_all", "Select all", "CmdOrCtrl+A"),
                Sep,
                I("find", "Find…", "CmdOrCtrl+F"),
                I("replace", "Find and replace…", "CmdOrCtrl+Alt+F"),
                I("search", "Search in all files", "CmdOrCtrl+Shift+F"),
                I("palette", "Command palette…", "CmdOrCtrl+P"),
            ],
        ),
        (
            "Insert",
            vec![
                I("ins_wikilink", "Internal link", ""),
                I("ins_link", "Markdown link", "CmdOrCtrl+K"),
                I("ins_attachment", "Attachment…", ""),
                I("ins_template", "Template…", ""),
                I("ins_base", "Base", ""),
                Sep,
                I("ins_table", "Table", ""),
                I("ins_callout", "Callout", ""),
                I("ins_code", "Code block", ""),
                I("ins_hr", "Horizontal rule", ""),
                I("ins_task", "Task", ""),
                Sep,
                I("ins_date", "Current date", ""),
                I("ins_time", "Current time", ""),
            ],
        ),
        (
            "Format",
            vec![
                I("bold", "Bold", "CmdOrCtrl+B"),
                I("italic", "Italic", "CmdOrCtrl+I"),
                I("strike", "Strikethrough", ""),
                I("highlight", "Highlight", ""),
                I("code", "Code", ""),
                Sep,
                I("h1", "Heading 1", ""),
                I("h2", "Heading 2", ""),
                I("h3", "Heading 3", ""),
                I("h4", "Heading 4", ""),
                I("h5", "Heading 5", ""),
                I("h6", "Heading 6", ""),
                I("h0", "Body text", ""),
                Sep,
                I("bullet", "Bulleted list", ""),
                I("number", "Numbered list", ""),
                I("task", "Toggle checkbox", "CmdOrCtrl+L"),
                I("quote", "Blockquote", ""),
                Sep,
                I("clear", "Clear formatting", ""),
            ],
        ),
        (
            "View",
            vec![
                I("reading", "Toggle reading view", "CmdOrCtrl+E"),
                I("live_source", "Toggle Live Preview / Source mode", ""),
                Sep,
                I("left", "Toggle left sidebar", ""),
                I("right", "Toggle right sidebar", ""),
                I("graph", "Open graph view", "CmdOrCtrl+G"),
                I("slides", "Start presentation", ""),
                Sep,
                I("fold_all", "Fold all", ""),
                I("unfold_all", "Unfold all", ""),
                Sep,
                I("save_ws", "Save layout…", ""),
                I("load_ws", "Load layout…", ""),
                Sep,
                I("back", "Navigate back", "CmdOrCtrl+Alt+Left"),
                I("forward", "Navigate forward", "CmdOrCtrl+Alt+Right"),
                Sep,
                I("zoom_in", "Zoom in", "CmdOrCtrl+="),
                I("zoom_out", "Zoom out", "CmdOrCtrl+-"),
                I("zoom_reset", "Actual size", "CmdOrCtrl+0"),
                Sep,
                I("theme", "Toggle light / dark mode", ""),
                Os(Os::Fullscreen),
            ],
        ),
        (
            "Window",
            vec![Os(Os::Minimize), Os(Os::Zoom), Sep, I("next_tab", "Next tab", "Ctrl+Tab"), I("prev_tab", "Previous tab", "Ctrl+Shift+Tab"), Sep, Os(Os::Front)],
        ),
        ("Help", vec![I("help", "Keyboard shortcuts", ""), I("welcome", "Open welcome note", "")]),
    ]
}

/// Install the native menu bar and return the queue its clicks land in.
#[cfg(target_os = "macos")]
pub fn install(ctx: egui::Context) -> Queue {
    use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu, accelerator::Accelerator};
    let queue: Queue = Arc::default();
    let bar = Menu::new();
    for (title, items) in menus() {
        let sub = Submenu::new(crate::i18n::tr(title), true);
        for m in items {
            let _ = match m {
                I(id, label, acc) => {
                    let acc: Option<Accelerator> = if acc.is_empty() { None } else { acc.parse().ok() };
                    sub.append(&MenuItem::with_id(id, crate::i18n::tr(label), true, acc))
                }
                Sep => sub.append(&PredefinedMenuItem::separator()),
                Os(o) => sub.append(&match o {
                    Os::About => PredefinedMenuItem::about(Some("About Notes Vault"), None),
                    Os::Services => PredefinedMenuItem::services(None),
                    Os::Hide => PredefinedMenuItem::hide(None),
                    Os::HideOthers => PredefinedMenuItem::hide_others(None),
                    Os::ShowAll => PredefinedMenuItem::show_all(None),
                    Os::Quit => PredefinedMenuItem::quit(None),
                    Os::CloseWindow => PredefinedMenuItem::close_window(None),
                    Os::Minimize => PredefinedMenuItem::minimize(None),
                    Os::Zoom => PredefinedMenuItem::maximize(Some("Zoom")),
                    Os::Fullscreen => PredefinedMenuItem::fullscreen(None),
                    Os::Front => PredefinedMenuItem::bring_all_to_front(None),
                }),
            };
        }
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

/// The same menus as a button inside the window (Windows / Linux).
pub fn egui_menu(ui: &mut egui::Ui, queue: &Queue) {
    let (r, resp) = ui.allocate_exact_size(egui::Vec2::splat(28.0), egui::Sense::click());
    crate::icons::draw(ui.painter(), r, "outline", ui.visuals().text_color());
    egui::Popup::menu(&resp).show(|ui| {
        for (title, items) in menus().into_iter().skip(1) {
            ui.menu_button(crate::i18n::tr(title), |ui| {
                for m in items {
                    match m {
                        I(id, label, acc) => {
                            if ui.add(egui::Button::new(crate::i18n::tr(label)).shortcut_text(shortcut_text(acc))).clicked() {
                                queue.lock().unwrap().push(id.to_string());
                                ui.close();
                            }
                        }
                        Sep => {
                            ui.separator();
                        }
                        Os(_) => {}
                    }
                }
            });
        }
        ui.separator();
        if ui.button(crate::i18n::tr("Settings…")).clicked() {
            queue.lock().unwrap().push("settings".into());
            ui.close();
        }
    });
}
