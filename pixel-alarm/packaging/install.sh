#!/usr/bin/env bash
#
# Install pixel-alarm from a release build.
#
# Usage:
#   cargo build --release --workspace
#   ./packaging/install.sh              # install to /usr/local
#   PREFIX="$HOME/.local" ./packaging/install.sh
#   DESTDIR=/tmp/pkg PREFIX=/usr ./packaging/install.sh
#   ./packaging/install.sh uninstall
#
# DESTDIR is useful for building distribution packages; PREFIX selects the
# final runtime location and is also written into the systemd user unit.

set -euo pipefail

PREFIX="${PREFIX:-/usr/local}"
DESTDIR="${DESTDIR:-}"
ACTION="${1:-install}"

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd -- "$SCRIPT_DIR/.." && pwd)"
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}/release"

BINDIR="${DESTDIR}${PREFIX}/bin"
SHAREDIR="${DESTDIR}${PREFIX}/share/pixel-alarm"
APPLICATIONSDIR="${DESTDIR}${PREFIX}/share/applications"
ICONDIR="${DESTDIR}${PREFIX}/share/icons/hicolor/scalable/apps"
# share/systemd/user is searched for both /usr and ~/.local prefixes.
SYSTEMD_USER_DIR="${DESTDIR}${PREFIX}/share/systemd/user"

die() {
    printf 'install.sh: %s\n' "$*" >&2
    exit 1
}

need_binary() {
    local path="$1"
    [ -x "$path" ] || die "missing $path; run: cargo build --release --workspace"
}

install_files() {
    local binary
    for binary in pixel-alarm pixel-alarmd pixel-ring; do
        need_binary "$TARGET_DIR/$binary"
    done

    install -d "$BINDIR" "$SHAREDIR/sounds" "$SHAREDIR/fonts" \
        "$APPLICATIONSDIR" "$ICONDIR" "$SYSTEMD_USER_DIR"

    for binary in pixel-alarm pixel-alarmd pixel-ring; do
        install -m 0755 "$TARGET_DIR/$binary" "$BINDIR/$binary"
    done

    install -m 0644 "$ROOT"/assets/sounds/*.ogg "$SHAREDIR/sounds/"
    install -m 0644 "$ROOT"/assets/fonts/Silkscreen-Regular.ttf "$SHAREDIR/fonts/"
    install -m 0644 "$ROOT"/assets/fonts/OFL.txt "$SHAREDIR/fonts/OFL.txt"
    install -m 0644 "$ROOT"/assets/icons/pixel-alarm.svg "$ICONDIR/pixel-alarm.svg"
    install -m 0644 "$ROOT"/packaging/pixel-alarm.desktop \
        "$APPLICATIONSDIR/pixel-alarm.desktop"

    sed "s|/usr/local/bin/pixel-alarmd|$PREFIX/bin/pixel-alarmd|g" \
        "$ROOT/packaging/pixel-alarmd.service" > "$SYSTEMD_USER_DIR/pixel-alarmd.service"
    chmod 0644 "$SYSTEMD_USER_DIR/pixel-alarmd.service"

    printf 'Installed pixel-alarm under %s\n' "$PREFIX"
    printf '  binaries: %s\n' "$BINDIR"
    printf '  sounds:   %s\n' "$SHAREDIR/sounds"
    if [ -z "$DESTDIR" ]; then
        printf '\nEnable the daemon for the current user:\n'
        printf '  systemctl --user daemon-reload\n'
        printf '  systemctl --user enable --now pixel-alarmd\n'
        printf '\nThen launch Pixel Alarm from your application menu, or run: %s/pixel-alarm\n' "$PREFIX/bin"
    fi
}

uninstall_files() {
    rm -f "$BINDIR/pixel-alarm" "$BINDIR/pixel-alarmd" "$BINDIR/pixel-ring"
    rm -f "$SHAREDIR"/sounds/*.ogg
    rm -f "$SHAREDIR"/fonts/Silkscreen-Regular.ttf "$SHAREDIR"/fonts/OFL.txt
    rm -f "$APPLICATIONSDIR/pixel-alarm.desktop"
    rm -f "$ICONDIR/pixel-alarm.svg"
    rm -f "$SYSTEMD_USER_DIR/pixel-alarmd.service"
    rmdir --ignore-fail-on-non-empty "$SHAREDIR/sounds" "$SHAREDIR/fonts" "$SHAREDIR" 2>/dev/null || true
    printf 'Removed pixel-alarm files from %s\n' "$PREFIX"
    printf 'Your alarms.toml and custom sounds were left untouched.\n'
}

case "$ACTION" in
    install)
        install_files
        ;;
    uninstall)
        uninstall_files
        ;;
    -h|--help|help)
        sed -n '2,17p' "${BASH_SOURCE[0]}"
        ;;
    *)
        die "unknown action '$ACTION' (use install or uninstall)"
        ;;
esac
