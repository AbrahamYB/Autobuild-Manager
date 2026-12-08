#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod builtin;
mod pictures;
mod save;

use base64::Engine;
use serde::Serialize;
use std::{
    collections::{HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri_plugin_updater::{Update, UpdaterExt};

#[derive(Serialize)]
struct Found {
    slots: Vec<Slot>,
    /// The folder was too big to search completely.
    partial: bool,
}

#[derive(Serialize)]
struct Slot {
    path: PathBuf,
    group: String, // the save folder it belongs to, as shown to the user
    name: String,
    modified: u64,
    picture: Option<String>,
}

#[derive(Serialize)]
struct Entry {
    index: usize,
    favorite: bool,
    parts: Vec<save::Part>,
    picture: Option<String>,
}

#[derive(Serialize)]
struct Blueprint {
    source: String, // a .cai path, or "builtin:<id>" (no Windows path starts like that)
    name: String,
    note: &'static str,
    parts: Vec<save::Part>,
}

fn data_url(mime: &str, bytes: Vec<u8>) -> String {
    format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}

fn millis(time: SystemTime) -> u128 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis())
}

fn subfolders(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect()
}

/// Never searched: copies the game or this app set aside, big folders that hold no saves, and Wine's drive links.
const SKIP: [&str; 19] = [
    "autobuild-backups", "save-backup", "save-tx", "temp", "romfs", "exefs", "shader-cache", "build-cache", "build-kit",
    "llvm", "node_modules", ".git", ".setup-temp", ".cache", ".cargo", ".rustup", ".gradle", ".npm", "dosdevices",
];
const MAX_DEPTH: usize = 12; // an emulator's slot is 8 folders below its own folder
const MAX_SEARCH: Duration = Duration::from_secs(15); // only a whole drive or user folder takes this long

struct Folder {
    /// As reached from the chosen folder, which may be through links: what the user is shown.
    shown: PathBuf,
    /// Where it really is: what is read and written, and what tells an emulator's save apart.
    real: PathBuf,
}

/// Linux setups link save folders together (EmuDeck on the Steam Deck does), so links are followed there.
fn resolve(path: &Path) -> PathBuf {
    if cfg!(unix) {
        fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    } else {
        path.to_path_buf()
    }
}

/// Every folder at or under `root` that holds a progress.sav, nearest first, and whether the search ran out of time.
fn save_folders(root: &Path) -> (Vec<Folder>, bool) {
    let top = resolve(root);
    let mut queue = VecDeque::from([(Folder { shown: root.to_path_buf(), real: top.clone() }, 0)]);
    let (mut found, mut seen, start) = (Vec::new(), HashSet::new(), Instant::now());
    while let Some((dir, depth)) = queue.pop_front() {
        if start.elapsed() > MAX_SEARCH {
            return (found, true);
        }
        // links can reach a folder twice, or lead in circles
        if !seen.insert(dir.real.clone()) {
            continue;
        }
        for entry in fs::read_dir(&dir.real).into_iter().flatten().flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            let link = cfg!(unix) && kind.is_symlink();
            if depth >= MAX_DEPTH || !(kind.is_dir() || link) {
                continue;
            }
            let name = entry.file_name();
            if SKIP.contains(&name.to_string_lossy().to_ascii_lowercase().as_str()) {
                continue;
            }
            let real = if link { resolve(&entry.path()) } else { entry.path() };
            // a link to a folder above the chosen one would search far outside it
            if link && (!real.is_dir() || top.starts_with(&real)) {
                continue;
            }
            queue.push_back((Folder { shown: dir.shown.join(name), real }, depth + 1));
        }
        if dir.real.join("progress.sav").is_file() {
            found.push(dir);
        }
    }
    (found, false)
}

/// Whether the path runs through these folders, one inside the other.
fn runs_through(path: &Path, folders: &[&str]) -> bool {
    let names: Vec<_> = path.components().map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase()).collect();
    names.windows(folders.len()).any(|w| w.iter().zip(folders).all(|(a, b)| a == b))
}

/// Ryujinx keeps each save twice, in folders `0` (committed) and `1` (working): the other copy of this slot.
fn twin(slot: &Path) -> Option<PathBuf> {
    if !runs_through(slot, &["bis", "user", "save"]) {
        return None;
    }
    let copy = slot.parent()?;
    let other = match copy.file_name()?.to_str()? {
        "0" => "1",
        "1" => "0",
        _ => return None,
    };
    let twin = copy.parent()?.join(other).join(slot.file_name()?);
    twin.join("progress.sav").is_file().then_some(twin)
}

/// The save folder a slot belongs to, relative to the chosen folder, with account ids cut short.
fn group_label(root: &Path, slot: &Path) -> String {
    // a progress.sav lying in the chosen folder itself has its parent outside it
    let shown = slot.parent().and_then(|p| p.strip_prefix(root).ok()).unwrap_or(Path::new(""));
    let names: Vec<String> = shown
        .components()
        .map(|c| {
            let name = c.as_os_str().to_string_lossy();
            if name.len() == 32 && name.bytes().all(|b| b.is_ascii_hexdigit()) {
                format!("{}…", &name[..8])
            } else {
                name.into_owned()
            }
        })
        .collect();
    if names.is_empty() {
        return "Chosen folder".into();
    }
    // every emulator save sits under the same folders, which only push the telling part out of view
    names.join("/").replace("nand/user/save/0000000000000000/", "").replace("bis/user/save/", "")
}

/// Save slots anywhere in a folder the user picked: the game folder, an emulator's, saves copied from a Switch.
fn find_slots(root: &Path) -> Found {
    let (mut folders, partial) = save_folders(root);
    // by the path shown: a linked folder keeps its place among its neighbours
    folders.sort_by(|a, b| a.shown.cmp(&b.shown));
    let slots = folders
        .into_iter()
        // of Ryujinx's two copies only `0` is listed; an import changes both
        .filter(|f| !(twin(&f.real).is_some() && f.real.parent().and_then(Path::file_name).is_some_and(|n| n == "1")))
        // a path that is not text cannot be handed to the window, and would fail the whole list
        .filter(|f| f.real.to_str().is_some())
        .filter_map(|Folder { shown, real: path }| {
            let modified = fs::metadata(path.join("progress.sav")).and_then(|m| m.modified()).ok()?;
            Some(Slot {
                group: group_label(root, &shown),
                name: shown.file_name()?.to_string_lossy().into_owned(),
                modified: millis(modified) as u64,
                picture: save::screenshot(&path).map(|jpeg| data_url("image/jpeg", jpeg)),
                path,
            })
        })
        .collect();
    Found { slots, partial }
}

/// The pictures the game drew, a few folders above the slot: <profile>/cache/0/icon on the PC port,
/// nand/user/save/cache/0000000000000000/icon on yuzu and its relatives.
fn picture_folder(slot: &Path) -> Option<PathBuf> {
    slot.ancestors()
        .flat_map(|a| ["0", "0000000000000000"].map(|id| a.join("cache").join(id).join("icon")))
        .find(|p| p.is_dir())
}

const EMULATORS: [&str; 8] = ["eden", "yuzu", "citron", "suyu", "sudachi", "torzu", "ryujinx", "ryujinx.ava"];

/// Lowercase file name of a program, from a path with either kind of separator (Wine and Proton report Windows ones).
fn program_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_ascii_lowercase()
}

/// Whether a running program is `wanted`: the program itself, its .exe, or an AppImage of it (Eden-Linux.AppImage).
fn is_program(name: &str, wanted: &str) -> bool {
    name.strip_suffix(".exe").unwrap_or(name) == wanted
        || name.strip_suffix(".appimage").is_some_and(|n| n.strip_prefix(wanted).is_some_and(|rest| !rest.starts_with(char::is_alphabetic)))
}

#[cfg(windows)]
fn running_programs() -> Result<Vec<String>, String> {
    use std::os::windows::process::CommandExt;
    let list = std::process::Command::new("tasklist")
        .arg("/NH")
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .map_err(|e| format!("cannot check whether the game is running: {e}"))?;
    let list = String::from_utf8_lossy(&list.stdout);
    Ok(list.lines().filter_map(|line| line.split_whitespace().next()).map(program_name).collect())
}

#[cfg(not(windows))]
fn running_programs() -> Result<Vec<String>, String> {
    let processes = fs::read_dir("/proc").map_err(|e| format!("cannot check whether the game is running: {e}"))?;
    let mut names = Vec::new();
    for process in processes.flatten().map(|p| p.path()) {
        // the first argument is the full program path; comm is a name cut at 15 bytes, which Wine sets to the .exe
        if let Ok(line) = fs::read(process.join("cmdline")) {
            let first = line.split(|&b| b == 0).next().unwrap_or_default();
            names.push(program_name(&String::from_utf8_lossy(first)));
        }
        if let Ok(comm) = fs::read_to_string(process.join("comm")) {
            names.push(program_name(comm.trim_end()));
        }
    }
    Ok(names)
}

/// Writing under a running game, or under a save the port has not finished swapping in, would be lost.
fn blocked(slot: &Path) -> Result<(), String> {
    let running = running_programs()?;
    let find = |wanted: &str| running.iter().find(|name| is_program(name, wanted));
    if find("totk").is_some() {
        return Err("Close the game first (totk is running).".into());
    }
    if runs_through(slot, &["nand", "user", "save"]) || runs_through(slot, &["bis", "user", "save"]) {
        if let Some(name) = EMULATORS.iter().find_map(|wanted| find(wanted)) {
            return Err(format!("Close the emulator first ({name} is running)."));
        }
    }
    let waiting = slot
        .ancestors()
        .flat_map(|a| subfolders(&a.join("save-tx")))
        .any(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("ready-")));
    if waiting {
        return Err("The game has a finished save it has not moved into place yet. Start it once, close it, then try again.".into());
    }
    Ok(())
}

#[tauri::command]
async fn pick_folder() -> Option<PathBuf> {
    rfd::AsyncFileDialog::new()
        .set_title("Choose a folder with your saves")
        .pick_folder()
        .await
        .map(|f| f.path().to_path_buf())
}

/// Saves entry `index` as a `.cai` file where the user says, and returns that file; `None` if they cancel.
#[tauri::command]
async fn export_entry(slot: PathBuf, index: usize, name: String) -> Result<Option<PathBuf>, String> {
    let cai = save::export(&slot, index)?;
    let Some(chosen) = rfd::AsyncFileDialog::new()
        .set_title("Save the blueprint")
        .add_filter("Autobuild blueprint", &["cai", "CAI"])
        .set_file_name(name)
        .save_file()
        .await
    else {
        return Ok(None);
    };
    let file = cai_path(chosen.path())?;
    fs::write(&file, cai).map_err(|e| format!("cannot save {}: {e}", file.display()))?;
    Ok(Some(file))
}

/// The dialog's choice, made to end in `.cai`: importing shows only such files, and no save file gets overwritten.
fn cai_path(chosen: &Path) -> Result<PathBuf, String> {
    if chosen.extension().is_some_and(|e| e.eq_ignore_ascii_case("cai")) {
        return Ok(chosen.to_path_buf());
    }
    let mut name = chosen.as_os_str().to_owned();
    name.push(".cai");
    let file = PathBuf::from(name);
    // the dialog asked about replacing the name as typed, not this one
    if file.exists() {
        return Err(format!("{} already exists. Choose another name.", file.display()));
    }
    Ok(file)
}

// (async): off the window's thread, which a long search or a slow drive would otherwise freeze
#[tauri::command(async)]
fn scan(folder: PathBuf) -> Result<Found, String> {
    let found = find_slots(&folder);
    if found.slots.is_empty() {
        return Err(if found.partial {
            "No saves found before the search gave up. Choose a folder closer to your saves.".into()
        } else {
            "No progress.sav found there. Choose a folder with your saves; unpack zipped ones first.".into()
        });
    }
    Ok(found)
}

#[tauri::command(async)]
fn load_slot(slot: PathBuf) -> Result<Vec<Entry>, String> {
    let pictures = picture_folder(&slot);
    Ok(save::read_slot(&slot)?
        .into_iter()
        .map(|e| {
            let picture = pictures.as_ref().filter(|_| e.picture >= 0).and_then(|dir| {
                let png = fs::read(dir.join(format!("Draft_{:03}.png", e.picture))).ok()?;
                Some(data_url("image/png", png))
            });
            Entry { index: e.index, favorite: e.favorite, parts: e.parts, picture }
        })
        .collect())
}

#[tauri::command]
async fn pick_blueprint() -> Result<Option<Blueprint>, String> {
    let file = rfd::AsyncFileDialog::new()
        .set_title("Choose a blueprint")
        .add_filter("Autobuild blueprint", &["cai", "CAI", "txt", "TXT"]) // Linux filters are case-sensitive
        .pick_file()
        .await;
    file.map(|file| open_blueprint(file.path().to_path_buf())).transpose()
}

/// A blueprint file by its path, picked or dropped on the window.
#[tauri::command]
fn open_blueprint(path: PathBuf) -> Result<Blueprint, String> {
    let (_, parts) = save::read_cai(&path)?;
    let name = path.file_name().ok_or("this is not a blueprint file")?.to_string_lossy().into_owned();
    Ok(Blueprint { source: path.to_string_lossy().into_owned(), name, note: "", parts })
}

#[tauri::command]
fn builtin_blueprints() -> Result<Vec<Blueprint>, String> {
    builtin::ALL
        .iter()
        .map(|b| {
            Ok(Blueprint { source: format!("builtin:{}", b.id), name: b.name.into(), note: b.note, parts: save::parts(b.cai)? })
        })
        .collect()
}

fn blueprint_bytes(source: &str) -> Result<Vec<u8>, String> {
    match source.strip_prefix("builtin:") {
        Some(id) => builtin::ALL.iter().find(|b| b.id == id).map(|b| b.cai.to_vec()).ok_or_else(|| "no such built-in blueprint".into()),
        None => Ok(save::read_cai(Path::new(source))?.0),
    }
}

/// Held while a save is being written, so two imports cannot interleave and an update cannot restart mid-write.
static WRITING: Mutex<()> = Mutex::new(());

fn writing() -> MutexGuard<'static, ()> {
    WRITING.lock().unwrap_or_else(PoisonError::into_inner)
}

#[tauri::command(async)]
fn replace_entry(slot: PathBuf, index: usize, blueprint: String, favorite: bool) -> Result<PathBuf, String> {
    let _writing = writing();
    blocked(&slot)?;
    let cai = blueprint_bytes(&blueprint)?;
    let stamp = millis(SystemTime::now());
    let mut first = None;
    for slot in std::iter::once(slot.clone()).chain(twin(&slot)) {
        // Next to the slot folders; a save that is not in a slot folder keeps its backups inside itself.
        let in_slot = slot.file_name().is_some_and(|n| n.to_string_lossy().starts_with("slot_"));
        let backups = slot.parent().filter(|_| in_slot).unwrap_or(&slot).join("autobuild-backups");
        // A build the game cannot draw gets its picture put into the game's cache; without one the game draws it.
        let picture = match (pictures::for_parts(&save::parts(&cai)?), picture_folder(&slot)) {
            (Some(png), Some(folder)) if save::has_pictures(&slot) => pictures::install(&folder, png)?,
            _ => -1,
        };
        let backup = save::replace(&slot, index, &cai, favorite, picture, &backups, stamp)?;
        first.get_or_insert(backup);
    }
    first.ok_or_else(|| "no save to change".into())
}

/// Only the installed forms can replace themselves: the Windows program and the Linux AppImage, not a source build.
async fn newer_release(app: &tauri::AppHandle) -> Result<Option<Update>, String> {
    if cfg!(debug_assertions) || !(cfg!(windows) || std::env::var_os("APPIMAGE").is_some()) {
        return Ok(None);
    }
    app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())
}

/// The version of a newer release, if there is one.
#[tauri::command]
async fn check_update(app: tauri::AppHandle) -> Result<Option<String>, String> {
    Ok(newer_release(&app).await?.map(|update| update.version))
}

/// Downloads the newer release, checks its signature, puts it in place of this one and starts it.
#[tauri::command]
async fn install_update(app: tauri::AppHandle) -> Result<(), String> {
    let update = newer_release(&app).await?.ok_or("this is already the newest version")?;
    let bytes = update.download(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
    let _writing = writing();
    update.install(bytes).map_err(|e| e.to_string())?;
    app.restart()
}

fn main() {
    // With NVIDIA's driver WebKitGTK's DMA-BUF renderer leaves the window blank. Set before any thread starts.
    #[cfg(target_os = "linux")]
    if Path::new("/proc/driver/nvidia").exists() && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            pick_folder, scan, load_slot, pick_blueprint, open_blueprint, builtin_blueprints, replace_entry, export_entry, check_update, install_update
        ])
        .run(tauri::generate_context!())
        .expect("the app could not start");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_exported_file_always_ends_in_cai() {
        let dir = std::env::temp_dir().join(format!("autobuild-manager-cai-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(cai_path(&dir.join("a.CAI")).unwrap(), dir.join("a.CAI"));
        assert_eq!(cai_path(&dir.join("progress.sav")).unwrap(), dir.join("progress.sav.cai"));
        fs::write(dir.join("kept.cai"), "mine").unwrap();
        assert!(cai_path(&dir.join("kept")).unwrap_err().contains("already exists"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn recognizes_a_running_game_or_emulator_however_it_was_started() {
        let running = |path: &str, wanted: &str| is_program(&program_name(path), wanted);
        assert!(running("Z:\\games\\TotK\\totk.exe", "totk"));
        assert!(running("/usr/bin/eden", "eden"));
        assert!(running("/home/a/Apps/Eden-Linux-v0.0.3-amd64.AppImage", "eden"));
        assert!(running("Ryujinx.exe", "ryujinx"));
        assert!(!running("/usr/bin/totk-autobuild-manager", "totk"));
        assert!(!running("/home/a/Edentity.AppImage", "eden"));
    }

    #[cfg(not(windows))]
    #[test]
    fn lists_this_test_among_the_running_programs() {
        let me = program_name(&std::env::current_exe().unwrap().to_string_lossy());
        assert!(running_programs().unwrap().contains(&me));
    }

    #[cfg(unix)]
    #[test]
    fn follows_linked_save_folders_once_without_going_in_circles() {
        use std::os::unix::fs::symlink;
        let base = std::env::temp_dir().join(format!("autobuild-manager-links-{}", std::process::id()));
        fs::create_dir_all(&base).unwrap();
        let base = fs::canonicalize(base).unwrap();
        let real = base.join("eden/nand/user/save/0000000000000000/slot_00");
        let chosen = base.join("Emulation/saves");
        fs::create_dir_all(&real).unwrap();
        fs::create_dir_all(chosen.join("eden")).unwrap();
        fs::write(real.join("progress.sav"), b"x").unwrap();
        symlink(base.join("eden/nand/user/save"), chosen.join("eden/saves")).unwrap();
        symlink(base.join("eden/nand/user/save"), chosen.join("eden/again")).unwrap();
        symlink(&base, chosen.join("up")).unwrap();
        symlink(&chosen, chosen.join("eden/loop")).unwrap();
        symlink(base.join("gone"), chosen.join("broken")).unwrap();
        let found = find_slots(&chosen);
        assert!(!found.partial);
        assert_eq!(found.slots.len(), 1);
        // listed by where it was reached, though its real path sorts before this neighbour's
        let neighbour = chosen.join("a/slot_00");
        fs::create_dir_all(&neighbour).unwrap();
        fs::write(neighbour.join("progress.sav"), b"x").unwrap();
        assert_eq!(find_slots(&chosen).slots.iter().map(|s| s.path.clone()).collect::<Vec<_>>(), [neighbour, real.clone()]);
        // the real path is kept, so a running emulator is still noticed
        assert_eq!(found.slots[0].path, real);
        assert!(found.slots[0].group.starts_with("eden/"), "{}", found.slots[0].group);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn finds_every_save_layout_once_and_skips_backups() {
        let root = std::env::temp_dir().join(format!("autobuild-manager-find-{}", std::process::id()));
        let place = |path: &str| {
            let dir = root.join(path);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("progress.sav"), b"x").unwrap();
        };
        place("port/profile/save/fedcba98765432100123456789abcdef/slot_00");
        place("port/profile/save-backup/slot_00");
        place("port/profile/save/fedcba98765432100123456789abcdef/autobuild-backups/1-slot_00");
        place("yuzu/nand/user/save/0000000000000000/0123456789ABCDEF0123456789ABCDEF/0100F2C0115B6000/slot_01");
        place("Ryujinx/bis/user/save/0000000000000001/0/slot_00");
        place("Ryujinx/bis/user/save/0000000000000001/1/slot_00");
        place("switch/My backup 2026");
        assert_eq!(group_label(&root, &root), "Chosen folder");
        let found = find_slots(&root);
        let listed: Vec<_> = found.slots.iter().map(|s| format!("{} | {}", s.group, s.name)).collect();
        assert!(!found.partial);
        assert_eq!(
            listed,
            [
                "Ryujinx/0000000000000001/0 | slot_00",
                "port/profile/save/fedcba98… | slot_00",
                "switch | My backup 2026",
                "yuzu/01234567…/0100F2C0115B6000 | slot_01",
            ]
        );
        let ryujinx = root.join("Ryujinx/bis/user/save/0000000000000001/0/slot_00");
        assert_eq!(twin(&ryujinx), Some(root.join("Ryujinx/bis/user/save/0000000000000001/1/slot_00")));
        assert_eq!(twin(&root.join("switch/My backup 2026")), None);
        let icons = root.join("yuzu/nand/user/save/cache/0000000000000000/icon");
        fs::create_dir_all(&icons).unwrap();
        assert_eq!(picture_folder(&found.slots[3].path), Some(icons));
        fs::remove_dir_all(root).unwrap();
    }
}
