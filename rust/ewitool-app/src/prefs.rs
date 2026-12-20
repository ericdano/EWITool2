//! User preferences (port of `UserPrefs.java`), stored as `key=value` lines
//! in the OS config folder, e.g. `~/Library/Application Support/...` on
//! macOS or `%APPDATA%\...` on Windows.

use std::io;

use eframe::egui::{Color32, ThemePreference};
use std::path::{Path, PathBuf};

use crate::theme::{Look, MAX_CORNERS};

/// Text size choices offered in Preferences, in percent.
pub const TEXT_SIZES: [u32; 4] = [90, 100, 115, 130];
/// Setlist entry sizes: (prefs key, menu label, scale), as in Aerophone Editor.
pub const SETLIST_SIZES: [(&str, &str, f32); 4] = [
    ("small", "Small", 1.0),
    ("medium", "Medium", 1.25),
    ("large", "Large", 1.6),
    ("xlarge", "Extra Large", 2.0),
];

#[derive(Debug, Default)]
pub struct Prefs {
    look: Look,
    library: Option<PathBuf>,
    midi_in: Option<String>,
    midi_out: Option<String>,
    theme: ThemePreference,
    /// Patch Editor size in percent; `None` means the default.
    editor_size: Option<u32>,
    /// Look for a new version once a day (on for the real app; off in
    /// `in_memory` prefs, so tests never ask GitHub).
    check_updates: bool,
    /// The setlist panel is showing, and which setlist it shows.
    show_setlist: bool,
    setlist: Option<String>,
    /// Size of the setlist's entries: an index into [`SETLIST_SIZES`].
    setlist_size: usize,
    file: Option<PathBuf>,
}

/// The prefs file in the OS config folder for `org`/`app`.
fn settings_file(org: &str, app: &str) -> Option<PathBuf> {
    directories::ProjectDirs::from("com.github", org, app).map(|d| d.config_dir().join("prefs.txt"))
}

/// Copy `old` to `new` if there are settings at `old` and none at `new` yet.
/// Returns whether it copied.
fn migrate(old: &Path, new: &Path) -> io::Result<bool> {
    if new.exists() || !old.is_file() {
        return Ok(false);
    }
    if let Some(parent) = new.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(old, new)?;
    Ok(true)
}

/// Choices offered for the Patch Editor size, in percent.
pub const EDITOR_SIZES: [u32; 5] = [100, 125, 150, 175, 200];
pub const DEFAULT_EDITOR_SIZE: u32 = 200;

impl Prefs {
    pub fn load() -> Self {
        let file = settings_file("ericdano", "EWITool2");
        // Settings used to live in the original EWItool's folder; bring them
        // over the first time. The old file is left for the Java EWItool.
        if let (Some(new), Some(old)) = (&file, settings_file("ledhed2222", "EWItool")) {
            if let Err(e) = migrate(&old, new) {
                eprintln!("Couldn't copy settings from {}: {e}", old.display());
            }
        }
        let mut prefs = Self {
            file,
            check_updates: true,
            ..Self::default()
        };
        let text = prefs
            .file
            .as_ref()
            .and_then(|f| std::fs::read_to_string(f).ok());
        prefs.read(text.as_deref().unwrap_or(""));
        // iOS: always the app's own Documents folder (shown in the Files
        // app). Its path changes when the app is reinstalled, so a saved one
        // would go stale.
        #[cfg(target_os = "ios")]
        if let Some(home) = std::env::var_os("HOME") {
            let docs = PathBuf::from(home).join("Documents");
            let _ = std::fs::create_dir_all(&docs);
            prefs.library = Some(docs);
        }
        prefs
    }

    /// Apply the `key=value` lines of a prefs file.
    fn read(&mut self, text: &str) {
        let prefs = self;
        for line in text.lines() {
            match line.split_once('=') {
                Some(("library", v)) => prefs.library = Some(PathBuf::from(v)),
                Some(("midi_in", v)) => prefs.midi_in = Some(v.to_string()),
                Some(("midi_out", v)) => prefs.midi_out = Some(v.to_string()),
                Some(("theme", "dark")) => prefs.theme = ThemePreference::Dark,
                Some(("theme", "light")) => prefs.theme = ThemePreference::Light,
                Some(("editor_size", v)) => {
                    prefs.editor_size = v.parse().ok().filter(|n| EDITOR_SIZES.contains(n))
                }
                Some(("accent", v)) => prefs.look.accent = parse_hex_colour(v),
                Some(("corners", v)) => {
                    if let Ok(n) = v.parse::<u8>() {
                        prefs.look.corners = n.min(MAX_CORNERS);
                    }
                }
                Some(("text_size", v)) => {
                    if let Some(n) = v.parse().ok().filter(|n| TEXT_SIZES.contains(n)) {
                        prefs.look.text_scale = n as f32 / 100.0;
                    }
                }
                Some(("slider_fill", v)) => prefs.look.slider_fill = v != "0",
                Some(("check_updates", v)) => prefs.check_updates = v != "0",
                Some(("show_setlist", v)) => prefs.show_setlist = v != "0",
                Some(("setlist", v)) => prefs.setlist = Some(v.to_string()),
                Some(("setlist_size", v)) => {
                    if let Some(i) = SETLIST_SIZES.iter().position(|s| s.0 == v) {
                        prefs.setlist_size = i;
                    }
                }
                _ => {}
            }
        }
    }

    /// Preferences that are never saved, starting with `library` and no
    /// MIDI ports.
    pub fn in_memory(library: Option<PathBuf>) -> Self {
        Self {
            library,
            ..Self::default()
        }
    }

    /// The patch set library folder, if one is chosen and still exists.
    pub fn library(&self) -> Option<&Path> {
        self.library.as_deref().filter(|p| p.is_dir())
    }

    pub fn set_library(&mut self, dir: PathBuf) -> io::Result<()> {
        self.library = Some(dir);
        self.save()
    }

    pub fn midi_in(&self) -> Option<&str> {
        self.midi_in.as_deref()
    }

    pub fn midi_out(&self) -> Option<&str> {
        self.midi_out.as_deref()
    }

    pub fn set_midi_ports(
        &mut self,
        midi_in: Option<String>,
        midi_out: Option<String>,
    ) -> io::Result<()> {
        self.midi_in = midi_in;
        self.midi_out = midi_out;
        self.save()
    }

    pub fn show_setlist(&self) -> bool {
        self.show_setlist
    }

    pub fn set_show_setlist(&mut self, show: bool) -> io::Result<()> {
        self.show_setlist = show;
        self.save()
    }

    /// Scale of the setlist's entries (1.0 = Small).
    pub fn setlist_scale(&self) -> f32 {
        SETLIST_SIZES[self.setlist_size].2
    }

    pub fn setlist_size(&self) -> usize {
        self.setlist_size
    }

    pub fn set_setlist_size(&mut self, i: usize) -> io::Result<()> {
        self.setlist_size = i.min(SETLIST_SIZES.len() - 1);
        self.save()
    }

    pub fn setlist(&self) -> Option<&str> {
        self.setlist.as_deref()
    }

    pub fn set_setlist(&mut self, name: Option<String>) -> io::Result<()> {
        self.setlist = name;
        self.save()
    }

    pub fn check_updates(&self) -> bool {
        self.check_updates
    }

    pub fn set_check_updates(&mut self, on: bool) -> io::Result<()> {
        self.check_updates = on;
        self.save()
    }

    /// Dark, light, or follow the system (the default).
    pub fn theme(&self) -> ThemePreference {
        self.theme
    }

    pub fn set_theme(&mut self, theme: ThemePreference) -> io::Result<()> {
        self.theme = theme;
        self.save()
    }

    /// Patch Editor size in percent (default 200%).
    pub fn editor_size(&self) -> u32 {
        self.editor_size.unwrap_or(DEFAULT_EDITOR_SIZE)
    }

    pub fn set_editor_size(&mut self, percent: u32) -> io::Result<()> {
        self.editor_size = Some(percent);
        self.save()
    }

    /// Appearance settings (accent, corners, text size, slider fill).
    pub fn look(&self) -> Look {
        self.look
    }

    pub fn set_look(&mut self, look: Look) -> io::Result<()> {
        self.look = look;
        self.save()
    }

    fn save(&self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut text = String::new();
        if let Some(lib) = &self.library {
            text.push_str(&format!("library={}\n", lib.display()));
        }
        if let Some(p) = &self.midi_in {
            text.push_str(&format!("midi_in={p}\n"));
        }
        if let Some(p) = &self.midi_out {
            text.push_str(&format!("midi_out={p}\n"));
        }
        match self.theme {
            ThemePreference::Dark => text.push_str("theme=dark\n"),
            ThemePreference::Light => text.push_str("theme=light\n"),
            ThemePreference::System => {}
        }
        if let Some(n) = self.editor_size {
            text.push_str(&format!("editor_size={n}\n"));
        }
        if !self.check_updates {
            text.push_str("check_updates=0\n");
        }
        if self.show_setlist {
            text.push_str("show_setlist=1\n");
        }
        if let Some(n) = &self.setlist {
            text.push_str(&format!("setlist={n}\n"));
        }
        if self.setlist_size != 0 {
            let key = SETLIST_SIZES[self.setlist_size].0;
            text.push_str(&format!("setlist_size={key}\n"));
        }
        // Only settings changed from the defaults are written.
        let (look, default) = (self.look, Look::default());
        if let Some(c) = look.accent {
            text.push_str(&format!("accent={:02x}{:02x}{:02x}\n", c.r(), c.g(), c.b()));
        }
        if look.corners != default.corners {
            text.push_str(&format!("corners={}\n", look.corners));
        }
        if look.text_scale != default.text_scale {
            text.push_str(&format!(
                "text_size={}\n",
                (look.text_scale * 100.0).round()
            ));
        }
        if !look.slider_fill {
            text.push_str("slider_fill=0\n");
        }
        std::fs::write(file, text)
    }
}

/// Parse "rrggbb".
fn parse_hex_colour(s: &str) -> Option<Color32> {
    let n = u32::from_str_radix(s.trim(), 16)
        .ok()
        .filter(|_| s.trim().len() == 6)?;
    Some(Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn look_round_trips_through_the_prefs_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("prefs.txt");
        let look = Look {
            accent: Some(Color32::from_rgb(0x12, 0xA1, 0x8F)),
            corners: 3,
            text_scale: 1.15,
            slider_fill: false,
        };
        let mut prefs = Prefs {
            file: Some(file.clone()),
            ..Prefs::default()
        };
        prefs.set_look(look).unwrap();
        assert!(std::fs::read_to_string(&file)
            .unwrap()
            .contains("accent=12a18f"));

        let mut loaded = Prefs::default();
        loaded.read(&std::fs::read_to_string(&file).unwrap());
        assert_eq!(loaded.look, look);
    }

    #[test]
    fn old_settings_are_copied_once() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("ledhed2222/EWItool/prefs.txt");
        let new = dir.path().join("ericdano/EWITool2/prefs.txt");

        // Nothing to copy yet.
        assert!(!migrate(&old, &new).unwrap());
        assert!(!new.exists());

        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, "midi_in=New external device #2\n").unwrap();
        assert!(migrate(&old, &new).unwrap());
        assert_eq!(
            std::fs::read_to_string(&new).unwrap(),
            "midi_in=New external device #2\n"
        );
        assert!(old.exists(), "the old file stays for the Java EWItool");

        // Settings changed since then are never overwritten.
        std::fs::write(&new, "theme=dark\n").unwrap();
        assert!(!migrate(&old, &new).unwrap());
        assert_eq!(std::fs::read_to_string(&new).unwrap(), "theme=dark\n");
    }

    #[test]
    fn bad_colours_are_ignored() {
        assert_eq!(parse_hex_colour("zzzzzz"), None);
        assert_eq!(parse_hex_colour("fff"), None);
        assert_eq!(
            parse_hex_colour("ff8000"),
            Some(Color32::from_rgb(255, 128, 0))
        );
    }
}
