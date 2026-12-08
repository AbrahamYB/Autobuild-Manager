//! TotK Autobuild entries in a save slot: reading them, and replacing one with a .cai blueprint.

use base64::Engine;
use std::io::Read;
use serde::Serialize;
use std::{fs, path::Path, path::PathBuf};

const ENTRIES: usize = 30;
const CAI_LEN: usize = 6688;
// Community downloads often append the picture's camera: where it stands and what it looks at, two vec3.
const CAI_CAMERA_LEN: usize = CAI_LEN + 24;
const PART_LEN: usize = 280;
const MAX_FAVORITES: usize = 8;
// Field keys of the game's GameDataList (AutoBuilder.Draft.Content.*).
const CAI: u32 = 2_774_999_734; // progress.sav: 30 x { u32 size, CmbAct blob }
const ORDER: u32 = 3_531_572_817; // progress.sav: i32[30], list position (ascending)
const FAVORITE: u32 = 1_744_090_219; // progress.sav: bool[30]
const EYE: u32 = 0xc5bf_2815; // progress.sav: vec3[30], where the list picture's camera stands
const AIM: u32 = 0xef74_dca7; // progress.sav: vec3[30], a point 6 units from the eye towards the build
const PICTURE: u32 = 0x4058_267a; // direct_file_save_related.sav: i32[30], N of cache icon/Draft_N.png, -1 = none

const SCREENSHOT: u32 = 0x6369_6a32; // caption.sav: { u32 size, JPEG }, the load screen's picture of the slot

const PROGRESS: &str = "progress.sav";
const RELATED: &str = "direct_file_save_related.sav";

#[derive(Serialize, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    pub count: usize,
}

#[derive(Debug)]
pub struct Entry {
    pub index: usize,
    pub order: i32,
    pub favorite: bool,
    pub parts: Vec<Part>,
    pub picture: i32,
}

fn word(data: &[u8], at: usize) -> Result<u32, String> {
    data.get(at..at + 4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .ok_or_else(|| "save file is cut short".into())
}

/// Offset of a field's data.
fn field(data: &[u8], key: u32) -> Result<usize, String> {
    if data.get(..4) != Some(&[4, 3, 2, 1]) {
        return Err("not a Tears of the Kingdom save file".into());
    }
    let table_end = word(data, 8)? as usize;
    for at in (0x28..table_end.min(data.len()).saturating_sub(7)).step_by(8) {
        if word(data, at)? == key {
            return Ok(word(data, at + 4)? as usize);
        }
    }
    Err(format!("field {key:#x} is missing from the save"))
}

/// Offset of a field's array, whose first word must be its length (30).
fn array(data: &[u8], key: u32, element: usize) -> Result<usize, String> {
    let offset = field(data, key)?;
    if word(data, offset)? as usize != ENTRIES || offset + 4 + element > data.len() {
        return Err(format!("field {key:#x} has an unexpected shape"));
    }
    Ok(offset)
}

/// The JPEG the game saved of where the player was, if the slot has one.
pub fn screenshot(slot: &Path) -> Option<Vec<u8>> {
    let data = fs::read(slot.join("caption.sav")).ok()?;
    let at = field(&data, SCREENSHOT).ok()?;
    let size = word(&data, at).ok()? as usize;
    let jpeg = data.get(at + 4..)?.get(..size)?;
    jpeg.starts_with(&[0xff, 0xd8]).then(|| jpeg.to_vec())
}

/// Where each entry's blueprint starts. Entries are stored one after another as { u32 size, blob }; a save made
/// before Autobuild was unlocked holds empty ones (size 0).
fn blueprint_offsets(data: &[u8]) -> Result<Vec<Option<usize>>, String> {
    let mut at = array(data, CAI, 0)? + 4;
    let mut list = Vec::with_capacity(ENTRIES);
    for _ in 0..ENTRIES {
        let size = word(data, at)? as usize;
        if size != 0 && size != CAI_LEN {
            return Err("Autobuild entries have an unexpected size".into());
        }
        if at + 4 + size > data.len() {
            return Err("save file is cut short".into());
        }
        list.push((size != 0).then_some(at + 4));
        at += 4 + size;
    }
    if list.iter().all(Option::is_none) {
        return Err("This save has no Autobuild entries yet. Unlock Autobuild in the game, save, then try again.".into());
    }
    Ok(list)
}

/// Part names of a blueprint, counted, in order of first appearance. `Ok(empty)` is an unused entry.
pub fn parts(cai: &[u8]) -> Result<Vec<Part>, String> {
    if cai.len() != CAI_LEN && cai.len() != CAI_CAMERA_LEN {
        return Err(format!("a blueprint is {CAI_LEN} bytes, this is {}", cai.len()));
    }
    if &cai[..6] != b"CmbAct" || cai[8] != 2 {
        return Err("not a version 2 CmbAct blueprint".into());
    }
    let used = cai[9] as usize;
    if used > 21 {
        return Err(format!("{used} parts, the limit is 21"));
    }
    let mut list: Vec<Part> = Vec::new();
    for i in 0..used {
        let record = &cai[12 + i * PART_LEN..12 + (i + 1) * PART_LEN];
        let name = record[152..].split(|&b| b == 0).next().unwrap();
        if name.is_empty() || !name.iter().all(|b| b.is_ascii_graphic()) {
            return Err(format!("part {} has no readable name", i + 1));
        }
        if record[..152]
            .chunks_exact(4)
            .any(|b| !f32::from_le_bytes(b.try_into().unwrap()).is_finite())
        {
            return Err(format!("part {} has a damaged position", i + 1));
        }
        let name = String::from_utf8_lossy(name).into_owned();
        match list.iter_mut().find(|p| p.name == name) {
            Some(p) => p.count += 1,
            None => list.push(Part { name, count: 1 }),
        }
    }
    // Joint k links two parts; an index past the count means a damaged file.
    for k in 0..used.saturating_sub(1) {
        let joint = &cai[5892 + 12 * k + 8..5892 + 12 * k + 10];
        if joint.iter().any(|&p| p as usize >= used) {
            return Err(format!("joint {} points at a part that is not there", k + 1));
        }
    }
    Ok(list)
}

/// A camera for the list picture, shaped like the game's own: in front of and above the build, looking at its
/// origin, far enough for its bounding box. Without one that fits, the game draws an empty picture.
fn camera(cai: &[u8]) -> ([f32; 3], [f32; 3]) {
    if let Some(stored) = cai.get(CAI_LEN..CAI_CAMERA_LEN) {
        let v: Vec<f32> = stored.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
        let (eye, aim) = ([v[0], v[1], v[2]], [v[3], v[4], v[5]]);
        if v.iter().all(|n| n.is_finite()) && eye != aim {
            return (eye, aim);
        }
    }
    let bound = |k: usize| f32::from_le_bytes(cai[6144 + 4 * k..6148 + 4 * k].try_into().unwrap());
    let diagonal = (0..3).map(|k| (bound(k + 3) - bound(k)).powi(2)).sum::<f32>().sqrt();
    // The game's own entries stand 6 to 11 diagonals away, about 22 degrees up.
    let distance = if diagonal.is_finite() { (diagonal * 7.0).clamp(8.0, 200.0) } else { 40.0 };
    let (up, back) = 22f32.to_radians().sin_cos();
    let at = |d: f32| [0.0, d * up, d * back];
    (at(distance), at(distance - 6.0))
}

/// A blueprint file the user wants to import: a `.cai`, or the `.txt` export of a build site. It must hold at least
/// one part.
pub fn read_cai(path: &Path) -> Result<(Vec<u8>, Vec<Part>), String> {
    let size = fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > 4 << 20 {
        return Err("this file is far too large to be a blueprint".into());
    }
    let mut data = fs::read(path).map_err(|e| e.to_string())?;
    if !data.starts_with(b"CmbAct") {
        data = from_export(&data)?;
    }
    let list = parts(&data)?;
    if list.is_empty() {
        return Err("this blueprint has no parts".into());
    }
    Ok((data, list))
}

/// The blueprint inside a `.txt` export: JSON with the gzipped blueprint in Base64.
fn from_export(text: &[u8]) -> Result<Vec<u8>, String> {
    let text = text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(text);
    let json: serde_json::Value = serde_json::from_slice(text).map_err(|_| "this is not a blueprint file")?;
    let packed = json["combinedActorInfoBase64"].as_str().ok_or("this file holds no blueprint")?;
    let packed = base64::engine::general_purpose::STANDARD.decode(packed).map_err(|_| "the blueprint is damaged")?;
    let mut cai = Vec::new();
    // one byte past the longest blueprint is enough to refuse anything bigger
    flate2::read::GzDecoder::new(&packed[..])
        .take(CAI_CAMERA_LEN as u64 + 1)
        .read_to_end(&mut cai)
        .map_err(|_| "the blueprint is damaged")?;
    Ok(cai)
}

fn load(slot: &Path, name: &str) -> Result<Vec<u8>, String> {
    fs::read(slot.join(name)).map_err(|e| format!("cannot read {name}: {e}"))
}

fn favorite_bits(progress: &[u8], at: usize) -> Result<u32, String> {
    word(progress, at + 4)
}

/// Whether the save came with the file that holds the picture numbers; a shared progress.sav may come alone.
pub fn has_pictures(slot: &Path) -> bool {
    slot.join(RELATED).is_file()
}

/// The slot's 30 entries in the order of the game's History list (its Favorites list keeps the same order).
pub fn read_slot(slot: &Path) -> Result<Vec<Entry>, String> {
    let progress = load(slot, PROGRESS)?;
    let related = has_pictures(slot).then(|| load(slot, RELATED)).transpose()?;
    let blueprints = blueprint_offsets(&progress)?;
    let order = array(&progress, ORDER, ENTRIES * 4)?;
    let favorites = favorite_bits(&progress, array(&progress, FAVORITE, 4)?)?;
    let pictures = match &related {
        Some(related) => Some((related, array(related, PICTURE, ENTRIES * 4)?)),
        None => None,
    };
    let mut entries = Vec::with_capacity(ENTRIES);
    for i in 0..ENTRIES {
        entries.push(Entry {
            index: i,
            order: word(&progress, order + 4 + i * 4)? as i32,
            favorite: favorites >> i & 1 == 1,
            // A damaged entry is shown as unreadable rather than hiding the whole slot.
            parts: blueprints[i].map_or_else(Vec::new, |at| {
                parts(&progress[at..at + CAI_LEN])
                    .unwrap_or_else(|why| vec![Part { name: format!("Unreadable: {why}"), count: 1 }])
            }),
            picture: match pictures {
                Some((related, at)) => word(related, at + 4 + i * 4)? as i32,
                None => -1,
            },
        });
    }
    entries.sort_by_key(|e| e.order);
    Ok(entries)
}

/// Entry `index` as the contents of a `.cai` file.
pub fn export(slot: &Path, index: usize) -> Result<Vec<u8>, String> {
    let progress = load(slot, PROGRESS)?;
    let at = blueprint_offsets(&progress)?.get(index).copied().flatten().ok_or("This entry holds no build.")?;
    let cai = progress[at..at + CAI_LEN].to_vec();
    if parts(&cai)?.is_empty() {
        return Err("This entry holds no build.".into());
    }
    Ok(cai)
}

/// Replaces entry `index` with `cai`. `picture` is its list picture's number, or -1 to let the game draw one.
/// Copies both files into a new folder under `backups` first and returns it.
pub fn replace(
    slot: &Path,
    index: usize,
    cai: &[u8],
    favorite: bool,
    picture: i32,
    backups: &Path,
    stamp: u128,
) -> Result<PathBuf, String> {
    if index >= ENTRIES {
        return Err("no such entry".into());
    }
    if parts(cai)?.is_empty() {
        return Err("this blueprint has no parts".into());
    }
    let mut progress = load(slot, PROGRESS)?;
    let mut related = has_pictures(slot).then(|| load(slot, RELATED)).transpose()?;
    let at = blueprint_offsets(&progress)?[index]
        .ok_or("This entry holds no data in the save yet. Choose another one.")?;
    let favorite_at = array(&progress, FAVORITE, 4)?;
    let eye_at = array(&progress, EYE, ENTRIES * 12)?;
    let aim_at = array(&progress, AIM, ENTRIES * 12)?;
    if let Some(related) = &mut related {
        let at = array(related, PICTURE, ENTRIES * 4)? + 4 + index * 4;
        related[at..at + 4].copy_from_slice(&picture.to_le_bytes());
    }

    let mut bits = favorite_bits(&progress, favorite_at)? & !(1 << index);
    if favorite {
        if bits.count_ones() as usize >= MAX_FAVORITES {
            return Err(format!("the game allows {MAX_FAVORITES} favorites, and all are taken"));
        }
        bits |= 1 << index;
    }
    progress[favorite_at + 4..favorite_at + 8].copy_from_slice(&bits.to_le_bytes());
    progress[at..at + CAI_LEN].copy_from_slice(&cai[..CAI_LEN]);
    let (eye, aim) = camera(cai);
    for (array_at, point) in [(eye_at, eye), (aim_at, aim)] {
        let at = array_at + 4 + index * 12;
        progress[at..at + 12].copy_from_slice(&point.map(f32::to_le_bytes).concat());
    }

    let name = slot.file_name().ok_or("bad slot folder")?.to_string_lossy();
    let backup = backups.join(format!("{stamp}-{name}"));
    fs::create_dir_all(backups).map_err(|e| format!("cannot make the backup folder: {e}"))?;
    fs::create_dir(&backup).map_err(|e| format!("cannot make the backup folder: {e}"))?;
    let changed: Vec<_> = related.map(|data| (RELATED, data)).into_iter().chain([(PROGRESS, progress)]).collect();
    for (file, _) in &changed {
        fs::copy(slot.join(file), backup.join(file)).map_err(|e| format!("backup of {file} failed: {e}"))?;
    }
    // Never write in place: the port hard-links unchanged save files into its own backups. A new file renamed over
    // the old name leaves those untouched, and a failed write leaves the save as it was.
    for (file, data) in changed {
        let temp = slot.join(format!("{file}.new"));
        fs::write(&temp, data)
            .and_then(|()| fs::rename(&temp, slot.join(file)))
            .map_err(|e| format!("writing {file} failed: {e}. Your backup is in {}", backup.display()))?;
    }
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sav(fields: &[(u32, Vec<u8>)]) -> Vec<u8> {
        let table_end = 0x28 + fields.len() * 8;
        let mut head = vec![0u8; table_end];
        head[..4].copy_from_slice(&[4, 3, 2, 1]);
        head[8..12].copy_from_slice(&(table_end as u32).to_le_bytes());
        let mut body = Vec::new();
        for (n, (key, value)) in fields.iter().enumerate() {
            let at = 0x28 + n * 8;
            head[at..at + 4].copy_from_slice(&key.to_le_bytes());
            head[at + 4..at + 8].copy_from_slice(&((table_end + body.len()) as u32).to_le_bytes());
            body.extend_from_slice(&(ENTRIES as u32).to_le_bytes());
            body.extend_from_slice(value);
        }
        head.extend(body);
        head
    }

    fn blueprint(names: &[&str]) -> Vec<u8> {
        let mut b = vec![0u8; CAI_LEN];
        b[..6].copy_from_slice(b"CmbAct");
        b[8] = 2;
        b[9] = names.len() as u8;
        for (i, name) in names.iter().enumerate() {
            let at = 12 + i * PART_LEN + 152;
            b[at..at + name.len()].copy_from_slice(name.as_bytes());
        }
        b
    }

    fn ints(values: impl Iterator<Item = i32>) -> Vec<u8> {
        values.flat_map(i32::to_le_bytes).collect()
    }

    fn make_slot(root: &Path, favorites: u32) -> PathBuf {
        let slot = root.join("slot_00");
        fs::create_dir_all(&slot).unwrap();
        let blueprints = (0..ENTRIES)
            .flat_map(|_| [(CAI_LEN as u32).to_le_bytes().to_vec(), blueprint(&["Old"])].concat())
            .collect();
        let progress = sav(&[
            (CAI, blueprints),
            (ORDER, ints((0..ENTRIES as i32).rev())),
            (FAVORITE, favorites.to_le_bytes().to_vec()),
            (EYE, vec![0; ENTRIES * 12]),
            (AIM, vec![0; ENTRIES * 12]),
        ]);
        fs::write(slot.join(PROGRESS), progress).unwrap();
        fs::write(slot.join(RELATED), sav(&[(PICTURE, ints(0..ENTRIES as i32))])).unwrap();
        slot
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("autobuild-manager-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn lists_entries_in_game_order() {
        let root = temp("order");
        let slot = make_slot(&root, 1 << 3 | 1 << 20);
        let entries = read_slot(&slot).unwrap();
        // order values count down, so the highest index is History: 1
        assert_eq!(entries.iter().map(|e| e.index).take(3).collect::<Vec<_>>(), [29, 28, 27]);
        assert!(entries.iter().filter(|e| e.favorite).map(|e| e.index).eq([20, 3]));
        assert_eq!(entries[0].picture, 29);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn replace_changes_one_entry_and_backs_up() {
        let root = temp("replace");
        let slot = make_slot(&root, 0);
        let before = fs::read(slot.join(PROGRESS)).unwrap();
        let linked = root.join("linked.sav");
        fs::hard_link(slot.join(PROGRESS), &linked).unwrap();

        let backup = replace(&slot, 7, &blueprint(&["Fan", "Fan", "Stick"]), true, -1, &root.join("backups"), 1).unwrap();

        let entries = read_slot(&slot).unwrap();
        let changed = entries.iter().find(|e| e.index == 7).unwrap();
        assert!(changed.favorite);
        assert_eq!(changed.picture, -1);
        assert_eq!(changed.parts, [Part { name: "Fan".into(), count: 2 }, Part { name: "Stick".into(), count: 1 }]);
        assert!(entries.iter().filter(|e| e.index != 7).all(|e| e.parts[0].name == "Old" && e.picture == e.index as i32));
        let written = fs::read(slot.join(PROGRESS)).unwrap();
        let point = |key: u32, i: usize| {
            let at = array(&written, key, ENTRIES * 12).unwrap() + 4 + i * 12;
            [0, 4, 8].map(|k| f32::from_le_bytes(written[at + k..at + k + 4].try_into().unwrap()))
        };
        let (eye, aim) = (point(EYE, 7), point(AIM, 7));
        assert!(eye[2] > aim[2] && aim[2] > 0.0 && (eye[1] / eye[2] - aim[1] / aim[2]).abs() < 1e-4, "{eye:?} {aim:?}");
        assert_eq!((point(EYE, 6), point(AIM, 8)), ([0.0; 3], [0.0; 3]));
        assert_eq!(fs::read(backup.join(PROGRESS)).unwrap(), before);
        assert_eq!(fs::read(linked).unwrap(), before, "a hard-linked copy must not change");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refuses_a_ninth_favorite_and_damaged_files_without_writing() {
        let root = temp("refuse");
        let slot = make_slot(&root, 0xff);
        let before = fs::read(slot.join(PROGRESS)).unwrap();
        let good = blueprint(&["Fan"]);
        assert!(replace(&slot, 9, &good, true, -1, &root.join("b"), 1).unwrap_err().contains("favorites"));
        let mut bad_joint = blueprint(&["Fan", "Fan"]);
        bad_joint[5892 + 9] = 5;
        for bad in [&good[..100], &blueprint(&[])[..], &blueprint(&[""])[..], &bad_joint[..]] {
            assert!(replace(&slot, 9, bad, false, -1, &root.join("b"), 1).is_err());
        }
        assert_eq!(fs::read(slot.join(PROGRESS)).unwrap(), before);
        // replacing one of the eight favorites and keeping it a favorite is fine
        replace(&slot, 3, &good, true, 900, &root.join("b"), 2).unwrap();
        assert_eq!(read_slot(&slot).unwrap().iter().find(|e| e.index == 3).unwrap().picture, 900);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reads_the_slot_screenshot_and_ignores_a_missing_or_damaged_one() {
        let root = temp("screenshot");
        assert_eq!(screenshot(&root), None);
        let mut jpeg = vec![7u8; ENTRIES]; // the test builder writes ENTRIES as the size word
        jpeg[..2].copy_from_slice(&[0xff, 0xd8]);
        let good = sav(&[(SCREENSHOT, jpeg.clone())]);
        fs::write(root.join("caption.sav"), &good).unwrap();
        assert_eq!(screenshot(&root), Some(jpeg));
        for bad in [&good[..good.len() - 1], &sav(&[(SCREENSHOT, vec![7; ENTRIES])])[..], &good[..20]] {
            fs::write(root.join("caption.sav"), bad).unwrap();
            assert_eq!(screenshot(&root), None);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn works_on_a_progress_sav_that_came_alone() {
        let root = temp("alone");
        let slot = make_slot(&root, 0);
        fs::remove_file(slot.join(RELATED)).unwrap();
        assert!(read_slot(&slot).unwrap().iter().all(|e| e.picture == -1));
        let backup = replace(&slot, 4, &blueprint(&["Fan"]), false, 900, &root.join("b"), 1).unwrap();
        assert_eq!(read_slot(&slot).unwrap().iter().find(|e| e.index == 4).unwrap().parts[0].name, "Fan");
        assert!(backup.join(PROGRESS).is_file() && !slot.join(RELATED).exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exports_an_entry_that_imports_again_unchanged() {
        let root = temp("export");
        let slot = make_slot(&root, 0);
        let build = blueprint(&["Fan", "Stick"]);
        replace(&slot, 3, &build, false, -1, &root.join("b"), 1).unwrap();
        let before = fs::read(slot.join(PROGRESS)).unwrap();

        let file = root.join("mine.cai");
        fs::write(&file, export(&slot, 3).unwrap()).unwrap();

        assert_eq!(fs::read(slot.join(PROGRESS)).unwrap(), before, "exporting only reads");
        assert_eq!(read_cai(&file).unwrap().0, build);
        assert!(export(&slot, ENTRIES).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn imports_community_downloads() {
        let root = temp("community");
        let slot = make_slot(&root, 0);
        let build = blueprint(&["Fan"]);
        let view = [1.0f32, 20.0, 30.0, 1.0, 18.0, 24.0].map(f32::to_le_bytes).concat();
        let long = [build.clone(), view.clone()].concat();
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), Default::default());
        std::io::Write::write_all(&mut gzip, &build).unwrap();
        let packed = base64::engine::general_purpose::STANDARD.encode(gzip.finish().unwrap());
        let export = format!("\u{feff}{{\"combinedActorInfoBase64\":\"{packed}\",\"parts\":[]}}");
        for (name, data) in [("long.cai", &long[..]), ("export.txt", export.as_bytes())] {
            fs::write(root.join(name), data).unwrap();
            assert_eq!(read_cai(&root.join(name)).unwrap().1[0].name, "Fan", "{name}");
        }

        replace(&slot, 2, &long, false, -1, &root.join("b"), 1).unwrap();
        assert_eq!(super::export(&slot, 2).unwrap(), build);
        let progress = fs::read(slot.join(PROGRESS)).unwrap();
        let at = array(&progress, EYE, ENTRIES * 12).unwrap() + 4 + 2 * 12;
        assert_eq!(progress[at..at + 12], view[..12], "the file's own camera is kept");

        for bad in ["hello", "{}", "{\"combinedActorInfoBase64\":\"H4sIAAAA\"}"] {
            fs::write(root.join("bad.txt"), bad).unwrap();
            assert!(read_cai(&root.join("bad.txt")).is_err(), "{bad}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    /// Reads every file in the folder TOTK_BUILDS names, to check real downloads.
    #[test]
    fn real_builds() {
        let Ok(folder) = std::env::var("TOTK_BUILDS") else { return };
        for file in fs::read_dir(folder).unwrap() {
            let path = file.unwrap().path();
            let (data, parts) = read_cai(&path).unwrap_or_else(|why| panic!("{path:?}: {why}"));
            let parts: Vec<_> = parts.iter().map(|p| format!("{}x{}", p.count, p.name)).collect();
            println!("{path:?} {} bytes, camera {:?}: {}", data.len(), camera(&data), parts.join(" "));
        }
    }

    #[test]
    fn handles_entries_the_game_left_empty() {
        let root = temp("empty");
        let slot = make_slot(&root, 0);
        // entry 0 empty, the rest full: rebuild progress.sav with one size word of 0
        let entries = (0..ENTRIES).flat_map(|i| match i {
            0 => 0u32.to_le_bytes().to_vec(),
            _ => [(CAI_LEN as u32).to_le_bytes().to_vec(), blueprint(&["Old"])].concat(),
        });
        let others = [(ORDER, ints(0..ENTRIES as i32)), (FAVORITE, vec![0; 4]), (EYE, vec![0; ENTRIES * 12]), (AIM, vec![0; ENTRIES * 12])];
        let progress = |blobs: Vec<u8>| sav(&[&[(CAI, blobs)][..], &others[..]].concat());
        fs::write(slot.join(PROGRESS), progress(entries.collect())).unwrap();
        let listed = read_slot(&slot).unwrap();
        assert!(listed[0].parts.is_empty() && listed[1].parts[0].name == "Old");
        assert!(replace(&slot, 0, &blueprint(&["Fan"]), false, -1, &root.join("b"), 1).unwrap_err().contains("no data"));
        replace(&slot, 29, &blueprint(&["Fan"]), false, -1, &root.join("b"), 2).unwrap();
        assert_eq!(read_slot(&slot).unwrap()[29].parts[0].name, "Fan");
        // all empty: a save from before Autobuild
        fs::write(slot.join(PROGRESS), progress(vec![0; ENTRIES * 4])).unwrap();
        assert!(read_slot(&slot).unwrap_err().contains("Unlock Autobuild"));
        fs::remove_dir_all(root).unwrap();
    }

    /// Reads a real slot when TOTK_SLOT names one; prints it so it can be compared with the game.
    #[test]
    fn real_slot() {
        let Ok(slot) = std::env::var("TOTK_SLOT") else { return };
        for e in read_slot(Path::new(&slot)).unwrap() {
            let parts: Vec<_> = e.parts.iter().map(|p| format!("{}x{}", p.count, p.name)).collect();
            println!("{:2} order {:2} fav {} picture {:3} {}", e.index, e.order, e.favorite as u8, e.picture, parts.join(" "));
        }
    }
}
