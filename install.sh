#!/bin/sh
# Installs Autobuild Manager for the current user: no root, nothing outside the home folder.
# The app updates itself afterwards. To remove it: sh install.sh --uninstall
set -eu

repo=AbrahamYB/Autobuild-Manager
id=totk-autobuild-manager

main() {
    data=${XDG_DATA_HOME:-$HOME/.local/share}
    folder=$data/autobuild-manager
    app=$folder/Autobuild-Manager.AppImage
    entry=$data/applications/$id.desktop
    icon=$data/icons/hicolor/256x256/apps/$id.png

    if [ "${1:-}" = --uninstall ]; then
        rm -f "$app" "$entry" "$icon"
        rmdir "$folder" 2>/dev/null || true
        echo "Autobuild Manager is removed. Your saves and their backups were not touched."
        return
    fi

    [ "$(uname -m)" = x86_64 ] || { echo "Autobuild Manager needs a 64-bit x86 computer." >&2; exit 1; }

    mkdir -p "$folder" "${entry%/*}" "${icon%/*}"
    echo "Downloading Autobuild Manager..."
    fetch "https://github.com/$repo/releases/latest/download/Autobuild-Manager-x86_64.AppImage" "$app.part"
    chmod +x "$app.part"
    mv "$app.part" "$app"
    fetch "https://raw.githubusercontent.com/$repo/main/src-tauri/icons/icon.png" "$icon"

    cat > "$entry" <<EOF
[Desktop Entry]
Type=Application
Name=Autobuild Manager
Comment=Import Autobuild blueprints into Tears of the Kingdom saves
Exec="$app"
Icon=$id
Categories=Game;
Terminal=false
StartupWMClass=$id
EOF
    update-desktop-database "${entry%/*}" 2>/dev/null || true

    echo "Installed. Open Autobuild Manager from your application menu."
    command -v fusermount3 >/dev/null || command -v fusermount >/dev/null ||
        echo "If it does not start, install your distribution's FUSE package (fuse3)."
}

fetch() {
    if command -v curl >/dev/null; then
        curl -fL --progress-bar -o "$2" "$1"
    elif command -v wget >/dev/null; then
        wget -q -O "$2" "$1"
    else
        echo "Install curl or wget first." >&2
        exit 1
    fi
}

# called last, so a half-downloaded script does nothing
main "$@"
