# Autobuild Manager

A Windows app that shows a *Tears of the Kingdom* save slot's Autobuild entries the way the game lists them, and
replaces one with a `.cai` blueprint. Rust and Tauri. Tested with TotK Recomp (the PC port), game 1.2.1.

- Reads a PC port folder or a save folder and lists its slots by the picture the game's load screen shows.
- Shows favorites and history with the game's own Autobuild pictures, or the part list where there is none.
- Imports any `.cai` file, or one of eight included builds, into the entry you pick.
- Backs up the save files before every change.

Blueprints are plain `.cai` data written into your save. The app does not patch the game or change its data.

## Requirements

- Windows with WebView2 (included in Windows 11)
- [Rust](https://rustup.rs) with the MSVC toolchain

## Run

```powershell
cargo run --manifest-path src-tauri/Cargo.toml --release --features tauri/custom-protocol
```

The built program is `src-tauri/target/release/totk-autobuild-manager.exe`.

## Use

1. Close the game.
2. Choose the folder that holds `totk.exe`, or a save folder.
3. Pick a save slot, then the entry to replace.
4. Choose an included build or your own `.cai` file, and replace the entry.

`progress.sav` and `direct_file_save_related.sav` are copied to `autobuild-backups`, next to the slot folders, before
each change. To undo, copy those two files back into the slot. Autobuild cannot be used inside shrines.

## Included blueprints

`blueprints/` holds eight builds compiled into the app. They are rebuilt from actor names, not copies of the original
QR codes, and were tried only on TotK Recomp with game 1.2.1 and a fix for the crash reported in
[totk-pc-recomp issue #571](https://github.com/valentderah/totk-pc-recomp/issues/571).

| Build | What it holds | What happened in testing |
|---|---|---|
| Low gravity | A very large invisible low-gravity area | Jumps inside it last longer |
| Bubble generator | The Water Temple's water tap | Keeps blowing bubbles |
| Epona herd | 19 rideable Eponas, a slatted shrine panel and an apple glued to it | One appears on the panel, then the rest spawn over about 15 seconds and roam. Ultrahand moves the panel without them |
| Updraft | A very large wind area | Jump inside it and open the glider to rise |
| Ganondorf | Ganondorf | Spawns and fights. **Building it crashes a PC port that lacks the crash fix** |
| Demon King Ganondorf | The miasma Ganondorf | Spawns and fights |
| Demon Dragon | The Demon Dragon | Choosing it throws Link upward and ends the preview, by a few units up to about 100 |
| Three dogs | One dog in each of the game's three coats | The preview shows all three; only one was seen after building |

## Pictures

The pictures are the game's own (`profile/cache/0/icon/Draft_NNN.png`), except for builds the game cannot draw.
Importing an included build also writes the matching picture from `pictures/` into that folder (numbers 900 and up,
never over another file) and points the entry at it. For any other blueprint the entry shows its part list while the
game has not drawn it, or has drawn it but not saved since: scroll the Autobuild list in game, save, press Reload.
Such an entry has no stored camera, so the app sets one from its size. Emulator saves have no picture folder.

## Save format

| File | Field key | Meaning (30 entries) |
|---|---|---|
| `progress.sav` | `2774999734` | blueprints, 6688-byte `CmbAct` each |
| `progress.sav` | `3531572817` | position in the game's History list, ascending |
| `progress.sav` | `1744090219` | favorite flags (the game allows 8) |
| `progress.sav` | `0xc5bf2815`, `0xef74dca7` | picture camera: eye, and a point towards the build |
| `direct_file_save_related.sav` | `0x4058267a` | picture number, -1 for none |
| `caption.sav` | `0x63696a32` | the slot's own picture: u32 size, JPEG (one per slot) |

Inside a `.cai` blueprint:

| Offset | Meaning |
|---|---|
| 0 | `CmbAct` |
| 8, 9, 10 | version (2), part count (up to 21), link count |
| 12 | 21 part records of 280 bytes: 3x4 transform, further matrix data, scale (float 36), 128-byte actor name |
| 5892 | 21 link records of 12 bytes; bytes 8 and 9 are the two linked parts |
| 6144 | bounding box, six floats |

## Test

```powershell
cargo test --manifest-path src-tauri/Cargo.toml
```

`TOTK_SLOT=<slot folder>` makes the `real_slot` test read that slot (`-- --nocapture` prints it).

## Disclaimer

An unofficial fan project, not affiliated with or endorsed by Nintendo. *The Legend of Zelda* and its game content
belong to Nintendo; the pictures in `pictures/` are cut from in-game screenshots. Keep your own backup of your saves.
