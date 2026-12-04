//! RetroBat's save tree, read from the frontend's own layout.
//!
//! RetroBat is a Windows emulation frontend (EmulationStation plus a bundled
//! set of emulators). It is the Windows counterpart of the EmuDeck and
//! RetroDECK trees [`crate::roots`] already reaches, and it has the same
//! problem: the emulators it ships are its own copies, so none of the
//! catalogue's templates in [`crate::emulators`] expand to where they really
//! save. A RetroBat user who adds PCSX2 by hand gets an empty folder box and
//! has to go looking.
//!
//! What makes it worth reading rather than guessing is that the layout is
//! deterministic:
//!
//! ```text
//! <RetroBat>\saves\<system>\                  the libretro cores' own files
//! <RetroBat>\saves\<system>\<emulator>\...    one folder per standalone emulator
//! ```
//!
//! So the folder name under a system IS the emulator, which is the join this
//! module needs: map it to a catalogue id and the save arrives with the right
//! process names attached, which is what the running-game veto keys on.
//!
//! Three details of the tree decide the shape of the walk:
//!
//! 1. **RetroBat creates a folder for every system it supports**, played or
//!    not, so the overwhelming majority are empty. Offering those would bury
//!    the Library in a couple of hundred phantoms, hence the
//!    [`emulators::has_any_file`] gate on every candidate.
//! 2. **Save states already live in folders of their own** (`sstates`,
//!    `states`). They are skipped rather than filtered by extension: a state
//!    is rewritten on every quicksave, and sweeping them in would cut a new
//!    version of the whole system each time.
//! 3. **One emulator spans many systems.** RetroArch writes into every
//!    `saves\<system>`, so the slug carries the system: `emu-retroarch-snes`,
//!    not one row that thirty folders fight over. It is the same reasoning
//!    [`emulators::split_per_title`] uses for the Switch, and for the same
//!    reason both halves of the slug are *folder* names rather than anything
//!    the user typed: both machines compute it identically or they never pair.
//!
//! The suffix goes on unconditionally, even where an emulator appears under a
//! single system today. Making it conditional would mean the slug depended on
//! what else happened to be installed, and two machines with different system
//! sets would then disagree about what to call the same save.
//!
//! The emulator half is the catalogue id rather than the folder, because a
//! fork renamed between RetroBat versions must not change the slug: a tree
//! with `naomi\reicast` and one with `naomi\flycast` hold the same saves, and
//! keying on the folder would stop the two machines pairing. The cost is that
//! several folders can map to one id, which [`dedupe`] resolves.
//!
//! # What this does not reach
//!
//! Some emulators keep their saves somewhere this walk cannot reach, and they
//! are left to the catalogue's own templates rather than special-cased here:
//! `saves\dolphin\User\{GC,Wii}` and the yuzu line's `saves\switch\nand` are
//! keyed by emulator instead of system, and Dolphin's per-system folders are
//! an emulated NAND holding the installed titles beside the saves (see
//! [`EMULATOR_IDS`]). Both want per-title saves, which is its own change.

use std::path::{Path, PathBuf};

use crate::emulators;
use crate::manifest::Os;
use crate::roots;

/// A save folder found in a RetroBat tree, already tied to a catalogue entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetroBatSave {
    /// Catalogue id of the emulator that writes here, e.g. `pcsx2`.
    pub emulator_id: &'static str,
    /// RetroBat's name for the system, e.g. `ps2`. Lower case, as the folder
    /// names it.
    pub system: String,
    pub path: PathBuf,
}

impl RetroBatSave {
    /// The slug both machines compute for this folder.
    pub fn slug(&self) -> String {
        format!("emu-{}-{}", self.emulator_id, self.system)
    }

    /// What the Library shows, e.g. `PCSX2 — ps2`.
    pub fn display_name(&self) -> String {
        match emulators::find(self.emulator_id) {
            Some(def) => format!("{} — {}", def.display_name, self.system),
            None => self.system.clone(),
        }
    }
}

/// Subfolders of a system that are not saves. `sstates`/`states` are save
/// states (see the module docs); the rest are caches and artwork the emulators
/// drop beside them.
const NOT_SAVES: &[&str] = &[
    "sstates",
    "states",
    "covers",
    "artwork",
    "textures",
    "screenshots",
    "cheats",
];

/// Folders that belong to something other than the emulator that owns the
/// tree, and are skipped at both levels of the walk.
///
/// These are not hypothetical: a `saves` folder is exactly the kind of thing
/// people point a sync tool at, and the tool leaves its bookkeeping behind.
/// Syncthing's `.stfolder` sits at the top of the tree, and on a Synology
/// share `@eaDir` appears next to nearly every folder — one real tree had
/// 2,531 of them. Without this, `.stfolder` is offered as a save of its own
/// (the marker file inside is enough to pass [`emulators::has_direct_file`]).
///
/// The test is the first character rather than a list of names, because the
/// three conventions are what the names have in common: `.` for a hidden
/// folder, `@` and `#` for the NAS caches and recycle bins that
/// [`crate::steam`] skips for the same reason.
fn is_foreign_folder(name: &str) -> bool {
    name.starts_with('.') || name.starts_with('@') || name.starts_with('#')
}

/// RetroBat's emulator folder names, mapped to catalogue ids.
///
/// The left-hand side is what RetroBat calls the emulator in `es_systems.cfg`
/// and names the folder after; the right-hand side is [`emulators::CATALOG`].
/// Several of RetroBat's emulators are forks that save in the same shape, so
/// they share one entry: the 3DS forks all write Citra's tree, and `reicast`
/// is Flycast under its old name.
///
/// Dolphin is absent on purpose, and is the clearest case for the rule: it
/// has two folders under a system and neither is a save folder.
/// `saves\<system>\dolphin` holds its save states and thumbnails
/// (`<title> [ID].s01`, `.s01.png`, `.txt`), which detail 2 of the module docs
/// gives the reason for skipping. `saves\<system>\dolphin-emu\User` looks like
/// the answer and is not: for Wii it contains an emulated NAND, where a
/// title's save is at `Wii\title\<hi>\<lo>\data` but the title *itself* is at
/// `...\content` as `.app` files. One real tree had 208 entries of save data
/// under 341 of installed WiiWare and Virtual Console titles, plus 183 of
/// shared content. Pinning the folder would sync the games to get the saves,
/// and a save has no way to exclude part of its own tree —
/// `State::excluded_paths` filters candidates, not the backup walk.
///
/// Dolphin wants per-title saves, the way the Switch gets them from
/// [`emulators::split_per_title`], which is its own change rather than a line
/// in this table.
///
/// Emulators with no catalogue entry are deliberately absent rather than
/// guessed at: without process names the save would be offered with no
/// running-game veto behind it, which is worse than not offering it.
const EMULATOR_IDS: &[(&str, &str)] = &[
    ("azahar", "citra"),
    ("azahar-plus", "citra"),
    ("cemu", "cemu"),
    ("citra", "citra"),
    ("citron", "citron"),
    ("duckstation", "duckstation"),
    ("eden", "eden"),
    ("flycast", "flycast"),
    ("lime3ds", "citra"),
    ("mandarine", "citra"),
    ("melonds", "melonds"),
    ("mgba", "mgba"),
    ("pcsx2", "pcsx2"),
    ("pcsx2-16", "pcsx2"),
    ("pcsx2x6", "pcsx2"),
    ("ppsspp", "ppsspp"),
    ("project64", "project64"),
    ("reicast", "flycast"),
    ("rpcs3", "rpcs3"),
    ("ryujinx", "ryujinx"),
    ("shadps4", "shadps4"),
    ("sudachi", "sudachi"),
    ("vita3k", "vita3k"),
    ("xemu", "xemu"),
    ("xemu-chihiro", "xemu"),
    ("yuzu", "yuzu"),
];

/// The catalogue id for one of RetroBat's emulator folder names.
fn emulator_id(folder: &str) -> Option<&'static str> {
    let name = folder.to_lowercase();
    EMULATOR_IDS
        .iter()
        .find(|(retrobat, _)| *retrobat == name)
        .map(|(_, id)| *id)
}

/// Every RetroBat install this machine can see.
///
/// RetroBat is portable, so there is no registry key and no fixed path to
/// expand: it is wherever the user unpacked it. The probe asks for the folder
/// by name under each root [`roots::game_install_roots`] already knows, which
/// is two stat calls apiece and nothing else. Listing those roots to catch an
/// install whose folder was renamed would cost a `read_dir` of Program Files
/// on every scan, for a case the installer does not produce; someone who has
/// renamed theirs can still add it by hand.
///
/// Network drives stay out, for the reason that function gives: a disconnected
/// share costs seconds per call.
pub fn install_roots(os: Os) -> Vec<PathBuf> {
    if os != Os::Windows {
        return Vec::new();
    }
    let mut out = Vec::new();
    for root in roots::game_install_roots(os) {
        push_if_install(&mut out, root.join("RetroBat"));
    }
    out
}

/// `retrobat.ini` beside a `saves` folder is the install. Both are required:
/// the ini alone is also what a backup of one looks like.
fn push_if_install(out: &mut Vec<PathBuf>, dir: PathBuf) {
    if out.contains(&dir) {
        return;
    }
    if dir.join("retrobat.ini").is_file() && dir.join("saves").is_dir() {
        out.push(dir);
    }
}

/// The save folders in every RetroBat install on this machine.
pub fn save_dirs(os: Os) -> Vec<RetroBatSave> {
    install_roots(os)
        .iter()
        .flat_map(|root| saves_in(&root.join("saves")))
        .collect()
}

/// Walk one `saves` tree. Split out so the tests can build one on disk.
pub fn saves_in(saves: &Path) -> Vec<RetroBatSave> {
    let Ok(systems) = std::fs::read_dir(saves) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for system in systems.flatten() {
        if !system.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let name = system.file_name().to_string_lossy().to_lowercase();
        if NOT_SAVES.contains(&name.as_str()) || is_foreign_folder(&name) {
            continue;
        }
        collect_system(&mut out, &name, &system.path());
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    dedupe(out)
}

/// Keep one folder per slug.
///
/// Two folders under one system can map to the same catalogue id — a tree
/// upgraded across RetroBat versions keeps the old fork's folder beside the
/// new one, so `ps2\pcsx2` and `ps2\pcsx2-16`, or all four 3DS forks under
/// `3ds`, can be present at once. In every tree seen so far the leftovers are
/// empty and [`emulators::has_any_file`] has already dropped them, so this is
/// the guard rather than the common path.
///
/// Offering both is not an option: `(game_slug, label)` is unique
/// server-side, so two rows with one slug would overwrite each other's
/// versions. Dropping the later one costs at worst a folder the user can
/// still add by hand, which is the better of the two failure modes. Order is
/// by path, so both machines drop the same one.
fn dedupe(saves: Vec<RetroBatSave>) -> Vec<RetroBatSave> {
    let mut seen = Vec::new();
    saves
        .into_iter()
        .filter(|save| {
            let slug = save.slug();
            if seen.contains(&slug) {
                return false;
            }
            seen.push(slug);
            true
        })
        .collect()
}

/// One `saves\<system>` folder: the libretro cores' loose files, then a
/// candidate per standalone emulator under it.
fn collect_system(out: &mut Vec<RetroBatSave>, system: &str, dir: &Path) {
    if emulators::has_direct_file(dir) {
        out.push(RetroBatSave {
            emulator_id: "retroarch",
            system: system.to_string(),
            path: dir.to_path_buf(),
        });
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let folder = entry.file_name().to_string_lossy().to_lowercase();
        if NOT_SAVES.contains(&folder.as_str()) || is_foreign_folder(&folder) {
            continue;
        }
        let Some(id) = emulator_id(&folder) else {
            continue;
        };
        let path = entry.path();
        if !emulators::has_any_file(&path) {
            continue;
        }
        out.push(RetroBatSave {
            emulator_id: id,
            system: system.to_string(),
            path,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"x").unwrap();
    }

    #[test]
    fn maps_emulator_folders_to_catalogue_ids() {
        assert_eq!(emulator_id("pcsx2"), Some("pcsx2"));
        assert_eq!(emulator_id("PCSX2"), Some("pcsx2"));
        assert_eq!(emulator_id("azahar"), Some("citra"));
        assert_eq!(emulator_id("reicast"), Some("flycast"));
        assert_eq!(emulator_id("kega-fusion"), None);
    }

    #[test]
    fn every_mapped_id_is_in_the_catalogue() {
        for (retrobat, id) in EMULATOR_IDS {
            assert!(
                emulators::find(id).is_some(),
                "{retrobat} maps to {id}, which the catalogue does not have"
            );
        }
    }

    #[test]
    fn the_slug_carries_the_system() {
        let save = RetroBatSave {
            emulator_id: "retroarch",
            system: "snes".into(),
            path: PathBuf::from("/x"),
        };
        assert_eq!(save.slug(), "emu-retroarch-snes");
    }

    #[test]
    fn finds_both_loose_files_and_emulator_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let saves = tmp.path().join("saves");
        write(&saves.join("snes").join("game.srm"));
        write(&saves.join("ps2").join("pcsx2").join("memcards").join("a.ps2"));

        let found = saves_in(&saves);
        let slugs: Vec<String> = found.iter().map(RetroBatSave::slug).collect();
        assert!(slugs.contains(&"emu-retroarch-snes".to_string()));
        assert!(slugs.contains(&"emu-pcsx2-ps2".to_string()));
    }

    #[test]
    fn skips_state_folders_and_empty_systems() {
        let tmp = tempfile::tempdir().unwrap();
        let saves = tmp.path().join("saves");
        write(&saves.join("ps2").join("pcsx2").join("sstates").join("s.p2s"));
        // RetroBat creates one of these per supported system, played or not.
        std::fs::create_dir_all(saves.join("atari2600")).unwrap();

        let found = saves_in(&saves);
        assert!(
            found.iter().all(|s| s.system != "atari2600"),
            "an empty system folder was offered"
        );
        assert!(
            found.iter().all(|s| !s.path.ends_with("sstates")),
            "save states were offered as a save"
        );
    }

    /// Both at the top of the tree, where Syncthing puts its marker, and
    /// under a system, where Synology puts one cache per folder.
    #[test]
    fn skips_folders_belonging_to_sync_tools_and_nas_shares() {
        let tmp = tempfile::tempdir().unwrap();
        let saves = tmp.path().join("saves");
        write(&saves.join(".stfolder").join("syncthing-folder-aaa033.txt"));
        write(&saves.join("n64").join("@eaDir").join("x@SynoEAStream"));
        write(&saves.join("n64").join("game.srm"));

        let found = saves_in(&saves);
        assert_eq!(
            found.iter().map(RetroBatSave::slug).collect::<Vec<_>>(),
            vec!["emu-retroarch-n64"],
            "a sync or NAS folder was offered as a save"
        );
    }

    /// Dolphin has two folders under a system and neither is a save folder:
    /// `dolphin` holds save states, and `dolphin-emu\User\Wii` is an emulated
    /// NAND whose `content` folders are the installed WiiWare titles. Offering
    /// either would sync a quicksave or a game library.
    #[test]
    fn leaves_dolphins_states_and_emulated_nand_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let saves = tmp.path().join("saves");
        let nand = saves
            .join("wii")
            .join("dolphin-emu")
            .join("User")
            .join("Wii")
            .join("title")
            .join("00010001")
            .join("44574641");
        write(&nand.join("data").join("banner.bin"));
        write(&nand.join("content").join("00000000.app"));
        let states = saves.join("wii").join("dolphin");
        write(&states.join("a boy and his blob [SBLE5G].s01"));
        write(&states.join("a boy and his blob [SBLE5G].s01.png"));

        assert!(
            saves_in(&saves).is_empty(),
            "a save-state folder or an emulated NAND was offered as a save"
        );
    }

    /// An upgraded tree keeps the old fork's folder beside the new one. Both
    /// map to one catalogue id, and two rows cannot share a slug.
    #[test]
    fn keeps_one_folder_per_slug() {
        let tmp = tempfile::tempdir().unwrap();
        let saves = tmp.path().join("saves");
        write(&saves.join("ps2").join("pcsx2").join("a.ps2"));
        write(&saves.join("ps2").join("pcsx2-16").join("b.ps2"));

        let found = saves_in(&saves);
        assert_eq!(found.len(), 1, "two saves were offered under one slug");
        assert!(
            found[0].path.ends_with("pcsx2"),
            "the kept folder should be the first by path, on both machines"
        );
    }

    #[test]
    fn an_emulator_with_no_catalogue_entry_is_left_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let saves = tmp.path().join("saves");
        write(&saves.join("snes").join("snes9x").join("game.srm"));

        let found = saves_in(&saves);
        assert!(
            found.iter().all(|s| !s.path.ends_with("snes9x")),
            "an emulator with no process names was offered anyway"
        );
    }
}
