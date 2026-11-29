#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod builtin;
mod pictures;
mod save;

use base64::Engine;
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Serialize)]
struct Slot {
    path: PathBuf,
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

/// Save slots in a folder the user picked: the game folder, its profile or save folder, or a slot itself.
fn find_slots(root: &Path) -> Vec<Slot> {
    let mut places = vec![root.to_path_buf()];
    for save in [root.join("profile").join("save"), root.join("save"), root.to_path_buf()] {
        for child in subfolders(&save) {
            places.extend(subfolders(&child));
            places.push(child);
        }
    }
    let mut slots: Vec<Slot> = places
        .into_iter()
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("slot_")))
        .filter_map(|path| {
            let modified = fs::metadata(path.join("progress.sav")).and_then(|m| m.modified()).ok()?;
            Some(Slot {
                name: path.file_name()?.to_string_lossy().into_owned(),
                modified: millis(modified) as u64,
                picture: save::screenshot(&path).map(|jpeg| data_url("image/jpeg", jpeg)),
                path,
            })
        })
        .collect();
    slots.sort_by(|a, b| a.path.cmp(&b.path));
    slots.dedup_by(|a, b| a.path == b.path);
    slots
}

/// The port keeps the pictures it drew in <profile>/cache/0/icon, a few folders above the slot.
fn picture_folder(slot: &Path) -> Option<PathBuf> {
    slot.ancestors()
        .map(|a| a.join("cache").join("0").join("icon"))
        .find(|p| p.is_dir())
}

/// Writing under a running game, or under a save the port has not finished swapping in, would be lost.
fn blocked(slot: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let list = std::process::Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq totk.exe", "/NH"])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .output()
            .map_err(|e| format!("cannot check whether the game is running: {e}"))?;
        if String::from_utf8_lossy(&list.stdout).to_ascii_lowercase().contains("totk.exe") {
            return Err("Close the game first (totk.exe is running).".into());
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
        .set_title("Choose your game folder or save folder")
        .pick_folder()
        .await
        .map(|f| f.path().to_path_buf())
}

#[tauri::command]
fn scan(folder: PathBuf) -> Result<Vec<Slot>, String> {
    let slots = find_slots(&folder);
    if slots.is_empty() {
        return Err("No save slots found there. Choose the folder that holds totk.exe, or your save folder.".into());
    }
    Ok(slots)
}

#[tauri::command]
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
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_title("Choose a blueprint")
        .add_filter("Autobuild blueprint", &["cai"])
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    let (_, parts) = save::read_cai(file.path())?;
    Ok(Some(Blueprint { source: file.path().to_string_lossy().into_owned(), name: file.file_name(), note: "", parts }))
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

#[tauri::command]
fn replace_entry(slot: PathBuf, index: usize, blueprint: String, favorite: bool) -> Result<PathBuf, String> {
    blocked(&slot)?;
    let cai = blueprint_bytes(&blueprint)?;
    let backups = slot.parent().ok_or("bad slot folder")?.join("autobuild-backups");
    // A build the game cannot draw gets its picture put into the game's cache; without one the game draws it.
    let picture = match (pictures::for_parts(&save::parts(&cai)?), picture_folder(&slot)) {
        (Some(png), Some(folder)) => pictures::install(&folder, png)?,
        _ => -1,
    };
    save::replace(&slot, index, &cai, favorite, picture, &backups, millis(SystemTime::now()))
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![pick_folder, scan, load_slot, pick_blueprint, builtin_blueprints, replace_entry])
        .run(tauri::generate_context!())
        .expect("the app could not start");
}
