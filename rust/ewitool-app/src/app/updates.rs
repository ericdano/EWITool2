//! Updates in the window: the daily check, the status bar's notice and the
//! update dialog. The work itself is in `crate::update`.

use std::sync::Arc;

use eframe::egui::{self, vec2, Align, Layout, RichText, Sense, Ui};

use super::{App, APP_NAME};
use crate::theme;
use crate::update::{self, State};

impl App {
    fn wake(ctx: &egui::Context) -> Arc<dyn Fn() + Send + Sync> {
        let c = ctx.clone();
        Arc::new(move || c.request_repaint())
    }

    /// Look for a new version, by request (shows the dialog) or when the
    /// daily check is due.
    pub(super) fn check_updates(&mut self, ctx: &egui::Context, manual: bool) {
        if manual {
            self.update_open = true;
        }
        self.updater.check(manual, Self::wake(ctx));
    }

    /// Each frame: the automatic check, and quitting once an update is in.
    pub(super) fn updates_tick(&mut self, ctx: &egui::Context) {
        let auto = self.prefs.check_updates() && std::env::var_os("EWITOOL_NO_UPDATE").is_none();
        if auto && self.updater.due() {
            self.check_updates(ctx, false);
        }
        if self.updater.state() == State::Relaunch && !self.quitting {
            self.quitting = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Offer `release` as if a check had found it (UI tests, screenshots).
    pub fn offer_update(&mut self, release: update::Release) {
        self.updater.offer(release);
    }

    /// Why installing now would lose work, if it would.
    fn update_blocked(&self) -> Option<&'static str> {
        if self.fetch.is_some() || self.bulk_total.is_some() || !self.send.is_empty() {
            Some("Wait for the transfer to the EWI to finish")
        } else if self.editor.as_ref().is_some_and(|e| e.patch != e.unedited) {
            Some("Store, save or revert the patch you're editing first")
        } else {
            None
        }
    }

    /// The status bar's "Update available" button.
    pub(super) fn update_button(&mut self, ui: &mut Ui) {
        let state = self.updater.state();
        let Some(r) = state.release() else { return };
        let text = match state {
            State::Downloading { done, total, .. } if total > 0 => {
                format!("Downloading {} · {}%", r.version, done * 100 / total)
            }
            State::Installing(_) => format!("Installing {}…", r.version),
            _ => format!("Update available: {}…", r.version),
        };
        let pal = theme::palette(ui);
        if ui
            .add(egui::Button::new(RichText::new(text).color(pal.accent)).small())
            .on_hover_text("See what's new and install it")
            .clicked()
        {
            self.update_open = true;
        }
        ui.add_space(14.0);
    }

    pub(super) fn update_dialog(&mut self, ctx: &egui::Context) {
        if !self.update_open {
            return;
        }
        let state = self.updater.state();
        let (mut close, mut install, mut skip, mut cancel, mut page) =
            (false, false, false, false, None);
        let blocked = self.update_blocked();
        let screen = ctx.content_rect();
        let (w, h) = (screen.width() - 40.0, screen.height());
        egui::Modal::new(egui::Id::unique("update")).show(ctx, |ui| {
            let pal = theme::palette(ui);
            ui.set_width(460.0_f32.min(w));
            let now = update::current_version();
            match &state {
                State::Idle | State::Checking => {
                    ui.label(theme::title("Software Update", 18.0));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Looking for a new version…");
                    });
                    ui.add_space(8.0);
                    close = ui.button("Cancel").clicked();
                }
                State::UpToDate => {
                    ui.label(theme::title("You're up to date", 18.0));
                    ui.add_space(6.0);
                    ui.label(format!("{APP_NAME} {now} is the latest version."));
                    ui.add_space(10.0);
                    close = ui.add(theme::primary_button(ui, "OK")).clicked();
                }
                State::Relaunch => {
                    ui.label(theme::title("Relaunching…", 18.0));
                }
                State::Failed { release, message } => {
                    ui.label(theme::title(
                        if release.is_some() {
                            "The update didn't install"
                        } else {
                            "Couldn't check for updates"
                        },
                        18.0,
                    ));
                    ui.add_space(6.0);
                    ui.label(capitalised(message));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if release.is_some() && ui.button("Download from GitHub…").clicked() {
                            page = release.as_ref().map(|r| r.page.clone());
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            close = ui.add(theme::primary_button(ui, "Close")).clicked();
                        });
                    });
                }
                State::Available(r)
                | State::Downloading { release: r, .. }
                | State::Installing(r) => {
                    ui.label(theme::title(
                        format!("{APP_NAME} {} is available", r.version),
                        18.0,
                    ));
                    ui.label(RichText::new(format!("You have {now}.")).color(pal.text_weak));
                    ui.add_space(8.0);
                    let lines = update::note_lines(&r.notes);
                    if !lines.is_empty() {
                        egui::Frame::new()
                            .fill(pal.bg)
                            .stroke(egui::Stroke::new(1.0, pal.border))
                            .corner_radius(6.0)
                            .inner_margin(10.0)
                            .show(ui, |ui| {
                                egui::ScrollArea::vertical()
                                    .max_height((h - 300.0).clamp(80.0, 360.0))
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        for (heading, text) in &lines {
                                            if *heading {
                                                ui.label(RichText::new(text).strong());
                                            } else if text.is_empty() {
                                                ui.add_space(4.0);
                                            } else {
                                                ui.label(text);
                                            }
                                        }
                                    });
                            });
                        ui.add_space(10.0);
                    }
                    match &state {
                        State::Downloading { done, total, .. } => {
                            let mb = |b: u64| b as f64 / 1_000_000.0;
                            let share = *done as f32 / (*total).max(1) as f32;
                            let (rect, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 8.0),
                                Sense::hover(),
                            );
                            ui.painter().rect_filled(rect, 4.0, pal.control);
                            let mut fill = rect;
                            fill.set_width(rect.width() * share);
                            ui.painter().rect_filled(fill, 4.0, pal.accent);
                            ui.horizontal(|ui| {
                                ui.label(format!(
                                    "Downloading… {:.1} of {:.1} MB",
                                    mb(*done),
                                    mb(*total)
                                ));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    cancel = ui.button("Cancel").clicked();
                                });
                            });
                        }
                        State::Installing(_) => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label("Installing…");
                            });
                        }
                        _ => {
                            if let Some(why) = &r.blocker {
                                ui.label(RichText::new(why).color(pal.warn));
                                ui.add_space(6.0);
                            } else {
                                ui.label(
                                    RichText::new(format!(
                                        "{APP_NAME} will quit and open again in the new version. \
                                         Your settings, Patch Library and patch sets stay as \
                                         they are."
                                    ))
                                    .small()
                                    .color(pal.text_weak),
                                );
                                ui.add_space(8.0);
                            }
                            ui.horizontal(|ui| {
                                skip = ui
                                    .button("Skip This Version")
                                    .on_hover_text("Don't remind me of this version")
                                    .clicked();
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if r.blocker.is_some() {
                                        if ui
                                            .add(theme::primary_button(ui, "Download from GitHub…"))
                                            .clicked()
                                        {
                                            page = Some(r.page.clone());
                                        }
                                    } else {
                                        install = ui
                                            .add_enabled(
                                                blocked.is_none(),
                                                theme::primary_button(ui, "Install and Relaunch"),
                                            )
                                            .on_disabled_hover_text(blocked.unwrap_or_default())
                                            .clicked();
                                    }
                                    close = ui.button("Later").clicked();
                                });
                            });
                        }
                    }
                }
            }
        });
        if let Some(url) = page {
            ctx.open_url(egui::OpenUrl::new_tab(url));
            close = true;
        }
        if install {
            self.updater.install(Self::wake(ctx));
        }
        if cancel {
            self.updater.cancel();
        }
        if skip {
            if let Some(r) = state.release() {
                self.updater.skip(&r.version);
            }
            close = true;
        }
        if close {
            self.update_open = false;
            self.updater.dismiss();
        }
    }

    /// Preferences ▸ Updates. Returns whether Check Now was clicked.
    pub(super) fn update_settings(ui: &mut Ui, check: &mut bool) -> bool {
        ui.label(theme::title("Updates", 16.0));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(check, "Check for updates automatically")
                .on_hover_text(
                    "Once a day, asks GitHub whether there's a new version. \
                     Nothing is installed without asking.",
                );
            ui.button("Check Now").clicked()
        })
        .inner
    }
}

fn capitalised(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => {
            f.to_uppercase().chain(c).collect::<String>() + if s.ends_with('.') { "" } else { "." }
        }
        None => String::new(),
    }
}
