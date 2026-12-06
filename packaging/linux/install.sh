#!/bin/sh
# Install davboard from the unpacked release archive: the command, the entry
# in the application menu, the icon, the metadata a software centre reads and
# the licence texts. Shipped in the archive scripts/dist.sh builds; run from
# there.
#
#   ./install.sh                for this user, under ~/.local
#   sudo PREFIX=/usr/local ./install.sh
#   ./install.sh --uninstall    remove what it installed (same PREFIX)
#
# The menu entry starts the command by its full path: a desktop session does
# not have ~/.local/bin on its PATH on every distribution.
set -eu

here="$(cd "$(dirname "$0")" && pwd)"
prefix="${PREFIX:-$HOME/.local}"
bin="$prefix/bin"
applications="$prefix/share/applications"
icons="$prefix/share/icons/hicolor/scalable/apps"
licenses="$prefix/share/licenses/davboard"
metainfo="$prefix/share/metainfo"
appstream=io.github.kyellsen.davboard.metainfo.xml

refresh() {
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$applications" >/dev/null 2>&1 || true
    fi
}

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$bin/davboard" "$applications/davboard.desktop" "$icons/davboard.svg" \
        "$metainfo/$appstream"
    rm -rf "$licenses"
    refresh
    echo "davboard removed from $prefix."
    echo "Without a sign-out on the board beforehand its access is still in the"
    echo "keyring and among the devices of your account on the server."
    echo "${XDG_CONFIG_HOME:-$HOME/.config}/davboard holds no password and can be deleted."
    exit 0
fi

if [ "$#" -gt 0 ]; then
    echo "usage: $0 [--uninstall]" >&2
    exit 2
fi

mkdir -p "$bin" "$applications" "$icons" "$licenses" "$metainfo"
install -m 755 "$here/davboard" "$bin/davboard"
install -m 644 "$here/davboard.svg" "$icons/davboard.svg"
install -m 644 "$here/LICENSE" "$here/THIRD-PARTY-LICENSES.md" "$licenses/"
install -m 644 "$here/$appstream" "$metainfo/$appstream"
sed "s|^Exec=davboard\$|Exec=$bin/davboard|" "$here/davboard.desktop" \
    >"$applications/davboard.desktop"
chmod 644 "$applications/davboard.desktop"
refresh

echo "davboard installed: $bin/davboard, and an entry in the application menu."
case ":$PATH:" in
    *":$bin:"*) ;;
    *) echo "$bin is not on your PATH: start it from the menu, or add it for the command." ;;
esac
