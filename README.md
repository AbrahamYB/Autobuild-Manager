# Autobuild Manager

A Windows and Linux app that shows a *Tears of the Kingdom* save slot's Autobuild entries the way the game lists them, and
replaces one with a `.cai` blueprint. Rust and Tauri. Tested with TotK Recomp (the PC port), game 1.2.1.

![Demo: choosing a save folder, picking an Autobuild entry and replacing it with an included blueprint](docs/demo.avif)

- Finds every save in the folder you choose (PC port, emulator, or copied from a Switch) and lists its slots by the
  picture the game's load screen shows.
- Shows favorites and history with the game's own Autobuild pictures, or the part list where there is none.
- Imports a `.cai` file or a build site's `.txt` export, chosen or dropped on the window, or one of eight included
  builds, into the entry you pick.
- Saves any entry as a `.cai` file, to keep, copy to another slot or share.
- Backs up the save files before every change.

Blueprints are plain `.cai` data written into your save. The app does not patch the game or change its data.

## Install

### Linux

Open a terminal (Konsole in SteamOS Desktop Mode), paste this and press Enter:

```
curl -fsSL https://raw.githubusercontent.com/AbrahamYB/Autobuild-Manager/main/install.sh | sh
```

Autobuild Manager then appears in your application menu. It is an AppImage installed in your home folder, so it needs no
root password and works on read-only systems such as SteamOS. It is made for 64-bit x86 distributions with glibc 2.35
or newer (Arch, CachyOS, SteamOS, Fedora, Debian 12, Ubuntu 22.04, openSUSE and relatives). It does not run on musl
systems, and NixOS needs `appimage-run`. On SteamOS use it in Desktop Mode. The folder and file dialogs come from the
desktop's portal (`xdg-desktop-portal`), which KDE and GNOME include.

To do without the script, download `Autobuild-Manager-x86_64.AppImage` from
[Releases](https://github.com/AbrahamYB/Autobuild-Manager/releases/latest), mark it executable and open it. To
uninstall:

```
curl -fsSL https://raw.githubusercontent.com/AbrahamYB/Autobuild-Manager/main/install.sh | sh -s -- --uninstall
```

### Windows

Get the setup program or the zip from [Releases](https://github.com/AbrahamYB/Autobuild-Manager/releases/latest). It
needs 64-bit Windows with WebView2 (included in Windows 11). The program is not code-signed, so Windows may warn before
the first run.

### Updates

From version 1.1 the app looks for a newer release when it starts and shows an **Update** button. One click downloads
it, checks its signature and restarts. On Windows this runs the installer, also for a copy started from the zip. Version
1.0 has to be replaced by hand once.

## Build from source

Needs [Rust](https://rustup.rs): on Windows with the MSVC toolchain, on Linux with the
[Tauri system packages](https://tauri.app/start/prerequisites/#linux).

```sh
cargo run --manifest-path src-tauri/Cargo.toml --release --features tauri/custom-protocol
```

The built program is `src-tauri/target/release/totk-autobuild-manager` (`.exe` on Windows). A source build does not
update itself.

## Use

1. Close the game.
2. Choose any folder that holds your saves (see below).
3. If it holds several save folders, pick one at the top. Pick a slot, then the entry to replace.
4. Choose an included build or your own `.cai` or `.txt` file (or drop it on the window), and replace the entry.

To keep a build, select its entry and press **Save this build as a .cai file**. This only reads the save.

A save made before Autobuild was unlocked has no entries to replace; unlock it in the game and save first.

Changed files are copied to `autobuild-backups`, next to the slot folders (or inside a save that is not in a
`slot_*` folder), before each change. To undo, copy them back. Autobuild cannot be used inside shrines.

## Where your saves can be

The app searches the chosen folder for every folder that holds a `progress.sav`, whatever it is called. On Linux it
follows linked folders too, such as those EmuDeck makes.

| Source | Folder to choose |
|---|---|
| PC port (TotK Recomp) | the folder with `totk.exe` (Windows) or `totk` (Linux) |
| yuzu, Eden, Citron and relatives | the emulator's user folder (for example `%APPDATA%\eden` or `~/.local/share/eden`) or the game's save folder |
| Ryujinx | `%APPDATA%\Ryujinx`, `~/.config/Ryujinx` or the game's save folder; an import changes both of its copies, `0` and `1` |
| Switch, copied with JKSV or Checkpoint | the folder holding your backups; unpack zipped backups first |
| A shared `progress.sav` | the folder it is in |

On Linux the emulator folders are usually `~/.local/share/eden` (or `yuzu`, `citron`), `~/.config/Ryujinx`, or under
`~/.var/app` for Flatpak emulators. These are hidden: press Ctrl+H in the folder dialog, or type the path.

Copy the changed files back to the Switch with the same tool you used to copy them off. Changing saves on a console
needs homebrew and carries its own risk. Emulator and Switch support has been tested on copies of save files only, not
inside an emulator or on a console.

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
| Demon Dragon | The Demon Dragon | **Unreliable.** Choosing it throws Link and ends the preview: sometimes upward (a few units up to about 100), sometimes sideways, down or into terrain |
| Three dogs | One dog in each of the game's three coats | The preview shows all three; only one was seen after building |

## Pictures

The pictures are the game's own (`profile/cache/0/icon/Draft_NNN.png`), except for builds the game cannot draw.
Importing an included build also writes the matching picture from `pictures/` into that folder (numbers 900 and up,
never over another file) and points the entry at it. For any other blueprint the entry shows its part list while the
game has not drawn it, or has drawn it but not saved since: scroll the Autobuild list in game, save, press Reload.
Such an entry has no stored camera, so the app sets one from its size.
On yuzu-style emulators the pictures are in `nand/user/save/cache/0000000000000000/icon`; if there is no such folder
(or the save is a copy without it) entries show part lists.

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

```sh
cargo test --manifest-path src-tauri/Cargo.toml
```

`TOTK_SLOT=<slot folder>` makes the `real_slot` test read that slot (`-- --nocapture` prints it).

## Release

Set the new version in `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`, run `cargo test` to refresh `Cargo.lock`,
commit, then push a tag. The app's version has three numbers (`1.2.0`) and the tag drops a final `.0` (`v1.2`; a fix
`1.2.1` is tagged `v1.2.1`). GitHub Actions builds both platforms and publishes the release, and installed
copies offer it.

Updates are signed with a private key held in the repository secret `TAURI_SIGNING_PRIVATE_KEY`. Keep a copy of the key:
without it, installed copies cannot be updated.

## Disclaimer

An unofficial fan project, not affiliated with or endorsed by Nintendo. *The Legend of Zelda* and its game content
belong to Nintendo; the pictures in `pictures/` are cut from in-game screenshots. Keep your own backup of your saves.

## License

The code is under the [MIT License](LICENSE). It does not cover Nintendo's game content, including the pictures in
`pictures/`.
