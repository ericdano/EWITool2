//! Sample patches for demo mode and the bundled sample set: sounds built
//! here from the default patch (no factory or third-party patch data), so
//! the app can be tried without an EWI.
//!
//! Values follow the editor's scales: octave 64 = 0 (63 = -1, 65 = +1),
//! semitone 64 = 0, fine 64 = centred, filter mode 0 = low pass,
//! 2 = band pass.

use crate::edit;
use crate::patch::{user_to_internal, Patch, NUM_PATCHES, PATCH_LEN};

/// Filter modes (see `Filter::mode`).
const LOW_PASS: u8 = 0;
const BAND_PASS: u8 = 2;

/// Song names for the demo setlist, with the sample patch each one uses.
pub const DEMO_GIG: [(&str, &str); 6] = [
    ("Opening Number", "Saw Lead"),
    ("Blues in F", "Big Brass"),
    ("Ballad", "Soft Flute"),
    ("Funk Tune", "Wah Lead"),
    ("Latin Groove", "Reed"),
    ("Closer", "Warm Pad"),
];

/// Name of the sample set file and of the demo setlist.
pub const SET_NAME: &str = "Sample Patches.syx";
pub const SETLIST_NAME: &str = "Demo Gig";

/// An empty patch with the sysex framing, for slot `slot`.
fn blank(slot: usize) -> Patch {
    let mut blob = [0u8; PATCH_LEN];
    blob[..4].copy_from_slice(&[0xf0, 0x47, 0x64, 0x7f]);
    blob[PATCH_LEN - 1] = 0xf7;
    let mut p = Patch::decode(&blob);
    p.internal_num = user_to_internal(slot as u8).unwrap_or(0);
    p
}

/// A sound: the default patch with breath on the volume and a breath-swept
/// low-pass filter, then `tweak`.
fn sound(name: &str, tweak: impl FnOnce(&mut Patch)) -> Patch {
    let mut p = blank(0);
    edit::default_patch(&mut p);
    p.set_name(name).expect("sample names fit");
    let f = &mut p.osc_filter1;
    (f.mode, f.freq, f.q, f.key_follow, f.breath_mod) = (LOW_PASS, 64, 20, 72, 90);
    p.misc.osc_filter_link = 1; // linked: both oscillators through filter 1
    p.osc_filter2.mode = LOW_PASS;
    p.osc_filter2.freq = 64;
    let r = &mut p.reverb;
    (r.time, r.damp, r.density, r.dry, r.level) = (30, 64, 64, 127, 24);
    tweak(&mut p);
    p
}

fn chorus(p: &mut Patch, wet: u8) {
    p.misc.chorus_switch = 1;
    let c = &mut p.chorus;
    (c.delay1, c.mod_lev1, c.wet_lev1) = (40, 30, wet);
    (c.delay2, c.mod_lev2, c.wet_lev2) = (60, 40, wet);
    (c.dry_level, c.feedback, c.lfo_freq) = (110, 20, 40);
}

fn echo(p: &mut Patch, level: u8) {
    let d = &mut p.delay;
    (d.time, d.damp, d.feedback, d.dry, d.level) = (70, 40, 40, 127, level);
}

/// The designed sounds, in order.
fn sounds() -> Vec<Patch> {
    vec![
        sound("Saw Lead", |p| {
            (p.osc1.triangle, p.osc1.sawtooth) = (0, 127);
            (p.osc2.sawtooth, p.osc2.fine, p.osc2.level) = (127, 70, 90);
            p.osc_filter1.freq = 60;
            chorus(p, 30);
        }),
        sound("Square Lead", |p| {
            (p.osc1.triangle, p.osc1.square) = (0, 127);
            p.osc_filter1.freq = 70;
        }),
        sound("Soft Flute", |p| {
            p.osc1.triangle = 127;
            (p.noise.time, p.noise.breath, p.noise.level) = (20, 80, 28);
            let n = &mut p.noise_filter1;
            (n.mode, n.freq, n.q, n.breath_mod) = (BAND_PASS, 96, 30, 60);
            p.osc_filter1.freq = 80;
            p.reverb.level = 40;
        }),
        sound("Big Brass", |p| {
            (p.osc1.triangle, p.osc1.sawtooth) = (0, 127);
            (p.osc2.sawtooth, p.osc2.fine, p.osc2.level) = (127, 58, 100);
            let f = &mut p.osc_filter1;
            (f.freq, f.q, f.breath_mod, f.sweep_depth, f.sweep_time) = (48, 24, 127, 84, 24);
        }),
        sound("Warm Pad", |p| {
            (p.osc1.triangle, p.osc1.sawtooth) = (90, 60);
            (p.osc2.triangle, p.osc2.fine, p.osc2.level) = (127, 72, 80);
            p.osc_filter1.freq = 54;
            chorus(p, 60);
            (p.reverb.time, p.reverb.level) = (48, 60);
        }),
        sound("Reed", |p| {
            (p.osc1.triangle, p.osc1.square, p.osc1.pulse_width) = (0, 127, 30);
            let f = &mut p.osc_filter1;
            (f.mode, f.freq, f.q) = (BAND_PASS, 76, 40);
        }),
        sound("Sub Bass", |p| {
            (p.osc1.octave, p.osc1.triangle, p.osc1.square) = (63, 0, 127);
            p.osc_filter1.freq = 44;
            p.reverb.level = 0;
        }),
        sound("Octave Lead", |p| {
            (p.osc1.triangle, p.osc1.sawtooth) = (0, 127);
            (p.osc2.octave, p.osc2.square, p.osc2.level) = (65, 127, 70);
            p.osc_filter1.freq = 66;
        }),
        sound("Fifth Lead", |p| {
            (p.osc1.triangle, p.osc1.sawtooth) = (0, 127);
            (p.osc2.semitone, p.osc2.sawtooth, p.osc2.level) = (71, 127, 76);
            p.osc_filter1.freq = 62;
        }),
        sound("Wah Lead", |p| {
            (p.osc1.triangle, p.osc1.sawtooth) = (0, 127);
            let f = &mut p.osc_filter1;
            (f.freq, f.q, f.lfo_freq, f.lfo_depth) = (58, 70, 50, 40);
        }),
        sound("PWM Strings", |p| {
            (p.osc1.triangle, p.osc1.square) = (0, 127);
            (p.osc1.pwm_freq, p.osc1.pwm_depth) = (40, 60);
            (
                p.osc2.square,
                p.osc2.pwm_freq,
                p.osc2.pwm_depth,
                p.osc2.level,
            ) = (127, 52, 50, 80);
            chorus(p, 50);
        }),
        sound("Echo Lead", |p| {
            (p.osc1.triangle, p.osc1.square, p.osc1.sawtooth) = (40, 80, 80);
            p.osc_filter1.freq = 68;
            echo(p, 60);
        }),
    ]
}

/// The designed sounds plus two variations of each (brighter, darker),
/// then empty slots: a full set of 100.
pub fn patches() -> Vec<Patch> {
    let base = sounds();
    let mut out: Vec<Patch> = base.clone();
    for (suffix, delta) in [(" Bright", 14i16), (" Dark", -14)] {
        for p in &base {
            let mut v = p.clone();
            let name = format!("{}{suffix}", p.name());
            v.set_name(&name).expect("sample names fit");
            let f = &mut v.osc_filter1;
            f.freq = (f.freq as i16 + delta).clamp(36, 124) as u8;
            out.push(v);
        }
    }
    while out.len() < NUM_PATCHES {
        out.push(edit::blank_patch(&base[0]));
    }
    for (slot, p) in out.iter_mut().enumerate() {
        p.internal_num = user_to_internal(slot as u8).unwrap_or(0);
    }
    out
}

/// The sample patch named `name`.
pub fn find(name: &str) -> Option<Patch> {
    patches().into_iter().find(|p| p.name() == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_set_of_named_sounds() {
        let set = patches();
        assert_eq!(set.len(), NUM_PATCHES);
        assert_eq!(set[0].name(), "Saw Lead");
        assert_eq!(set[12].name(), "Saw Lead Bright");
        let bank = crate::Bank::from_patches(set.clone());
        assert!(!bank.is_free(35));
        assert!(bank.is_free(36));
        // Every sample survives a round trip through sysex.
        for p in &set {
            assert_eq!(&Patch::decode(&p.to_bytes()), p);
        }
        for (_, patch) in DEMO_GIG {
            assert!(find(patch).is_some(), "{patch}");
        }
    }
}
