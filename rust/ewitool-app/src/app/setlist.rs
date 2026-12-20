//! The setlist panel: named lists of patches to play through on stage,
//! shown beside any tab (View ▸ Show Setlist). Picking an entry selects its
//! patch's slot on the EWI with a Program Change; a patch that isn't on the
//! EWI is first stored in an empty slot (never over the player's patches).
//! The lists themselves are `ewitool_core::setlist`.

use eframe::egui::{self, vec2, Align, Button, Layout, RichText, Sense, Ui};
use ewitool_core::setlist::Setlists;
use ewitool_core::{Mode, Patch};

use super::{App, Confirm, Dialog, Input, Tab};
use crate::prefs::SETLIST_SIZES;
use crate::theme;

/// Height of one entry row at the Small size.
const ROW: f32 = 44.0;

impl App {
    /// (Re)load the setlists from the library folder, keeping the one shown.
    pub(super) fn load_setlists(&mut self) {
        self.setlist_active = None;
        self.slot_ledger = ewitool_core::setlist::SlotLedger::load(self.prefs.library());
        match Setlists::load(self.prefs.library()) {
            Ok(s) => self.setlists = s,
            Err(e) => {
                self.setlists = Setlists::in_memory();
                self.message("Setlists", format!("Could not load the setlists: {e}"));
            }
        }
    }

    /// The setlist shown in the panel.
    fn setlist_index(&self) -> Option<usize> {
        let lists = self.setlists.lists();
        self.prefs
            .setlist()
            .and_then(|n| self.setlists.find(n))
            .or((!lists.is_empty()).then_some(0))
    }

    fn show_setlist_named(&mut self, list: Option<usize>) {
        let name = list
            .and_then(|i| self.setlists.get(i))
            .map(|l| l.name.clone());
        self.setlist_active = None;
        if let Err(e) = self.prefs.set_setlist(name) {
            self.message("Preferences", format!("Could not save preferences: {e}"));
        }
    }

    pub(super) fn toggle_setlist(&mut self) {
        let show = !self.prefs.show_setlist();
        if let Err(e) = self.prefs.set_show_setlist(show) {
            self.message("Preferences", format!("Could not save preferences: {e}"));
        }
    }

    /// The patch selected in the current tab, for "Add to Setlist".
    pub(super) fn selected_patch(&self) -> Option<Patch> {
        match self.tab {
            Tab::Editor => self.editor.as_ref().map(|e| e.patch.clone()),
            Tab::Scratchpad => self
                .scratch_sel
                .and_then(|i| self.scratch.patches().get(i).cloned()),
            Tab::CurrentSet => self
                .bank_sel
                .and_then(|i| self.bank.as_ref().and_then(|b| b.get(i)).cloned()),
            Tab::Library => self
                .library
                .selected_patch
                .and_then(|i| self.library.set_patches.get(i).cloned()),
        }
    }

    fn setlist_error(&mut self, e: ewitool_core::Error) {
        self.message("Setlist", format!("Could not save the setlist: {e}"));
    }

    /// Add a patch to the setlist shown, making one if there's none yet.
    pub(super) fn add_to_setlist(&mut self, patch: Patch) {
        let list = match self.setlist_index() {
            Some(i) => i,
            None => match self.setlists.create("Setlist") {
                Ok(i) => {
                    self.show_setlist_named(Some(i));
                    i
                }
                Err(e) => return self.setlist_error(e),
            },
        };
        let name = patch.name();
        match self.setlists.add(list, patch) {
            Ok(()) => self.set_status(format!("{name} added to the setlist")),
            Err(e) => self.setlist_error(e),
        }
    }

    /// Play entry `i` of the setlist shown. If its patch is in one of the
    /// EWI's slots, select that slot (Program Change). If not (edited, or
    /// from the Patch Library), store it in a free slot first (see
    /// `SlotLedger::pick`), then select it. The EWI's patches are fetched
    /// first when EWITool2 doesn't know them yet.
    pub(super) fn play_setlist_entry(&mut self, i: usize) {
        let Some(list) = self.setlist_index().and_then(|l| self.setlists.get(l)) else {
            return;
        };
        let Some(entry) = list.entries.get(i).cloned() else {
            return;
        };
        let keep: Vec<Patch> = list.entries.iter().map(|e| e.patch.clone()).collect();
        self.setlist_active = Some(i);
        let title = entry.title();
        if self.demo && !self.ewi_ready() {
            // Show what would happen: select the slot holding the sound.
            let slot = self.bank.as_ref().and_then(|b| b.find(&entry.patch));
            self.bank_sel = slot.or(self.bank_sel);
            let text = match slot {
                Some(slot) => format!("{title}: the EWI would switch to patch #{slot} (demo)"),
                None => format!("{title}: would be stored in an empty slot on the EWI (demo)"),
            };
            self.set_status(text);
            return;
        }
        if !self.ewi_ready() {
            self.set_status(format!("{title}: connect the EWI to play it"));
            return;
        }
        let bank = match &mut self.bank {
            Some(bank) if self.bank_on_ewi => bank,
            _ => {
                if self.fetch.is_none() && self.send.is_empty() {
                    self.fetch = Some(ewitool_core::fetch::Fetcher::new());
                }
                self.setlist_pending = Some(i);
                self.set_status(format!(
                    "{title}: finding out which patches are on the EWI first…"
                ));
                return;
            }
        };
        let slot = match bank.find(&entry.patch) {
            Some(slot) => {
                self.set_status(format!("{title}: patch #{slot}"));
                slot
            }
            None => {
                let Some(slot) = self.slot_ledger.pick(bank, &keep) else {
                    self.set_status(format!(
                        "{title} isn't on the EWI, and it has no empty slot to store it in"
                    ));
                    return;
                };
                bank.set(slot, entry.patch.clone());
                let stored = bank.get(slot).cloned().expect("just stored");
                let name = stored.name();
                self.patch_out.push((stored, Mode::Save));
                if let Err(e) = self.slot_ledger.record(slot, &name) {
                    self.setlist_error(e);
                }
                self.set_status(format!("{title}: stored in empty slot #{slot}"));
                slot
            }
        };
        self.program_out = Some(slot as u8);
    }

    /// Demo mode: put the sample patches on the EWI tab (EWITool2's own copy;
    /// nothing is sent), and add the sample set and a demo setlist to the
    /// library folder unless they are there already. Ends when an EWI4000s
    /// answers, or patches are fetched or loaded.
    pub(super) fn start_demo(&mut self) {
        use ewitool_core::demo;
        let set = demo::patches();
        self.bank = Some(ewitool_core::Bank::from_patches(set.clone()));
        self.bank_on_ewi = false;
        self.bank_replaced();
        self.bank_sel = Some(0);
        self.demo = true;
        self.tab = Tab::CurrentSet;
        if let Some(dir) = self.prefs.library().map(|d| d.to_path_buf()) {
            let path = dir.join(demo::SET_NAME);
            if !path.exists() && ewitool_core::patch_set::save_syx(&path, &set).is_ok() {
                self.refresh_library();
            }
        }
        if self.setlists.find(demo::SETLIST_NAME).is_none() {
            if let Ok(list) = self.setlists.create(demo::SETLIST_NAME) {
                for (i, (song, patch)) in demo::DEMO_GIG.iter().enumerate() {
                    let Some(p) = demo::find(patch) else { continue };
                    if self.setlists.add(list, p).is_ok() {
                        let _ = self.setlists.set_song(list, i, song);
                    }
                }
                self.show_setlist_named(Some(list));
            }
        }
        if self.scratch.is_empty() {
            for p in set.iter().take(6) {
                if self.scratch.add(p.clone()).is_err() {
                    break;
                }
            }
        }
        if !self.compact && !self.prefs.show_setlist() {
            self.toggle_setlist();
        }
        self.set_status(format!(
            "Demo mode: {} sample patches. Nothing is sent to an EWI.",
            demo::patches()
                .iter()
                .filter(|p| p.name() != ewitool_core::bank::EMPTY_NAME)
                .count()
        ));
    }

    /// Previous (-1) or next (+1) entry.
    pub(super) fn step_setlist(&mut self, by: isize) {
        let len = self
            .setlist_index()
            .and_then(|l| self.setlists.get(l))
            .map_or(0, |l| l.entries.len());
        if len == 0 {
            return;
        }
        let next = match self.setlist_active {
            Some(a) => (a as isize + by).clamp(0, len as isize - 1) as usize,
            None => 0,
        };
        self.play_setlist_entry(next);
    }

    /// Page Down / Page Up (what most page-turner foot pedals send) step
    /// through the setlist while it shows and nothing else wants the keys.
    pub(super) fn setlist_keys(&mut self, ctx: &egui::Context) {
        if !self.prefs.show_setlist() || self.dialog.is_some() || ctx.egui_wants_keyboard_input() {
            return;
        }
        let (down, up) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::PageDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::PageUp),
            )
        });
        if down {
            self.step_setlist(1);
        } else if up {
            self.step_setlist(-1);
        }
    }

    /// What a name or song dialog for the setlist entered.
    pub(super) fn setlist_entered(&mut self, input: Input, text: String) {
        let result = match input {
            Input::NewSetlist => self.setlists.create(&text).map(Some),
            Input::RenameSetlist(i) => self.setlists.rename(i, &text).map(Some),
            Input::SongName(list, entry) => {
                self.setlists.set_song(list, entry, &text).map(|()| None)
            }
            _ => return,
        };
        match result {
            Ok(Some(shown)) => self.show_setlist_named(Some(shown)),
            Ok(None) => {}
            Err(e) => self.message("Setlist", e.to_string()),
        }
    }

    /// The panel's … menu: new, rename, row size, delete.
    fn setlist_menu(&mut self, ui: &mut Ui, list: Option<usize>) {
        if ui.button("New Setlist…").clicked() {
            self.dialog = Some(Dialog::Input {
                title: "New Setlist".into(),
                prompt: "Name of the new setlist:".into(),
                value: String::new(),
                action: Input::NewSetlist,
            });
        }
        let name = list
            .and_then(|i| self.setlists.get(i))
            .map(|l| l.name.clone());
        if let (Some(i), Some(name)) = (list, &name) {
            if ui.button("Rename Setlist…").clicked() {
                self.dialog = Some(Dialog::Input {
                    title: "Rename Setlist".into(),
                    prompt: "New name for the setlist:".into(),
                    value: name.clone(),
                    action: Input::RenameSetlist(i),
                });
            }
        }
        ui.menu_button("Row Size", |ui| {
            for (i, (_, label, _)) in SETLIST_SIZES.iter().enumerate() {
                if ui
                    .selectable_label(self.prefs.setlist_size() == i, *label)
                    .clicked()
                {
                    if let Err(e) = self.prefs.set_setlist_size(i) {
                        self.message("Preferences", format!("Could not save preferences: {e}"));
                    }
                }
            }
        });
        if let (Some(i), Some(name)) = (list, name) {
            ui.separator();
            if ui.button("Delete Setlist…").clicked() {
                self.dialog = Some(Dialog::Confirm {
                    title: "Delete Setlist".into(),
                    text: format!(
                        "Delete the setlist \"{name}\"? Its patches stay wherever else they are."
                    ),
                    action: Confirm::DeleteSetlist(i),
                });
            }
        }
    }

    pub(super) fn delete_setlist(&mut self, list: usize) {
        if let Err(e) = self.setlists.delete(list) {
            self.setlist_error(e);
        }
        self.show_setlist_named(None);
    }

    /// Compact layout: ‹ Previous, the entry playing (tap for the whole
    /// setlist), Next › along the bottom of every tab, for stepping through
    /// the setlist on stage. Only while the setlist shown has entries.
    pub(super) fn setlist_bar(&mut self, ui: &mut Ui, frame: egui::Frame) {
        let Some(list) = self.setlist_index().and_then(|l| self.setlists.get(l)) else {
            return;
        };
        let len = list.entries.len();
        if len == 0 {
            return;
        }
        let at = self.setlist_active;
        let now = match at.and_then(|a| list.entries.get(a)) {
            Some(e) => format!("{}. {}", at.unwrap_or(0) + 1, e.title()),
            None if len == 1 => format!("{}: 1 entry", list.name),
            None => format!("{}: {len} entries", list.name),
        };
        let mut step = 0;
        let mut open = false;
        egui::Panel::bottom("setlist_bar")
            .frame(frame.inner_margin(egui::Margin::symmetric(8, 6)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let side = vec2(64.0, 40.0);
                    if ui
                        .add_enabled(at.is_some_and(|a| a > 0), Button::new("‹").min_size(side))
                        .on_hover_text("Previous (Page Up)")
                        .clicked()
                    {
                        step = -1;
                    }
                    let mid = vec2(ui.available_width() - side.x - 8.0, side.y);
                    let label = RichText::new(now).family(theme::semibold()).size(16.0);
                    if ui
                        .add(Button::new(label).truncate().min_size(mid))
                        .on_hover_text("Show the setlist")
                        .clicked()
                    {
                        open = true;
                    }
                    let can_next = at.is_none_or(|a| a + 1 < len);
                    if ui
                        .add_enabled(can_next, theme::primary_button(ui, "›").min_size(side))
                        .on_hover_text("Next (Page Down)")
                        .clicked()
                    {
                        step = 1;
                    }
                });
            });
        if step != 0 {
            self.step_setlist(step);
        }
        if open {
            self.toggle_setlist();
        }
    }

    /// The panel itself.
    pub(super) fn setlist_panel(&mut self, ui: &mut Ui) {
        let pal = theme::palette(ui);
        let list = self.setlist_index();
        let mut play = None;
        let mut entry_menu: Option<(usize, EntryOp)> = None;
        let names: Vec<String> = self
            .setlists
            .lists()
            .iter()
            .map(|l| l.name.clone())
            .collect();

        // » to fold the panel away, the setlist picker and its menu.
        let mut picked = list;
        ui.horizontal(|ui| {
            if ui.button("»").on_hover_text("Hide the setlist").clicked() {
                self.toggle_setlist();
            }
            let heading = ui.label(theme::section("Setlist")).id;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.menu_button("…", |ui| self.setlist_menu(ui, list))
                    .response
                    .on_hover_text("New, rename or delete setlists; row size");
                if !names.is_empty() {
                    egui::ComboBox::from_id_salt("setlist_pick")
                        .width(ui.available_width())
                        .selected_text(
                            RichText::new(list.map_or("", |i| names[i].as_str()))
                                .family(theme::semibold()),
                        )
                        .show_ui(ui, |ui| {
                            for (i, n) in names.iter().enumerate() {
                                let count = self.setlists.get(i).map_or(0, |l| l.entries.len());
                                let label = format!("{n}   ({count})");
                                ui.selectable_value(&mut picked, Some(i), label);
                            }
                        })
                        .response
                        .labelled_by(heading);
                }
            });
        });
        if picked != list {
            self.show_setlist_named(picked);
        }
        ui.add_space(4.0);

        // + Add at the top, as in Aerophone Editor.
        let selected = self.selected_patch();
        let add_text = match &selected {
            Some(p) => format!("+  Add {}", p.name().trim()),
            None => "+  Add Selected Patch".into(),
        };
        if ui
            .add_enabled(
                selected.is_some(),
                Button::new(add_text).min_size(vec2(ui.available_width(), 28.0)),
            )
            .on_hover_text("Keep a copy of this patch at the end of the setlist")
            .on_disabled_hover_text("Select a patch in any tab (or open one in the Patch Editor)")
            .clicked()
        {
            if let Some(p) = selected {
                self.add_to_setlist(p);
            }
        }
        ui.add_space(6.0);

        // Previous / Next stay at the bottom.
        let ready = self.ewi_ready();
        egui::Panel::bottom("setlist_buttons")
            .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(0, 6)))
            .show(ui, |ui| {
                let len = list
                    .and_then(|l| self.setlists.get(l))
                    .map_or(0, |l| l.entries.len());
                ui.columns(2, |c| {
                    let size = vec2(c[0].available_width(), 34.0);
                    let at = self.setlist_active;
                    if c[0]
                        .add_enabled(
                            at.is_some_and(|a| a > 0),
                            Button::new("‹ Previous").min_size(size),
                        )
                        .on_hover_text("Page Up")
                        .clicked()
                    {
                        play = Some(PlayStep::By(-1));
                    }
                    if c[1]
                        .add_enabled(
                            len > 0 && at.is_none_or(|a| a + 1 < len),
                            theme::primary_button(&c[1], "Next ›").min_size(size),
                        )
                        .on_hover_text("Page Down")
                        .clicked()
                    {
                        play = Some(PlayStep::By(1));
                    }
                });
                if !ready {
                    ui.label(
                        RichText::new("EWI not connected: entries play once it is.")
                            .small()
                            .color(pal.text_weak),
                    );
                }
            });

        if names.is_empty() {
            ui.label(
                RichText::new(
                    "No setlists yet. Select a patch in any tab and click Add, \
                     or make one with … > New Setlist….",
                )
                .color(pal.text_weak),
            );
        }

        // The entries.
        let entries = list
            .and_then(|l| self.setlists.get(l))
            .map(|l| l.entries.clone())
            .unwrap_or_default();
        let len = entries.len();
        let k = self.prefs.setlist_scale();
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                if len == 0 && !names.is_empty() {
                    ui.label(
                        RichText::new(
                            "Select a patch in any tab and click Add. Right-click an entry \
                             to give it a song name.",
                        )
                        .color(pal.text_weak),
                    );
                }
                for (i, e) in entries.iter().enumerate() {
                    let active = self.setlist_active == Some(i);
                    let patch_name = e.patch.name().trim().to_string();
                    // Line 1: the song (or the patch when there's no song);
                    // line 2: the patch under it.
                    let (title, sub) = if e.song.is_empty() {
                        (patch_name.clone(), "No song name".to_string())
                    } else {
                        (e.song.clone(), patch_name.clone())
                    };
                    let (rect, r) =
                        ui.allocate_exact_size(vec2(ui.available_width(), ROW * k), Sense::click());
                    r.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Button, true, active, &title)
                    });
                    let painter = ui.painter_at(rect);
                    let fill = if active {
                        pal.accent.gamma_multiply(0.3)
                    } else if r.hovered() {
                        pal.hover
                    } else {
                        egui::Color32::TRANSPARENT
                    };
                    painter.rect_filled(rect, 6.0, fill);
                    painter.text(
                        rect.left_center() + vec2(10.0, 0.0),
                        egui::Align2::LEFT_CENTER,
                        format!("{}", i + 1),
                        egui::FontId::proportional(12.0 * k),
                        if active { pal.accent } else { pal.text_weak },
                    );
                    let left = 34.0 * k;
                    let room = (rect.width() - left - 8.0).max(20.0);
                    let layout = |text: &str, font: egui::FontId, color: egui::Color32| {
                        let mut job =
                            egui::text::LayoutJob::simple_singleline(text.into(), font, color);
                        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
                        ui.fonts_mut(|f| f.layout_job(job))
                    };
                    let title_g = layout(
                        &title,
                        egui::FontId::new(15.0 * k, theme::semibold()),
                        pal.text,
                    );
                    let sub_g = layout(&sub, egui::FontId::proportional(11.5 * k), pal.text_weak);
                    let (th, sh) = (title_g.size().y, sub_g.size().y);
                    let x = rect.left() + left;
                    let y = rect.center().y - (th + sh) / 2.0;
                    painter.galley(egui::pos2(x, y), title_g, pal.text);
                    painter.galley(egui::pos2(x, y + th), sub_g, pal.text_weak);
                    if r.clicked() {
                        play = Some(PlayStep::Entry(i));
                    }
                    r.context_menu(|ui| {
                        if ui.button("Song Name…").clicked() {
                            entry_menu = Some((i, EntryOp::Song));
                        }
                        if ui.add_enabled(i > 0, Button::new("Move Up")).clicked() {
                            entry_menu = Some((i, EntryOp::Move(-1)));
                        }
                        if ui
                            .add_enabled(i + 1 < len, Button::new("Move Down"))
                            .clicked()
                        {
                            entry_menu = Some((i, EntryOp::Move(1)));
                        }
                        if ui.button("Preview on Computer").clicked() {
                            entry_menu = Some((i, EntryOp::Preview));
                        }
                        ui.separator();
                        if ui.button("Remove from Setlist").clicked() {
                            entry_menu = Some((i, EntryOp::Remove));
                        }
                    });
                }
            });

        match play {
            Some(PlayStep::Entry(i)) => self.play_setlist_entry(i),
            Some(PlayStep::By(n)) => self.step_setlist(n),
            None => {}
        }
        if let (Some((i, op)), Some(l)) = (entry_menu, list) {
            let result = match op {
                EntryOp::Song => {
                    self.dialog = Some(Dialog::Input {
                        title: "Song Name".into(),
                        prompt: "The song this patch is for (empty for none):".into(),
                        value: entries[i].song.clone(),
                        action: Input::SongName(l, i),
                    });
                    Ok(())
                }
                EntryOp::Move(by) => {
                    let to = (i as isize + by) as usize;
                    if self.setlist_active == Some(i) {
                        self.setlist_active = Some(to);
                    } else if self.setlist_active == Some(to) {
                        self.setlist_active = Some(i);
                    }
                    self.setlists.move_entry(l, i, to)
                }
                EntryOp::Preview => {
                    self.preview(&entries[i].patch);
                    Ok(())
                }
                EntryOp::Remove => {
                    self.setlist_active = match self.setlist_active {
                        Some(a) if a == i => None,
                        Some(a) if a > i => Some(a - 1),
                        a => a,
                    };
                    self.setlists.remove(l, i)
                }
            };
            if let Err(e) = result {
                self.setlist_error(e);
            }
        }
    }
}

enum PlayStep {
    Entry(usize),
    By(isize),
}

#[derive(Clone, Copy)]
enum EntryOp {
    Song,
    Move(isize),
    Preview,
    Remove,
}
