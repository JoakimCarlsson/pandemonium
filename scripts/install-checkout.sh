#!/bin/sh
#
# Installs this checkout as pandemonium-local, or as pandemonium-preview when
# given `preview`, or, given `server`, installs only the headless
# pandemonium-server. The harness that runs the agents is part of the program,
# so nothing else is installed.
#
#   scripts/install-checkout.sh [local|preview|server]
#
# The window and the browser helper are built from this checkout, with the CEF
# runtime the helper's build provides. Where files go: `PANDEMONIUM_BIN_DIR`
# (default `~/.local/bin`) for the programs, `PANDEMONIUM_LIB_DIR` (default
# `~/.local/lib`) for the helper and its runtime, `XDG_DATA_HOME` for the
# launcher and icons. Build output goes to `CARGO_TARGET_DIR`, default `build`.

set -eu

BIN_DIR="${PANDEMONIUM_BIN_DIR:-$HOME/.local/bin}"
APPS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
ICONS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor"
MAC_APPS_DIR="${PANDEMONIUM_APP_DIR:-$HOME/Applications}"
TARGET_DIR="${CARGO_TARGET_DIR:-build}"
export CARGO_TARGET_DIR="$TARGET_DIR"
CHANNEL="local"
NAME="pandemonium-local"
TITLE="Pandemonium Local"

# Selects the channel to install and the names that go with it.
select_channel() {
    CHANNEL="$1"
    NAME="pandemonium-$CHANNEL"
    case "$CHANNEL" in
        preview) TITLE="Pandemonium Preview" ;;
        *) TITLE="Pandemonium Local" ;;
    esac
}

# Prints an error and exits.
fail() {
    echo "error: $*" >&2
    exit 1
}

# Prints `--locked` unless .cargo/config.toml points the build at the oh-my-crab
# and rustle checkouts on disk. Then it moves Cargo.lock to those checkouts'
# versions instead, since the lock still pins the released tags.
lock_flag() {
    if [ -f .cargo/config.toml ]; then
        cargo update --quiet -p rustle -p omc-session >&2
    else
        echo --locked
    fi
}

# Adds the editor's icon to the user's hicolor theme, one size per picture.
install_icons() {
    pngs="$1"
    svg="$2"
    for png in "$pngs"/pandemonium-*.png; do
        size="${png##*-}"
        size="${size%.png}"
        [ "$size" -le 512 ] || continue
        mkdir -p "$ICONS_DIR/${size}x${size}/apps"
        install -m 0644 "$png" "$ICONS_DIR/${size}x${size}/apps/pandemonium.png"
    done
    mkdir -p "$ICONS_DIR/scalable/apps"
    install -m 0644 "$svg" "$ICONS_DIR/scalable/apps/pandemonium.svg"
    command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t "$ICONS_DIR" >/dev/null 2>&1 || true
}

# Adds the launcher entry.
install_desktop_entry() {
    mkdir -p "$APPS_DIR"
    sed -e "s|^Exec=pandemonium|Exec=$BIN_DIR/$NAME|" \
        -e "s|^Name=Pandemonium|Name=$TITLE|" \
        packaging/pandemonium.desktop > "$APPS_DIR/$NAME.desktop"
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APPS_DIR" >/dev/null 2>&1 || true
}

# Adds the app bundle.
install_app_bundle() {
    mkdir -p "$MAC_APPS_DIR"
    scripts/bundle-macos.sh "$TARGET_DIR/release/pandemonium" "$MAC_APPS_DIR/$TITLE.app" \
        "$TITLE" "io.github.joakimcarlsson.pandemonium.$CHANNEL"
    echo "installed $MAC_APPS_DIR/$TITLE.app"
}

# Installs the browser helper on Linux, built from this checkout with its CEF runtime: the bundle the window would download goes to the lib folder, and a link named pandemonium-browser to its launcher goes beside the window, where the window looks for it. Exits with an error when it cannot be built or bundled.
install_browser() {
    [ "$(uname -s)" = Linux ] || return 0
    lock_flag >/dev/null
    cargo build --release -j 8 -p pm-browser-helper || fail "the embedded browser could not be built"
    export PANDEMONIUM_BROWSER_BUILD="$PWD/$TARGET_DIR/release"
    lib="${PANDEMONIUM_LIB_DIR:-$HOME/.local/lib}/pandemonium-browser"
    archive="build/dist/pandemonium-browser-linux-x86_64.tar.gz"
    scripts/bundle-browser.sh "$archive" || fail "the embedded browser could not be bundled"
    rm -rf "$lib"
    mkdir -p "$lib"
    tar -xzf "$archive" -C "$lib"
    rm -f "$BIN_DIR/pandemonium-browser"
    ln -s "$lib/pandemonium-browser" "$BIN_DIR/pandemonium-browser"
}

# Builds and installs the window, which carries the local server in its `--server` mode.
install_editor() {
    revision="$(git rev-parse --short HEAD 2>/dev/null || echo unknown)"
    echo "building pandemonium $CHANNEL at $revision"
    lock_flag >/dev/null
    PANDEMONIUM_CHANNEL="$CHANNEL" cargo build --release -j 8 -p pandemonium
    mkdir -p "$BIN_DIR"
    install -m 0755 "$TARGET_DIR/release/pandemonium" "$BIN_DIR/$NAME"
    install_browser
    case "$(uname -s)" in
        Linux)
            install_icons assets/brand/png assets/brand/pandemonium.svg
            install_desktop_entry
            ;;
        Darwin) install_app_bundle ;;
    esac
    echo "installed $("$BIN_DIR/$NAME" --server --version) ($revision) to $BIN_DIR/$NAME"
}

# Builds and installs the headless server alone.
install_server() {
    echo "building pandemonium-server"
    cargo build --release -j 8 $(lock_flag) -p pm-server
    mkdir -p "$BIN_DIR"
    install -m 0755 "$TARGET_DIR/release/pandemonium-server" "$BIN_DIR/pandemonium-server"
    echo "installed $("$BIN_DIR/pandemonium-server" --version) to $BIN_DIR/pandemonium-server"
}

# Installs what was asked for and warns when it is not on the PATH.
main() {
    command -v cargo >/dev/null 2>&1 || fail "'cargo' is required but was not found"
    case "${1:-local}" in
        local | preview) select_channel "${1:-local}"; install_editor ;;
        server) install_server ;;
        *) fail "usage: $0 [local|preview|server]" ;;
    esac
    case ":$PATH:" in
        *":$BIN_DIR:"*) ;;
        *) echo "note: $BIN_DIR is not on your PATH" ;;
    esac
}

main "$@"
