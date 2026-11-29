//! Pictures for builds the game cannot draw itself. The game's list shows blank for them, so an import gets one of
//! these (320x180, cut from screenshots of each build) as its list picture.

use crate::save::Part;
use std::{fs, io::ErrorKind, path::Path};

macro_rules! picture {
    ($file:literal) => {
        include_bytes!(concat!("../../pictures/", $file, ".png")).as_slice()
    };
}

/// Actor name prefix and its picture. The first row that matches any part wins, so a longer name comes before the
/// shorter one it starts with.
const ALL: &[(&str, &[u8])] = &[
    ("Enemy_Dragon_Darkness", picture!("demon-dragon")),
    ("Enemy_Ganondorf_Miasma", picture!("demon-king")),
    ("Enemy_Ganondorf", picture!("ganondorf")),
    ("GameRomHorseEpona", picture!("epona")),
    ("Animal_Dog_", picture!("dogs")),
    ("AscendingCurrent", picture!("updraft")),
    ("LowGravityArea", picture!("low-gravity")),
    ("DgnObj_FloatingWaterTap", picture!("bubble-generator")),
];

pub fn for_parts(parts: &[Part]) -> Option<&'static [u8]> {
    ALL.iter()
        .find(|(prefix, _)| parts.iter().any(|p| p.name.starts_with(prefix)))
        .map(|&(_, png)| png)
}

/// Puts `png` into the game's picture cache as Draft_N.png and returns N: numbers from 900, far above the ones the
/// game has handed out. A file that is already there is reused when it is this picture and never overwritten.
pub fn install(folder: &Path, png: &[u8]) -> Result<i32, String> {
    for number in 900..1000 {
        let path = folder.join(format!("Draft_{number}.png"));
        match fs::read(&path) {
            Ok(old) if old == png => return Ok(number),
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {
                return fs::write(&path, png).map(|()| number).map_err(|e| format!("cannot save the picture: {e}"));
            }
            Err(e) => return Err(format!("cannot read the picture folder: {e}")),
        }
    }
    Err("the picture folder is full".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installs_without_overwriting_and_reuses_the_same_picture() {
        let folder = std::env::temp_dir().join(format!("autobuild-manager-pictures-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("Draft_900.png"), b"someone else's").unwrap();
        assert_eq!(install(&folder, b"one"), Ok(901));
        assert_eq!(install(&folder, b"two"), Ok(902));
        assert_eq!(install(&folder, b"one"), Ok(901));
        assert_eq!(fs::read(folder.join("Draft_900.png")).unwrap(), b"someone else's");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn picks_a_picture_by_what_is_spawned() {
        let of = |names: &[&str]| {
            let parts: Vec<Part> = names.iter().map(|n| Part { name: n.to_string(), count: 1 }).collect();
            for_parts(&parts)
        };
        assert_eq!(of(&["Item_Fruit_A", "Enemy_Ganondorf_Miasma"]), Some(picture!("demon-king")));
        assert_eq!(of(&["Item_Fruit_A", "Enemy_Ganondorf"]), Some(picture!("ganondorf")));
        assert_eq!(of(&["AscendingCurrent_FlightTraining"]), Some(picture!("updraft")));
        assert_eq!(of(&["SpObj_WindGenerator_A_01", "Item_Fruit_A"]), None);
        assert!(ALL.iter().all(|(_, png)| png.starts_with(b"\x89PNG") && png[16..24] == [0, 0, 1, 64, 0, 0, 0, 180]));
    }
}
