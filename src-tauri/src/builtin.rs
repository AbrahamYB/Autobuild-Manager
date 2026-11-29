//! Blueprints shipped with the app. Each was put into a save and tried on TotK Recomp, game 1.2.1, with the crash
//! fix of totk-pc-recomp issue #571; they are rebuilt from actor names, not copies of the original QR codes.

pub struct Builtin {
    pub id: &'static str,
    pub name: &'static str,
    pub note: &'static str,
    pub cai: &'static [u8],
}

macro_rules! builtin {
    ($id:literal, $name:literal, $note:literal) => {
        Builtin { id: $id, name: $name, note: $note, cai: include_bytes!(concat!("../../blueprints/", $id, ".cai")) }
    };
}

pub const ALL: &[Builtin] = &[
    builtin!("low-gravity-box", "Low gravity", "A very large invisible area. Jumps inside it last longer."),
    builtin!("bubble-generator", "Bubble generator", "The Water Temple's water tap. It keeps blowing bubbles."),
    builtin!("epona", "Epona", "The rideable Epona on a slatted shrine panel with an apple on it. She walks around on her own. No herd appeared."),
    builtin!("updraft", "Updraft", "A very large wind area. Jump inside it and open the glider to rise."),
    builtin!("ganondorf", "Ganondorf", "Spawns and fights. Building it crashes a PC game that lacks the crash fix."),
    builtin!("miasma-ganondorf", "Demon King Ganondorf", "Spawns and fights."),
    builtin!("demon-dragon", "Demon Dragon", "Choosing it throws Link upward and ends the preview. How high varies a lot."),
    builtin!("three-dogs", "Three dogs", "One dog in each of the game's three coats."),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_is_a_loadable_blueprint() {
        for (i, b) in ALL.iter().enumerate() {
            assert!(!crate::save::parts(b.cai).unwrap().is_empty(), "{}", b.id);
            assert!(ALL[..i].iter().all(|other| other.id != b.id && other.cai != b.cai), "{} twice", b.id);
        }
    }
}
