//! Setlists: named, ordered lists of patches to play through on stage.
//!
//! Each entry holds its own copy of a patch (so editing the Patch Library or
//! the Current Patch Set never changes a setlist) and an optional song name.
//! Picking an entry sends its patch to the EWI's edit buffer; nothing is
//! stored on the EWI.
//!
//! Saved in the library folder's `Setlists/` folder: `<name>.syx` holds the
//! patches in order (an ordinary patch file other tools can read) and
//! `<name>.txt` the song names, one line per entry (left out when no entry
//! has one). Every change is written to disk immediately; without a library
//! folder the setlists live in memory only.

use std::path::{Path, PathBuf};

use crate::error::Error;
use crate::patch::Patch;
use crate::patch_set;

pub const SETLISTS_DIR: &str = "Setlists";

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub patch: Patch,
    /// The song it's for; empty for none.
    pub song: String,
}

impl Entry {
    pub fn new(patch: Patch) -> Self {
        Self {
            patch,
            song: String::new(),
        }
    }

    /// What to show for the entry: the song, else the patch name.
    pub fn title(&self) -> String {
        if self.song.trim().is_empty() {
            self.patch.name()
        } else {
            self.song.trim().to_string()
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Setlist {
    pub name: String,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Default)]
pub struct Setlists {
    dir: Option<PathBuf>,
    lists: Vec<Setlist>,
}

/// Why `name` can't be a setlist's name (it becomes a file name), if it can't.
pub fn check_name(name: &str) -> Result<(), Error> {
    let bad = |why: &str| Err(Error::InvalidName(why.into()));
    let n = name.trim();
    if n.is_empty() {
        return bad("a setlist needs a name");
    }
    if n.chars().count() > 64 {
        return bad("setlist names can be at most 64 characters");
    }
    if n.starts_with('.')
        || n.chars()
            .any(|c| "/\\:*?\"<>|".contains(c) || c.is_control())
    {
        return bad("setlist names can't start with . or contain / \\ : * ? \" < > |");
    }
    Ok(())
}

impl Setlists {
    /// Load every setlist in `library`'s `Setlists` folder, by name.
    pub fn load(library: Option<&Path>) -> Result<Self, Error> {
        let mut s = Self {
            dir: library.map(|l| l.join(SETLISTS_DIR)),
            lists: Vec::new(),
        };
        let Some(dir) = &s.dir else { return Ok(s) };
        let entries = match std::fs::read_dir(dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(s),
            Err(e) => return Err(e.into()),
        };
        for file in entries.flatten() {
            let path = file.path();
            if path.extension().and_then(|e| e.to_str()) != Some("syx") {
                continue;
            }
            let Some(name) = path.file_stem().and_then(|n| n.to_str()) else {
                continue;
            };
            let patches = patch_set::parse_syx(&std::fs::read(&path)?)?;
            let songs = std::fs::read_to_string(path.with_extension("txt")).unwrap_or_default();
            let mut songs = songs.lines();
            let entries = patches
                .into_iter()
                .map(|patch| Entry {
                    patch,
                    song: songs.next().unwrap_or_default().trim().to_string(),
                })
                .collect();
            s.lists.push(Setlist {
                name: name.to_string(),
                entries,
            });
        }
        s.lists.sort_by_key(|l| l.name.to_lowercase());
        Ok(s)
    }

    /// Setlists that are never saved.
    pub fn in_memory() -> Self {
        Self::default()
    }

    pub fn lists(&self) -> &[Setlist] {
        &self.lists
    }

    pub fn get(&self, list: usize) -> Option<&Setlist> {
        self.lists.get(list)
    }

    /// The index of the setlist called `name`.
    pub fn find(&self, name: &str) -> Option<usize> {
        self.lists.iter().position(|l| l.name == name)
    }

    fn taken(&self, name: &str, except: Option<usize>) -> bool {
        self.lists
            .iter()
            .enumerate()
            .any(|(i, l)| Some(i) != except && l.name.eq_ignore_ascii_case(name))
    }

    /// Make an empty setlist; returns its index.
    pub fn create(&mut self, name: &str) -> Result<usize, Error> {
        let name = name.trim();
        check_name(name)?;
        if self.taken(name, None) {
            return Err(Error::InvalidName(format!(
                "there is already a setlist called {name}"
            )));
        }
        self.lists.push(Setlist {
            name: name.into(),
            entries: Vec::new(),
        });
        self.store(self.lists.len() - 1)?;
        self.sort();
        Ok(self.find(name).unwrap_or(0))
    }

    /// Rename a setlist; returns its new index (the lists stay sorted).
    pub fn rename(&mut self, list: usize, name: &str) -> Result<usize, Error> {
        let name = name.trim();
        check_name(name)?;
        if self.taken(name, Some(list)) {
            return Err(Error::InvalidName(format!(
                "there is already a setlist called {name}"
            )));
        }
        let Some(l) = self.lists.get_mut(list) else {
            return Ok(list);
        };
        let old = std::mem::replace(&mut l.name, name.into());
        self.store(list)?;
        if !old.eq_ignore_ascii_case(name) {
            self.remove_files(&old)?;
        }
        self.sort();
        Ok(self.find(name).unwrap_or(0))
    }

    pub fn delete(&mut self, list: usize) -> Result<(), Error> {
        if list < self.lists.len() {
            let l = self.lists.remove(list);
            self.remove_files(&l.name)?;
        }
        Ok(())
    }

    pub fn add(&mut self, list: usize, patch: Patch) -> Result<(), Error> {
        self.change(list, |l| l.entries.push(Entry::new(patch)))
    }

    pub fn remove(&mut self, list: usize, entry: usize) -> Result<(), Error> {
        self.change(list, |l| {
            if entry < l.entries.len() {
                l.entries.remove(entry);
            }
        })
    }

    /// Move an entry to position `to` (counted after taking it out).
    pub fn move_entry(&mut self, list: usize, from: usize, to: usize) -> Result<(), Error> {
        self.change(list, |l| {
            if from < l.entries.len() {
                let e = l.entries.remove(from);
                l.entries.insert(to.min(l.entries.len()), e);
            }
        })
    }

    pub fn set_song(&mut self, list: usize, entry: usize, song: &str) -> Result<(), Error> {
        // One line per entry in the .txt file.
        let song = song.replace(['\r', '\n'], " ").trim().to_string();
        self.change(list, |l| {
            if let Some(e) = l.entries.get_mut(entry) {
                e.song = song;
            }
        })
    }

    fn change(&mut self, list: usize, f: impl FnOnce(&mut Setlist)) -> Result<(), Error> {
        let Some(l) = self.lists.get_mut(list) else {
            return Ok(());
        };
        f(l);
        self.store(list)
    }

    fn sort(&mut self) {
        self.lists.sort_by_key(|l| l.name.to_lowercase());
    }

    fn remove_files(&self, name: &str) -> Result<(), Error> {
        let Some(dir) = &self.dir else { return Ok(()) };
        for ext in ["syx", "txt"] {
            match std::fs::remove_file(dir.join(format!("{name}.{ext}"))) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        Ok(())
    }

    /// Write one setlist to disk, each file replaced only once the new one
    /// is complete.
    fn store(&self, list: usize) -> Result<(), Error> {
        let (Some(dir), Some(l)) = (&self.dir, self.lists.get(list)) else {
            return Ok(());
        };
        std::fs::create_dir_all(dir)?;
        let write = |ext: &str, bytes: &[u8]| -> Result<(), Error> {
            let path = dir.join(format!("{}.{ext}", l.name));
            let tmp = dir.join(format!(".{}.{ext}.tmp", l.name));
            std::fs::write(&tmp, bytes)?;
            std::fs::rename(&tmp, &path)?;
            Ok(())
        };
        let syx: Vec<u8> = l.entries.iter().flat_map(|e| e.patch.to_bytes()).collect();
        write("syx", &syx)?;
        if l.entries.iter().any(|e| !e.song.is_empty()) {
            let text: String = l.entries.iter().map(|e| format!("{}\n", e.song)).collect();
            write("txt", text.as_bytes())?;
        } else {
            match std::fs::remove_file(dir.join(format!("{}.txt", l.name))) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        Ok(())
    }
}

/// The EWI slots the setlist has stored patches in, so it can reuse them
/// for other edited entries. A slot counts as the setlist's only while it
/// still holds the patch name stored there; once the player puts something
/// else in it, it is theirs again. Saved as `Setlists/ewi-slots.txt`, one
/// `slot<TAB>name` line each.
#[derive(Debug, Default)]
pub struct SlotLedger {
    file: Option<PathBuf>,
    slots: Vec<(usize, String)>,
}

pub const SLOTS_FILE: &str = "ewi-slots.txt";

impl SlotLedger {
    pub fn load(library: Option<&Path>) -> Self {
        let file = library.map(|l| l.join(SETLISTS_DIR).join(SLOTS_FILE));
        let text = file
            .as_ref()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .unwrap_or_default();
        let slots = text
            .lines()
            .filter_map(|l| {
                let (slot, name) = l.split_once('\t')?;
                Some((
                    slot.parse().ok().filter(|&n| n < crate::NUM_PATCHES)?,
                    name.to_string(),
                ))
            })
            .collect();
        Self { file, slots }
    }

    /// Where to store a patch that isn't on the EWI: the highest free slot
    /// (see [`crate::Bank::is_free`]), else the highest slot the setlist
    /// stored in that still holds what it stored, preferring one whose patch
    /// isn't in `keep` (the setlist being played). None when there's
    /// neither: the player's own patches are never overwritten.
    pub fn pick(&self, bank: &crate::Bank, keep: &[Patch]) -> Option<usize> {
        if let Some(slot) = (0..crate::NUM_PATCHES).rev().find(|&s| bank.is_free(s)) {
            return Some(slot);
        }
        let mut ours: Vec<usize> = self
            .slots
            .iter()
            .filter(|(slot, name)| bank.get(*slot).is_some_and(|p| p.name() == *name))
            .map(|(slot, _)| *slot)
            .collect();
        ours.sort_unstable_by(|a, b| b.cmp(a));
        let needed = |slot: &usize| {
            bank.get(*slot)
                .is_some_and(|p| keep.iter().any(|k| k.same_sound(p)))
        };
        ours.iter()
            .find(|s| !needed(s))
            .or_else(|| ours.first())
            .copied()
    }

    /// Note that the setlist stored `name` in `slot`.
    pub fn record(&mut self, slot: usize, name: &str) -> Result<(), Error> {
        self.slots.retain(|(s, _)| *s != slot);
        self.slots.push((slot, name.to_string()));
        let Some(file) = &self.file else {
            return Ok(());
        };
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text: String = self
            .slots
            .iter()
            .map(|(s, n)| format!("{s}\t{n}\n"))
            .collect();
        std::fs::write(file, text)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(name: &str) -> Patch {
        let mut p = Patch::decode(&[0; crate::PATCH_LEN]);
        p.set_name(name).unwrap();
        p
    }

    #[test]
    fn names_must_make_good_file_names() {
        assert!(check_name("Friday gig").is_ok());
        for bad in ["", "  ", "a/b", "a:b", ".hidden", &"x".repeat(65)] {
            assert!(check_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn saved_and_loaded_with_songs_in_order() {
        let lib = tempfile::tempdir().unwrap();
        let mut s = Setlists::load(Some(lib.path())).unwrap();
        let gig = s.create("Gig").unwrap();
        s.add(gig, patch("Lead")).unwrap();
        s.add(gig, patch("Pad")).unwrap();
        s.add(gig, patch("Brass")).unwrap();
        s.set_song(gig, 1, "Moondance\n").unwrap();
        s.move_entry(gig, 2, 0).unwrap(); // Brass first
        let a = s.create("Another").unwrap();
        assert_eq!(a, 0, "kept sorted by name");

        let back = Setlists::load(Some(lib.path())).unwrap();
        let names: Vec<_> = back.lists().iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Another", "Gig"]);
        let gig = &back.lists()[1];
        let titles: Vec<_> = gig.entries.iter().map(Entry::title).collect();
        assert_eq!(titles, ["Brass", "Lead", "Moondance"]);
        assert_eq!(gig.entries[2].patch.name(), "Pad");
        assert!(back.lists()[0].entries.is_empty());
    }

    #[test]
    fn rename_and_delete_move_the_files() {
        let lib = tempfile::tempdir().unwrap();
        let dir = lib.path().join(SETLISTS_DIR);
        let mut s = Setlists::load(Some(lib.path())).unwrap();
        let i = s.create("Old").unwrap();
        s.add(i, patch("Lead")).unwrap();
        s.set_song(i, 0, "Tune").unwrap();
        assert!(s.create("old").is_err(), "names differ by more than case");
        let i = s.rename(i, "New").unwrap();
        assert!(!dir.join("Old.syx").exists() && !dir.join("Old.txt").exists());
        assert!(dir.join("New.syx").exists() && dir.join("New.txt").exists());
        // No songs left: no .txt.
        s.set_song(i, 0, "").unwrap();
        assert!(!dir.join("New.txt").exists());
        s.delete(i).unwrap();
        assert!(!dir.join("New.syx").exists());
        assert!(Setlists::load(Some(lib.path())).unwrap().lists().is_empty());
    }

    #[test]
    fn edited_patches_go_in_free_slots_from_the_top() {
        let mut bank = crate::Bank::from_patches((0..100u8).map(|n| {
            let mut p = patch(&format!("Mine {n}"));
            p.internal_num = crate::patch::user_to_internal(n).unwrap();
            p
        }));
        let mut ledger = SlotLedger::default();
        assert_eq!(ledger.pick(&bank, &[]), None, "never the player's patches");

        bank.set(40, patch(crate::bank::EMPTY_NAME));
        bank.set(70, patch(crate::bank::EMPTY_NAME));
        assert_eq!(ledger.pick(&bank, &[]), Some(70));

        // Both free slots used by the setlist: reuse one it stored, the one
        // the setlist being played doesn't need.
        bank.set(70, patch("Edited A"));
        bank.set(40, patch("Edited B"));
        ledger.record(70, "Edited A").unwrap();
        ledger.record(40, "Edited B").unwrap();
        assert_eq!(ledger.pick(&bank, &[patch("Edited A")]), Some(40));
        assert_eq!(ledger.pick(&bank, &[]), Some(70));

        // The player stored their own patch over 70: it's theirs now.
        bank.set(70, patch("Mine again"));
        assert_eq!(ledger.pick(&bank, &[]), Some(40));
        assert_eq!(bank.find(&patch("Edited B")), Some(40));
    }
}
