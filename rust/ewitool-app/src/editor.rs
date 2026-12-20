//! The Patch Editor's parameter panels (port of the `Ui*Grid` classes).
//!
//! Every control edits the patch directly and records a [`LiveControl`]
//! naming the EWI parameter it changed (NRPN number + index), taken from the
//! Java `sendLiveControl(index, nrpn, value)` calls. The MIDI step will send
//! these; for now nothing does.

use std::ops::RangeInclusive;

use eframe::egui::{
    self, emath::Rot2, vec2, ComboBox, Key, Pos2, RichText, Sense, Shape, Slider, SliderClamping,
    Stroke, Ui,
};
use ewitool_core::patch::{Filter, Osc};
use ewitool_core::Patch;

/// One parameter change to send to the EWI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveControl {
    pub nrpn: u8,
    pub index: u8,
    pub value: u8,
}

// NRPN numbers of each parameter section.
const NRPN_OSC1: u8 = 64;
const NRPN_OSC2: u8 = 65;
const NRPN_OSC_FILTER1: u8 = 72;
const NRPN_OSC_FILTER2: u8 = 73;
const NRPN_NOISE_FILTER1: u8 = 74;
const NRPN_NOISE_FILTER2: u8 = 75;
const NRPN_ANTI_ALIAS: u8 = 79;
const NRPN_NOISE: u8 = 80;
const NRPN_MISC: u8 = 81;
const NRPN_AMP: u8 = 88;
const NRPN_CHORUS: u8 = 112;
const NRPN_DELAY: u8 = 113;
const NRPN_REVERB: u8 = 114;

const FULL: RangeInclusive<u8> = 0..=127;

/// Draws controls and records what changed.
struct Ctl<'a> {
    out: &'a mut Vec<LiveControl>,
    /// Current zoom of the editor (see [`patch_editor`]).
    scale: f32,
    /// Phone-width editor: big panels wrap onto two rows.
    narrow: bool,
}

impl Ctl<'_> {
    fn emit(&mut self, nrpn: u8, index: u8, value: u8) {
        self.out.push(LiveControl { nrpn, index, value });
    }

    /// A rotary knob with its label and value underneath, like Aerophone
    /// Editor's. Drag up/down or scroll to change it (Shift for fine), or
    /// use the arrow keys when it has focus. As with sliders, a value outside
    /// `range` (patches from the EWI can hold those) is only clamped when the
    /// user changes it.
    fn knob(
        &mut self,
        ui: &mut Ui,
        label: &str,
        v: &mut u8,
        range: RangeInclusive<u8>,
        nrpn: u8,
        index: u8,
    ) {
        let s = self.scale;
        ui.vertical(|ui| {
            ui.set_width(KNOB_CELL * s);
            ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.y = s;
                if let Some(n) = dial(ui, KNOB_SIZE * s, *v, range, label) {
                    *v = n;
                    self.emit(nrpn, index, n);
                }
            });
        });
    }

    /// Vertical 0-127 slider with the label and value above it.
    fn vslider(&mut self, ui: &mut Ui, label: &str, v: &mut u8, nrpn: u8, index: u8) {
        // A fixed-width column; a centred layout would otherwise take the
        // full available width.
        ui.vertical(|ui| {
            ui.set_width(32.0 * self.scale);
            ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                let name = ui.label(RichText::new(format!("{label}\n{v}")).small()).id;
                ui.spacing_mut().interact_size.y *= SLIDER_HANDLE;
                ui.spacing_mut().slider_width = FADER_LEN * self.scale;
                let r = ui
                    .add(
                        Slider::new(v, FULL)
                            .vertical()
                            .show_value(false)
                            .clamping(SliderClamping::Edits),
                    )
                    .labelled_by(name);
                if r.changed() {
                    self.emit(nrpn, index, *v);
                }
            });
        });
    }

    /// Drop-down where option `i` stores the value `offset + i`.
    #[allow(clippy::too_many_arguments)]
    fn choice(
        &mut self,
        ui: &mut Ui,
        label: &str,
        v: &mut u8,
        options: &[String],
        offset: u8,
        nrpn: u8,
        index: u8,
    ) {
        let current = v
            .checked_sub(offset)
            .map(usize::from)
            .filter(|&i| i < options.len());
        let text = current.map_or_else(|| format!("? ({v})"), |i| options[i].clone());
        let mut picked = current;
        // Short options (octave, semitone, bend range) get a narrow box.
        let width = if options.iter().all(|o| o.len() <= 3) {
            56.0
        } else {
            80.0
        };
        ui.vertical(|ui| {
            let name = ui.label(RichText::new(label).small()).id;
            ComboBox::from_id_salt(label)
                .selected_text(text)
                .width(width * self.scale)
                .show_ui(ui, |ui| {
                    for (i, o) in options.iter().enumerate() {
                        ui.selectable_value(&mut picked, Some(i), o);
                    }
                })
                .response
                .labelled_by(name);
        });
        if let Some(i) = picked.filter(|_| picked != current) {
            *v = offset + i as u8;
            self.emit(nrpn, index, *v);
        }
    }

    /// On/off switch stored as 1/0.
    fn check(&mut self, ui: &mut Ui, label: &str, v: &mut u8, nrpn: u8, index: u8) {
        let mut on = *v == 1;
        if ui.checkbox(&mut on, label).changed() {
            *v = u8::from(on);
            self.emit(nrpn, index, *v);
        }
    }
}

/// Knob diameter and the width of its column (label included), at 100%.
const KNOB_SIZE: f32 = 38.0;
const KNOB_CELL: f32 = 47.0;
/// Fader length at 100%: as tall as a section heading plus two rows of
/// knobs, so faders line up with the knob columns beside them.
const FADER_LEN: f32 = 124.0;
/// Pixels of drag for a knob's full range.
const KNOB_DRAG: f32 = 160.0;

/// Draw and handle a knob of `size` points for `v` in `range`, labelled
/// underneath. Returns the new value when the user changed it.
fn dial(ui: &mut Ui, size: f32, v: u8, range: RangeInclusive<u8>, label: &str) -> Option<u8> {
    let pal = crate::theme::palette(ui);
    let (min, max) = (f32::from(*range.start()), f32::from(*range.end()));
    let span = (max - min).max(1.0);
    let (rect, r) = ui.allocate_exact_size(vec2(size, size), Sense::click_and_drag());
    let mut new: Option<f32> = None;
    // Fractional position while dragging, so slow drags still move.
    let acc_id = r.id.with("acc");
    if r.drag_started() {
        ui.data_mut(|d| d.insert_temp(acc_id, f32::from(v).clamp(min, max)));
    }
    if r.dragged() {
        let fine = if ui.input(|i| i.modifiers.shift) {
            0.2
        } else {
            1.0
        };
        let delta = -r.drag_delta().y * span / KNOB_DRAG * fine;
        let acc = ui.data_mut(|d| {
            let a = d.get_temp_mut_or(acc_id, f32::from(v));
            *a = (*a + delta).clamp(min, max);
            *a
        });
        new = Some(acc);
    }
    if r.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.5 {
            new = Some(f32::from(v) + scroll.signum());
        }
    }
    if r.has_focus() {
        let step = ui.input(|i| {
            let up = i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::ArrowRight);
            let down = i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowLeft);
            f32::from(i8::from(up) - i8::from(down))
        });
        if step != 0.0 {
            new = Some(f32::from(v) + step);
        }
    }
    let new = new
        .map(|n| n.round().clamp(min, max) as u8)
        .filter(|&n| n != v);
    let shown = new.unwrap_or(v);
    let r = r.on_hover_text(format!(
        "{label}: {shown}  (drag or scroll; Shift for fine)"
    ));
    r.widget_info(|| egui::WidgetInfo::slider(true, f64::from(shown), label));

    // Track arc, value arc, pointer.
    let c = rect.center();
    let thick = (size / 9.0).max(2.0);
    let rad = size / 2.0 - thick * 0.75;
    let a0 = std::f32::consts::PI * 0.75;
    let sweep = std::f32::consts::PI * 1.5;
    let f = ((f32::from(shown) - min) / span).clamp(0.0, 1.0);
    let arc = |to: f32| -> Vec<Pos2> {
        (0..=40)
            .map(|i| {
                let a = a0 + sweep * to * i as f32 / 40.0;
                c + vec2(a.cos(), a.sin()) * rad
            })
            .collect()
    };
    let painter = ui.painter();
    painter.add(Shape::line(arc(1.0), Stroke::new(thick, pal.control)));
    painter.circle_filled(c, rad - thick * 1.5, pal.hover);
    let col = if r.hovered() || r.dragged() || r.has_focus() {
        pal.accent
    } else {
        pal.accent.gamma_multiply(0.85)
    };
    if f > 0.0 {
        painter.add(Shape::line(arc(f), Stroke::new(thick, col)));
    }
    let a = a0 + sweep * f;
    painter.line_segment(
        [
            c + Rot2::from_angle(a) * vec2(rad - thick * 3.0, 0.0),
            c + Rot2::from_angle(a) * vec2(rad - thick * 1.25, 0.0),
        ],
        Stroke::new((size / 17.0).max(1.0), pal.text),
    );
    // Never wrap: a label that wraps at one zoom and not another would
    // keep changing the panel sizes the flow layout relies on.
    let text = |t: RichText| egui::Label::new(t).wrap_mode(egui::TextWrapMode::Extend);
    ui.add(text(RichText::new(label).small().color(pal.text_weak)));
    ui.add(text(RichText::new(shown.to_string()).small()));
    new
}

fn opts(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// Signed labels, e.g. -2..=2 -> ["-2", "-1", "0", "+1", "+2"].
fn signed(range: RangeInclusive<i32>) -> Vec<String> {
    range
        .map(|n| {
            if n > 0 {
                format!("+{n}")
            } else {
                n.to_string()
            }
        })
        .collect()
}

/// Tallest panel body this frame and last frame, at 100% (see [`panel_with`]).
fn body_max_id() -> egui::Id {
    egui::Id::unique("editor_body_max")
}
fn body_target_id() -> egui::Id {
    egui::Id::unique("editor_body_target")
}

/// A parameter group: a card with a title.
fn panel(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    let mut add = Some(add);
    panel_with(ui, title, |ui, header| {
        if !header {
            if let Some(add) = add.take() {
                add(ui);
            }
        }
    });
}

/// A card with a title. `add(ui, true)` draws extras at the right of the
/// title row (an on/off switch), `add(ui, false)` the body.
///
/// Every body is stretched to the height of the tallest one (from the
/// previous frame), so panels sharing a row line up like a hardware panel.
/// The heights are measured without the stretch, so this settles at once.
fn panel_with(ui: &mut Ui, title: &str, mut add: impl FnMut(&mut Ui, bool)) {
    // The editor's current zoom, recovered from the slider length it set.
    let scale = ui.spacing().slider_width / SLIDER_WIDTH;
    let title_size = ui.style().text_styles[&egui::TextStyle::Body].size * 1.15;
    let target: f32 = ui.data(|d| d.get_temp(body_target_id())).unwrap_or(0.0);
    ui.push_id(title, |ui| {
        crate::theme::card(ui, scale).show(ui, |ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(crate::theme::title(title, title_size));
                    add(ui, true);
                });
                ui.vertical(|ui| {
                    ui.set_min_height(target * scale);
                    let h = ui.vertical(|ui| add(ui, false)).response.rect.height();
                    ui.data_mut(|d| {
                        let max = d.get_temp_mut_or(body_max_id(), 0.0_f32);
                        *max = max.max(h / scale);
                    });
                });
            });
        });
    });
}

/// A column of controls with an optional small section heading.
fn column(ui: &mut Ui, heading: &str, add: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.label(crate::theme::section(heading));
        add(ui);
    });
}

/// Knobs side by side.
fn row(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.horizontal_top(add);
}

fn osc_panel(ctl: &mut Ctl, ui: &mut Ui, title: &str, o: &mut Osc, n: u8, xfade: Option<&mut u8>) {
    let mut xfade = xfade;
    panel_with(ui, title, |ui, header| {
        if header {
            if let Some(x) = xfade.as_deref_mut() {
                ctl.check(ui, "Cross-fade", x, NRPN_MISC, 6);
            }
            return;
        }
        let first = |ui: &mut Ui, ctl: &mut Ctl, o: &mut Osc| {
            column(ui, "Pitch", |ui| {
                row(ui, |ui| {
                    ctl.choice(ui, "Octave", &mut o.octave, &signed(-2..=2), 62, n, 0);
                    let semis = signed(-12..=12);
                    ctl.choice(ui, "Semitone", &mut o.semitone, &semis, 52, n, 1);
                });
                row(ui, |ui| {
                    ctl.knob(ui, "Fine", &mut o.fine, 14..=114, n, 2);
                    ctl.knob(ui, "Beat", &mut o.beat, FULL, n, 3);
                });
            });
            ctl.vslider(ui, "Saw", &mut o.sawtooth, n, 5);
            ctl.vslider(ui, "Tri", &mut o.triangle, n, 6);
            ctl.vslider(ui, "Sqr", &mut o.square, n, 7);
        };
        let pwm = |ui: &mut Ui, ctl: &mut Ctl, o: &mut Osc| {
            column(ui, "PWM", |ui| {
                row(ui, |ui| {
                    ctl.knob(ui, "Width", &mut o.pulse_width, FULL, n, 8);
                    ctl.knob(ui, "Freq", &mut o.pwm_freq, FULL, n, 9);
                });
                ctl.knob(ui, "Depth", &mut o.pwm_depth, FULL, n, 10);
            });
        };
        let second = |ui: &mut Ui, ctl: &mut Ctl, o: &mut Osc| {
            column(ui, "Sweep", |ui| {
                ctl.knob(ui, "Time", &mut o.sweep_time, FULL, n, 12);
                ctl.knob(ui, "Depth", &mut o.sweep_depth, FULL, n, 11);
            });
            column(ui, "Breath", |ui| {
                row(ui, |ui| {
                    ctl.knob(ui, "Attain", &mut o.breath_attain, FULL, n, 14);
                    ctl.knob(ui, "Thresh", &mut o.breath_threshold, FULL, n, 16);
                });
                row(ui, |ui| {
                    ctl.knob(ui, "Curve", &mut o.breath_curve, FULL, n, 15);
                    ctl.knob(ui, "Depth", &mut o.breath_depth, FULL, n, 13);
                });
            });
            ctl.vslider(ui, "Vol", &mut o.level, n, 17);
        };
        if ctl.narrow {
            ui.horizontal_top(|ui| first(ui, ctl, o));
            ui.horizontal_top(|ui| {
                pwm(ui, ctl, o);
                second(ui, ctl, o);
            });
        } else {
            ui.horizontal_top(|ui| {
                first(ui, ctl, o);
                pwm(ui, ctl, o);
                second(ui, ctl, o);
            });
        }
    });
}

/// `link` is the routing setting (and its misc-section index) shown only on
/// primary filters.
fn filter_panel(
    ctl: &mut Ctl,
    ui: &mut Ui,
    title: &str,
    f: &mut Filter,
    n: u8,
    link: Option<(&mut u8, u8)>,
) {
    let narrow = ctl.narrow;
    let mut link = link;
    panel(ui, title, |ui| {
        let mut first = |ui: &mut Ui, ctl: &mut Ctl, f: &mut Filter| {
            column(ui, "", |ui| {
                let types = opts(&["Low Pass", "High Pass", "Band Pass", "Notch", "Off"]);
                ctl.choice(ui, "Type", &mut f.mode, &types, 0, n, 0);
                if let Some((v, index)) = link.as_mut() {
                    let routes = opts(&["1-only", "Linked", "Both"]);
                    ctl.choice(ui, "Routing", v, &routes, 0, NRPN_MISC, *index);
                }
            });
            column(ui, "Filter", |ui| {
                row(ui, |ui| {
                    ctl.knob(ui, "Cutoff", &mut f.freq, 36..=124, n, 1);
                    ctl.knob(ui, "Q", &mut f.q, 5..=127, n, 2);
                });
                ctl.knob(ui, "Key Follow", &mut f.key_follow, 52..=88, n, 3);
            });
            column(ui, "Breath", |ui| {
                ctl.knob(ui, "Mod", &mut f.breath_mod, FULL, n, 4);
                ctl.knob(ui, "Curve", &mut f.breath_curve, FULL, n, 11);
            });
        };
        let second = |ui: &mut Ui, ctl: &mut Ctl, f: &mut Filter| {
            column(ui, "LFO", |ui| {
                row(ui, |ui| {
                    ctl.knob(ui, "Freq", &mut f.lfo_freq, FULL, n, 5);
                    ctl.knob(ui, "Depth", &mut f.lfo_depth, FULL, n, 6);
                });
                row(ui, |ui| {
                    ctl.knob(ui, "Breath", &mut f.lfo_breath, FULL, n, 7);
                    ctl.knob(ui, "Threshold", &mut f.lfo_threshold, FULL, n, 8);
                });
            });
            column(ui, "Sweep", |ui| {
                ctl.knob(ui, "Time", &mut f.sweep_time, FULL, n, 10);
                ctl.knob(ui, "Depth", &mut f.sweep_depth, FULL, n, 9);
            });
        };
        if narrow {
            ui.horizontal_top(|ui| first(ui, ctl, f));
            ui.horizontal_top(|ui| second(ui, ctl, f));
        } else {
            ui.horizontal_top(|ui| {
                first(ui, ctl, f);
                second(ui, ctl, f);
            });
        }
    });
}

/// Slider height relative to other controls (sets the handle size).
const SLIDER_HANDLE: f32 = 0.75;
/// Slider length at 100% size.
const SLIDER_WIDTH: f32 = 76.0;
/// Never shrink below this, even in a very narrow window (it scrolls
/// sideways instead).
const MIN_SCALE: f32 = 0.6;
/// Editor width (points) below which the oscillator panels wrap.
const NARROW: f32 = 480.0;
/// Size changes (in points at 100%) small enough to ignore; see `Flow::place`.
const SIZE_SLACK: f32 = 3.0;
/// Space between panels at 100% size.
const GAP: f32 = 8.0;

/// Scale every size in `ui`'s style (text, spacing, widget sizes).
fn scale_style(ui: &mut Ui, scale: f32) {
    let style = ui.style_mut();
    for font in style.text_styles.values_mut() {
        font.size *= scale;
    }
    let s = &mut style.spacing;
    s.item_spacing *= scale;
    s.button_padding *= scale;
    s.interact_size *= scale;
    s.slider_width = SLIDER_WIDTH * scale;
    s.slider_rail_height *= scale;
    s.icon_width *= scale;
    s.icon_width_inner *= scale;
    s.icon_spacing *= scale;
}

/// Flow layout for the editor's panels: left to right, starting a new row
/// when the next panel doesn't fit.
///
/// egui only learns a panel's size by drawing it, so each panel's size at
/// 100% is remembered from the previous frame and used to decide where it
/// goes. When a size changes (first frame, resize, size setting) the editor
/// redraws once more so everything lands in the right place.
struct Flow {
    origin: egui::Pos2,
    width: f32,
    scale: f32,
    x: f32,
    y: f32,
    row_height: f32,
    /// Widest panel at 100%, to choose the scale next frame.
    widest: f32,
    changed: bool,
}

impl Flow {
    fn new(ui: &Ui, scale: f32) -> Self {
        Self {
            origin: ui.cursor().min,
            width: ui.available_width(),
            scale,
            x: 0.0,
            y: 0.0,
            row_height: 0.0,
            widest: 0.0,
            changed: false,
        }
    }

    fn place(&mut self, ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
        let size_id = egui::Id::unique(("editor_panel_size", id));
        let known: Option<egui::Vec2> = ui.data(|d| d.get_temp(size_id));
        let expected = known.unwrap_or(egui::vec2(200.0, 100.0)) * self.scale;
        let gap = GAP * self.scale;
        if self.x > 0.0 && self.x + expected.x > self.width {
            self.x = 0.0;
            self.y += self.row_height + gap;
            self.row_height = 0.0;
        }
        let min = self.origin + egui::vec2(self.x, self.y);
        let max_width = (self.width - self.x).max(expected.x);
        let rect = egui::Rect::from_min_size(min, egui::vec2(max_width, f32::INFINITY));
        let builder = egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min));
        let size = ui.scope_builder(builder, add).response.rect.size();

        let natural = size / self.scale;
        // A point or two of each panel (borders, rounding) doesn't scale, so
        // its size at 100% wobbles slightly with the zoom; ignore that, or
        // the layout would never settle.
        // Only widths decide placement (rows take their real height).
        if known.is_none_or(|k| (k.x - natural.x).abs() > SIZE_SLACK) {
            ui.data_mut(|d| d.insert_temp(size_id, natural));
            self.changed = true;
        }
        self.x += size.x + gap;
        self.row_height = self.row_height.max(size.y);
        self.widest = self.widest.max(natural.x);
    }
}

/// Draw the whole editor for `p`, appending changed parameters to `out`.
///
/// `size` is the preferred size (1.0 = 100%). Panels flow into as many
/// columns as fit the window's width, and the editor scrolls vertically.
/// The size is only reduced when the window is too narrow for the widest
/// panel.
pub fn patch_editor(ui: &mut Ui, p: &mut Patch, out: &mut Vec<LiveControl>, size: f32) {
    let widest_id = ui.scope_id().with("editor_widest_panel");
    let widest: Option<f32> = ui.data(|d| d.get_temp(widest_id));
    // Leave room for the vertical scroll bar.
    let width = ui.available_width() - 20.0;
    let scale = widest.map_or(size, |w| size.min(width / w)).max(MIN_SCALE);
    // Too narrow for the oscillators at a readable size (a phone): wrap
    // them, and stack panels without stretching them to equal heights.
    let narrow = width < NARROW;
    scale_style(ui, scale);

    ui.data_mut(|d| d.insert_temp(body_max_id(), 0.0_f32));
    if narrow {
        ui.data_mut(|d| d.insert_temp(body_target_id(), 0.0_f32));
    }

    let mut ctl = Ctl { out, scale, narrow };
    let ctl = &mut ctl;

    let mut flow = None;
    egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
        let f = flow.insert(Flow::new(ui, scale));
        f.width = f.width.min(width);

        f.place(ui, "osc1", |ui| {
            osc_panel(ctl, ui, "Oscillator 1", &mut p.osc1, NRPN_OSC1, None);
        });
        f.place(ui, "osc2", |ui| {
            let xfade = Some(&mut p.misc.osc2_xfade);
            osc_panel(ctl, ui, "Oscillator 2", &mut p.osc2, NRPN_OSC2, xfade);
        });
        f.place(ui, "voice", |ui| {
            panel(ui, "Voice", |ui| {
                let m = &mut p.misc;
                ui.horizontal_top(|ui| {
                    column(ui, "", |ui| {
                        let o = opts(&["Off", "Woodwind", "Strings"]);
                        ctl.choice(
                            ui,
                            "Formant Filter",
                            &mut m.formant_filter,
                            &o,
                            0,
                            NRPN_MISC,
                            5,
                        );
                        let o = opts(&["Single", "Multi"]);
                        ctl.choice(ui, "Key Trigger", &mut m.key_trigger, &o, 0, NRPN_MISC, 7);
                    });
                    column(ui, "Pitch Bend", |ui| {
                        let ranges: Vec<String> = (0..=12).map(|n| n.to_string()).collect();
                        ctl.choice(ui, "Range", &mut m.bend_range, &ranges, 0, NRPN_MISC, 0);
                        ctl.check(ui, "Step Mode", &mut m.bend_step_mode, NRPN_MISC, 1);
                    });
                });
            });
        });
        f.place(ui, "osc_filter1", |ui| {
            let link = Some((&mut p.misc.osc_filter_link, 3));
            let f1 = &mut p.osc_filter1;
            filter_panel(ctl, ui, "Primary Osc Filter", f1, NRPN_OSC_FILTER1, link);
        });
        f.place(ui, "osc_filter2", |ui| {
            let f2 = &mut p.osc_filter2;
            filter_panel(ctl, ui, "Secondary Osc Filter", f2, NRPN_OSC_FILTER2, None);
        });
        f.place(ui, "noise", |ui| {
            panel(ui, "Noise", |ui| {
                ui.horizontal_top(|ui| {
                    column(ui, "", |ui| {
                        ctl.knob(ui, "Time", &mut p.noise.time, FULL, NRPN_NOISE, 0);
                        ctl.knob(ui, "Breath", &mut p.noise.breath, FULL, NRPN_NOISE, 1);
                    });
                    ctl.vslider(ui, "Vol", &mut p.noise.level, NRPN_NOISE, 2);
                });
            });
        });
        f.place(ui, "noise_filter1", |ui| {
            let link = Some((&mut p.misc.noise_filter_link, 4));
            let f1 = &mut p.noise_filter1;
            filter_panel(
                ctl,
                ui,
                "Primary Noise Filter",
                f1,
                NRPN_NOISE_FILTER1,
                link,
            );
        });
        f.place(ui, "noise_filter2", |ui| {
            let f2 = &mut p.noise_filter2;
            filter_panel(
                ctl,
                ui,
                "Secondary Noise Filter",
                f2,
                NRPN_NOISE_FILTER2,
                None,
            );
        });
        f.place(ui, "chorus", |ui| {
            panel_with(ui, "Chorus", |ui, header| {
                let n = NRPN_CHORUS;
                if header {
                    ctl.check(ui, "Enable", &mut p.misc.chorus_switch, NRPN_MISC, 9);
                    return;
                }
                let c = &mut p.chorus;
                ui.horizontal_top(|ui| {
                    column(ui, "", |ui| {
                        ctl.knob(ui, "Delay 1", &mut c.delay1, FULL, n, 0);
                        ctl.knob(ui, "Delay 2", &mut c.delay2, FULL, n, 3);
                    });
                    column(ui, "", |ui| {
                        ctl.knob(ui, "Vib 1", &mut c.mod_lev1, FULL, n, 1);
                        ctl.knob(ui, "Vib 2", &mut c.mod_lev2, FULL, n, 4);
                    });
                    column(ui, "", |ui| {
                        ctl.knob(ui, "Wet 1", &mut c.wet_lev1, FULL, n, 2);
                        ctl.knob(ui, "Wet 2", &mut c.wet_lev2, FULL, n, 5);
                    });
                    ctl.vslider(ui, "Dry", &mut c.dry_level, n, 8);
                    column(ui, "", |ui| {
                        // Java sent index 62 here, almost certainly a typo for
                        // 6 (feedback's position in the section).
                        ctl.knob(ui, "Feedback", &mut c.feedback, FULL, n, 6);
                        ctl.knob(ui, "LFO Freq", &mut c.lfo_freq, FULL, n, 7);
                    });
                });
            });
        });
        f.place(ui, "delay", |ui| {
            panel(ui, "Delay", |ui| {
                let (d, n) = (&mut p.delay, NRPN_DELAY);
                ui.horizontal_top(|ui| {
                    column(ui, "", |ui| {
                        ctl.knob(ui, "Time", &mut d.time, FULL, n, 0);
                        ctl.knob(ui, "Damping", &mut d.damp, FULL, n, 2);
                    });
                    column(ui, "", |ui| {
                        ctl.knob(ui, "Feedback", &mut d.feedback, FULL, n, 1);
                        ctl.knob(ui, "Dry", &mut d.dry, FULL, n, 4);
                    });
                    ctl.vslider(ui, "Vol", &mut d.level, n, 3);
                });
            });
        });
        f.place(ui, "reverb", |ui| {
            panel(ui, "Reverb", |ui| {
                let (r, n) = (&mut p.reverb, NRPN_REVERB);
                ui.horizontal_top(|ui| {
                    column(ui, "", |ui| {
                        ctl.knob(ui, "Time", &mut r.time, 10..=50, n, 3);
                        ctl.knob(ui, "Damping", &mut r.damp, 54..=74, n, 4);
                    });
                    column(ui, "", |ui| {
                        ctl.knob(ui, "Density", &mut r.density, FULL, n, 2);
                        ctl.knob(ui, "Dry", &mut r.dry, FULL, n, 0);
                    });
                    ctl.vslider(ui, "Vol", &mut r.level, n, 1);
                });
            });
        });
        f.place(ui, "anti_alias", |ui| {
            let (a, n) = (&mut p.anti_alias, NRPN_ANTI_ALIAS);
            panel_with(ui, "Anti-Alias", |ui, header| {
                if header {
                    ctl.check(ui, "Enable", &mut a.switch, n, 0);
                    return;
                }
                column(ui, "", |ui| {
                    ctl.knob(ui, "Cutoff Freq", &mut a.cutoff, FULL, n, 1);
                    ctl.knob(ui, "Key Follow", &mut a.key_follow, FULL, n, 2);
                });
            });
        });
        f.place(ui, "levels", |ui| {
            panel(ui, "Bite & Levels", |ui| {
                ui.horizontal_top(|ui| {
                    column(ui, "Bite", |ui| {
                        ctl.knob(ui, "Vibrato", &mut p.misc.bite_vibrato, FULL, NRPN_MISC, 2);
                        ctl.knob(ui, "Tremolo", &mut p.amp.bite_tremolo, FULL, NRPN_AMP, 0);
                    });
                    column(ui, "Levels", |ui| {
                        ctl.knob(ui, "Master", &mut p.amp.level, FULL, NRPN_AMP, 1);
                        ctl.knob(ui, "Octave", &mut p.amp.octave_level, FULL, NRPN_AMP, 2);
                    });
                });
            });
        });
    });

    let flow = flow.expect("flow was laid out");
    if widest.is_none_or(|w| (w - flow.widest).abs() > SIZE_SLACK) {
        ui.data_mut(|d| d.insert_temp(widest_id, flow.widest));
        ui.ctx().request_repaint();
    }
    let tallest: f32 = ui.data(|d| d.get_temp(body_max_id())).unwrap_or(0.0);
    let target: Option<f32> = ui.data(|d| d.get_temp(body_target_id()));
    if !narrow && target.is_none_or(|t| (t - tallest).abs() > SIZE_SLACK) {
        ui.data_mut(|d| d.insert_temp(body_target_id(), tallest));
        ui.ctx().request_repaint();
    }
    if flow.changed {
        ui.ctx().request_repaint();
    }
}
