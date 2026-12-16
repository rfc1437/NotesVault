//! Known vaults: the quick switcher under the file list and the "manage vaults" screen.
use super::*;
use notes_core::paths::vault_name;

/// What is typed in the preferences of one vault (`App::vault_prefs_ui`).
pub(crate) struct VaultPrefsForm {
    /// the vault, as it is listed
    pub(crate) vault: PathBuf,
    template: String,
    attach: String,
    unique: String,
    /// the host of its remote as it was read when the panel was opened: of a vault that
    /// is not open (the open one's is asked of what is known of its repository)
    host: Option<String>,
    user: String,
    /// the password or token, as typed: let go of once it is sent on or the panel is left
    secret: String,
    /// which opening of the panel this is: its password field is another one each time
    opening: u64,
}

/// The name egui knows the password field of the vault preferences by, at their opening `n`.
fn own_secret_field(n: u64) -> Id {
    Id::unique(("vault prefs secret", n))
}

impl App {
    /// The preferences of the listed vault `vault` are shown (none: of the open one).
    pub(crate) fn ask_vault_prefs(&mut self, vault: Option<PathBuf>) {
        use notes_core::settings::VaultFolder::{Attachment, Template, Unique};
        let Some(vault) = vault.or_else(|| self.core.vault.root.clone()) else {
            return;
        };
        let open = self.core.vault.root.as_ref() == Some(&vault);
        let [template, attach, unique] =
            [Template, Attachment, Unique].map(|which| self.core.vault_folder(&vault, which));
        let host = if open {
            None
        } else {
            self.core.vault_remote_host(&vault)
        };
        self.vault_prefs_opened += 1;
        self.vault_prefs = Some(VaultPrefsForm {
            vault,
            template,
            attach,
            unique,
            host,
            user: String::new(),
            secret: String::new(),
            opening: self.vault_prefs_opened,
        });
    }

    /// For a picture: the preferences of the listed vault `vault`, which is not the open
    /// one, as they are with a remote at `host` and a sign-in of its own kept for it. No
    /// folder is read and nothing is kept for it.
    pub(crate) fn shot_vault_prefs(&mut self, vault: PathBuf, host: &str) {
        self.core
            .stored
            .vault_prefs
            .entry(vault.clone())
            .or_default()
            .set_signin(Some(host.to_string()));
        self.ask_vault_prefs(Some(vault));
        if let Some(form) = &mut self.vault_prefs {
            form.host = Some(host.to_string());
        }
    }

    /// The preferences of one vault: its folders for templates, attachments and unique
    /// notes, and the sign-in it has of its own at its git remote. The folders are set
    /// when the panel is closed; a sign-in is kept or forgotten at once.
    pub(crate) fn vault_prefs_ui(&mut self, ctx: &egui::Context, p: &Pal, acts: &mut Vec<Act>) {
        use notes_core::settings::VaultFolder::{Attachment, Template, Unique};
        let tr = crate::i18n::tr;
        let Some(form) = &mut self.vault_prefs else {
            return;
        };
        let busy = self.core.git_doing().is_some();
        let host = if self.core.vault.root.as_ref() == Some(&form.vault) {
            self.core.git_remote_host()
        } else {
            form.host.clone()
        };
        let own = self.core.vault_signin(&form.vault);
        let (mut sign_in, mut forget, mut close) = (false, false, false);
        let modal = egui::Modal::new(Id::unique("vault prefs")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(bold(RichText::new(tr("Preferences of “{}”").replace("{}", &vault_name(&form.vault))).size(17.0)));
            ui.label(RichText::new(form.vault.display().to_string()).size(12.5).color(p.muted));
            ui.add_space(12.0);
            ui.label(bold(RichText::new(tr("Folders")).size(14.5)));
            ui.add(egui::Label::new(RichText::new(tr("Folders inside this vault. Empty = vault root folder.")).size(12.5).color(p.muted)).wrap());
            ui.add_space(4.0);
            egui::Grid::new("vault prefs folders").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                for (which, folder) in [(Template, &mut form.template), (Attachment, &mut form.attach), (Unique, &mut form.unique)] {
                    ui.label(tr(which.name())).on_hover_text(tr(which.hint()));
                    ui.add(egui::TextEdit::singleline(folder).desired_width(f32::INFINITY));
                    ui.end_row();
                }
            });
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
            ui.label(bold(RichText::new(tr("Git sign-in")).size(14.5)));
            ui.add(egui::Label::new(RichText::new(tr("A user name and a password or token for this vault alone, kept in the system's password store. A vault without one signs in with what is kept for the host of its remote (Settings, Git).")).size(12.5).color(p.muted)).wrap());
            ui.add_space(4.0);
            match &host {
                Some(host) => ui.label(tr("Remote: {}").replace("{}", host)),
                None => ui.label(RichText::new(tr("This vault has no remote to sign in at (only https:// remotes are signed in at).")).color(p.muted)),
            };
            if let Some((at, refused)) = &own {
                ui.horizontal(|ui| {
                    ui.label(tr("A sign-in of its own is kept for “{}”.").replace("{}", at));
                    if *refused {
                        ui.label(RichText::new(tr("not accepted when last offered")).size(12.5).color(p.muted));
                    }
                    forget = ui.add_enabled(!busy, egui::Button::new(tr("Forget")).small()).clicked();
                });
            }
            if let Some(host) = &host {
                ui.add_space(4.0);
                ui.add(egui::Label::new(RichText::new(tr(notes_core::git::sign_in_hint(host))).size(12.5).color(p.muted)).wrap());
                ui.add_space(4.0);
                ui.add(egui::TextEdit::singleline(&mut form.user).id(Id::unique(("vault prefs name", form.opening))).hint_text(tr("User name (may stay empty with a token)")).desired_width(f32::INFINITY));
                ui.add(egui::TextEdit::singleline(&mut form.secret).id(own_secret_field(form.opening)).password(true).hint_text(tr("Password or token")).desired_width(f32::INFINITY));
                ui.add_space(4.0);
                sign_in = ui.add_enabled(!busy && !form.secret.is_empty(), egui::Button::new(tr("Sign in for this vault"))).clicked();
            }
            ui.add_space(12.0);
            close = ui.button(tr("Close")).clicked();
        });
        if forget {
            acts.push(Act::Cmd(Command::VaultSignOut {
                vault: form.vault.clone(),
            }));
        }
        if sign_in {
            let (user, secret) = (
                std::mem::take(&mut form.user),
                std::mem::take(&mut form.secret),
            );
            ctx.data_mut(|kept| {
                kept.remove::<egui::text_edit::TextEditState>(own_secret_field(form.opening))
            });
            acts.push(Act::Cmd(Command::VaultSignIn {
                vault: form.vault.clone(),
                user,
                secret: notes_core::secrets::Secret::new(secret),
            }));
        }
        if close || modal.should_close() {
            let Some(form) = self.vault_prefs.take() else {
                return;
            };
            // (what egui keeps of the password field goes with the panel)
            ctx.data_mut(|kept| {
                kept.remove::<egui::text_edit::TextEditState>(own_secret_field(form.opening))
            });
            for (which, typed) in [
                (Template, form.template),
                (Attachment, form.attach),
                (Unique, form.unique),
            ] {
                if typed.trim() != self.core.vault_folder(&form.vault, which) {
                    acts.push(Act::Cmd(Command::SetVaultFolder {
                        vault: form.vault.clone(),
                        which,
                        folder: typed,
                    }));
                }
            }
        }
    }

    /// The vault button at the bottom left: shows the vault list, switches with one click.
    /// `reserve` is the width the caller keeps for what sits to the right of the switcher.
    pub(crate) fn vault_switcher(
        &mut self,
        ui: &mut egui::Ui,
        p: &Pal,
        acts: &mut Vec<Act>,
        reserve: f32,
    ) {
        let vname = self
            .core
            .vault
            .root
            .as_deref()
            .map(vault_name)
            .unwrap_or_default();
        let galley = ui
            .painter()
            .layout_no_wrap(vname.clone(), FontId::proportional(14.5), p.text);
        let w = (galley.size().x + 40.0)
            .min(ui.available_width() - reserve)
            .max(60.0);
        let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, 6.0, p.hover);
        }
        icons::draw(
            ui.painter(),
            Rect::from_center_size(r.left_center() + Vec2::new(14.0, 0.0), Vec2::splat(16.0)),
            "updown",
            p.muted,
        );
        let mut job = LayoutJob::simple_singleline(vname, FontId::proportional(14.5), p.text);
        if let Some(s) = job.sections.first_mut() {
            s.format.coords.push("wght", 700.0);
        }
        job.wrap = egui::text::TextWrapping::truncate_at_width(w - 36.0);
        let g = ui.painter().layout_job(job);
        ui.painter().galley(
            Pos2::new(r.left() + 30.0, r.center().y - g.size().y / 2.0),
            g,
            p.text,
        );
        let resp = resp.on_hover_text(crate::i18n::tr("Switch vault"));
        if std::mem::take(&mut self.show_switcher) {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&resp));
        }
        egui::Popup::menu(&resp).show(|ui| {
            ui.set_min_width(240.0);
            ui.set_max_width(240.0);
            for v in self.core.vaults.clone() {
                let current = self.core.vault.root.as_ref() == Some(&v);
                let (rr, rresp) = ui.allocate_exact_size(Vec2::new(240.0, 28.0), Sense::click());
                if rresp.hovered() {
                    ui.painter().rect_filled(rr, 5.0, p.hover);
                }
                if current {
                    icons::draw(
                        ui.painter(),
                        Rect::from_center_size(
                            rr.left_center() + Vec2::new(14.0, 0.0),
                            Vec2::splat(16.0),
                        ),
                        "check",
                        p.text,
                    );
                }
                ui.painter().text(
                    rr.left_center() + Vec2::new(30.0, 0.0),
                    Align2::LEFT_CENTER,
                    vault_name(&v),
                    FontId::proportional(14.5),
                    p.text,
                );
                if rresp.on_hover_text(v.display().to_string()).clicked() {
                    if !current {
                        acts.push(Act::SwitchVault(v.clone()));
                    }
                    ui.close();
                }
            }
            ui.separator();
            let (rr, rresp) = ui.allocate_exact_size(Vec2::new(240.0, 28.0), Sense::click());
            if rresp.hovered() {
                ui.painter().rect_filled(rr, 5.0, p.hover);
            }
            ui.painter().text(
                rr.left_center() + Vec2::new(30.0, 0.0),
                Align2::LEFT_CENTER,
                "Manage vaults…",
                FontId::proportional(14.5),
                p.text,
            );
            if rresp.clicked() {
                acts.push(Act::ManageVaults(true));
                ui.close();
            }
        });
    }

    /// Full-window screen: list of known vaults on the left, create / open on the right.
    pub(crate) fn vault_manager(&mut self, ui: &mut egui::Ui, p: &Pal, acts: &mut Vec<Act>) {
        let mac = cfg!(target_os = "macos");
        egui::Panel::left("vaultlist")
            .exact_size(340.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(p.side).inner_margin(egui::Margin {
                left: 12,
                right: 12,
                top: if mac { 52 } else { 16 },
                bottom: 12,
            }))
            .show(ui, |ui| {
                if self.core.vaults.is_empty() {
                    ui.label(
                        RichText::new(crate::i18n::tr(
                            "No vaults yet. Create one or open a folder on the right.",
                        ))
                        .color(p.faint),
                    );
                }
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        for v in self.core.vaults.clone() {
                            let current = self.core.vault.root.as_ref() == Some(&v);
                            let mut menu_at = None;
                            let row = egui::Frame::new()
                                .fill(if current {
                                    p.hover
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .corner_radius(6.0)
                                .inner_margin(egui::Margin {
                                    left: 8,
                                    right: 4,
                                    top: 8,
                                    bottom: 8,
                                })
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal_top(|ui| {
                                        ui.vertical(|ui| {
                                            ui.set_width(ui.available_width() - 34.0);
                                            ui.label(RichText::new(vault_name(&v)).size(16.0));
                                            ui.label(
                                                RichText::new(v.display().to_string())
                                                    .size(12.5)
                                                    .color(p.muted),
                                            );
                                        });
                                        let more = icon_resp(ui, "more", "Options", false, p);
                                        menu_at = Some(more.rect);
                                        egui::Popup::menu(&more).show(|ui| {
                                            if ui
                                                .button(if cfg!(target_os = "macos") {
                                                    "Reveal in Finder"
                                                } else {
                                                    "Show in file manager"
                                                })
                                                .clicked()
                                            {
                                                sys::open_external(&v);
                                                ui.close();
                                            }
                                            if ui.button(crate::i18n::tr("Preferences…")).clicked()
                                            {
                                                acts.push(Act::VaultPrefs(Some(v.clone())));
                                                ui.close();
                                            }
                                            if ui
                                                .add_enabled(
                                                    !current,
                                                    egui::Button::new(crate::i18n::tr(
                                                        "Remove from list",
                                                    )),
                                                )
                                                .on_disabled_hover_text(
                                                    "The open vault stays in the list.",
                                                )
                                                .clicked()
                                            {
                                                acts.push(Act::ForgetVault(v.clone()));
                                                ui.close();
                                            }
                                        });
                                    });
                                });
                            // (the row is clicked beside its "⋯" button, not over it: what is added
                            // last takes the click, and the button's menu would never open)
                            let mut beside = row.response.rect;
                            if let Some(menu) = menu_at {
                                beside.max.x = beside.max.x.min(menu.left());
                            }
                            let resp =
                                ui.interact(beside, Id::unique(("vaultrow", &v)), Sense::click());
                            if resp.hovered() && !current {
                                ui.painter().rect_stroke(
                                    row.response.rect,
                                    6.0,
                                    Stroke::new(1.0, p.border),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            if resp.clicked() {
                                acts.push(Act::SwitchVault(v.clone()));
                            }
                            ui.add_space(4.0);
                        }
                    });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.bg))
            .show(ui, |ui| {
                if self.core.vault.root.is_some() {
                    // close button in the top-right corner
                    let full = ui.max_rect();
                    let r = Rect::from_min_size(
                        Pos2::new(full.right() - 44.0, full.top() + 12.0),
                        Vec2::splat(28.0),
                    );
                    let resp = ui
                        .interact(r, Id::unique("closemanager"), Sense::click())
                        .on_hover_text(crate::i18n::tr("Back to vault"));
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 5.0, p.hover);
                    }
                    icons::draw(
                        ui.painter(),
                        r,
                        "close",
                        if resp.hovered() { p.text } else { p.muted },
                    );
                    if resp.clicked() {
                        acts.push(Act::ManageVaults(false));
                    }
                }
                ui.vertical_centered(|ui| {
                    ui.add_space((ui.available_height() * 0.12).max(20.0));
                    ui.add(
                        egui::Image::from_bytes(
                            "bytes://app-icon.png",
                            include_bytes!("../packaging/AppIcon-512.png"),
                        )
                        .fit_to_exact_size(Vec2::splat(150.0)),
                    );
                    ui.label(bold(RichText::new(APP_TITLE).size(34.0)));
                    ui.label(
                        RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
                            .size(15.0)
                            .color(p.muted),
                    );
                    ui.add_space(28.0);
                    let w = ui.available_width().min(460.0);
                    egui::Frame::new()
                        .fill(p.side)
                        .corner_radius(10.0)
                        .inner_margin(20.0)
                        .show(ui, |ui| {
                            ui.set_width(w);
                            let row = |ui: &mut egui::Ui,
                                       title: &str,
                                       desc: &str,
                                       button: &str,
                                       primary: bool|
                             -> bool {
                                let mut clicked = false;
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(w - 140.0);
                                        ui.label(RichText::new(title).size(15.0));
                                        ui.label(RichText::new(desc).size(13.0).color(p.muted));
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(Align::Center),
                                        |ui| {
                                            let b = egui::Button::new(
                                                RichText::new(button).size(15.0).color(
                                                    if primary { Color32::WHITE } else { p.text },
                                                ),
                                            )
                                            .min_size(Vec2::new(120.0, 34.0));
                                            clicked = ui
                                                .add(if primary {
                                                    b.fill(p.accent)
                                                } else {
                                                    b.fill(p.hover)
                                                })
                                                .clicked();
                                        },
                                    );
                                });
                                clicked
                            };
                            if row(
                                ui,
                                crate::i18n::tr("Create new vault"),
                                "Create a new vault in a folder.",
                                "Create",
                                true,
                            ) {
                                let home = std::env::var_os("HOME")
                                    .map(|h| PathBuf::from(h).join("Documents"));
                                self.new_vault = Some((String::new(), home));
                            }
                            if let Some((name, parent)) = &mut self.new_vault {
                                ui.add_space(10.0);
                                egui::Grid::new("newvault")
                                    .num_columns(2)
                                    .spacing([12.0, 8.0])
                                    .show(ui, |ui| {
                                        ui.label(crate::i18n::tr("Name"));
                                        ui.add(
                                            egui::TextEdit::singleline(name)
                                                .hint_text(crate::i18n::tr("My vault"))
                                                .desired_width(w - 120.0),
                                        );
                                        ui.end_row();
                                        ui.label(crate::i18n::tr("Location"));
                                        ui.horizontal(|ui| {
                                            let shown = parent
                                                .as_ref()
                                                .map(|p| p.display().to_string())
                                                .unwrap_or_else(|| "–".into());
                                            ui.label(
                                                RichText::new(shown).size(12.5).color(p.muted),
                                            );
                                            if ui.button(crate::i18n::tr("Browse…")).clicked()
                                                && let Some(d) = rfd::FileDialog::new()
                                                    .set_title("Location for the new vault")
                                                    .pick_folder()
                                            {
                                                *parent = Some(d);
                                            }
                                        });
                                        ui.end_row();
                                    });
                                ui.horizontal(|ui| {
                                    let ok = !name.trim().is_empty() && parent.is_some();
                                    if ui
                                        .add_enabled(
                                            ok,
                                            egui::Button::new(
                                                RichText::new(crate::i18n::tr("Create"))
                                                    .color(Color32::WHITE),
                                            )
                                            .fill(p.accent),
                                        )
                                        .clicked()
                                    {
                                        acts.push(Act::CreateVault);
                                    }
                                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                                        acts.push(Act::ManageVaults(true));
                                    }
                                });
                            }
                            ui.add_space(10.0);
                            ui.separator();
                            ui.add_space(10.0);
                            if row(
                                ui,
                                crate::i18n::tr("Open folder as vault"),
                                "Choose an existing folder of Markdown files.",
                                "Open",
                                false,
                            ) {
                                acts.push(Act::OpenVault);
                            }
                            ui.add_space(10.0);
                            ui.separator();
                            ui.add_space(10.0);
                            if row(
                                ui,
                                crate::i18n::tr("Clone a repository"),
                                crate::i18n::tr("Clone a vault from a git remote."),
                                crate::i18n::tr("Clone"),
                                false,
                            ) {
                                acts.push(Act::GitCloneAsk);
                            }
                        });
                });
            });
    }

    /// Remember the open vault's tabs, then open `dir` and bring back its own tabs
    /// (`Core::switch_vault`). False when the open vault could not be left (see `open_vault`).
    pub(crate) fn switch_vault(&mut self, dir: PathBuf) -> bool {
        if !self.core_call(|c, d| c.switch_vault(dir, d), None) {
            return false;
        }
        self.manage = false;
        self.new_vault = None;
        true
    }

    pub(crate) fn create_vault(&mut self) {
        let Some((name, Some(parent))) = self.new_vault.clone() else {
            return;
        };
        if let Some(dir) = notes_core::vaults::make(&parent, &name) {
            self.switch_vault(dir);
        }
    }
}
