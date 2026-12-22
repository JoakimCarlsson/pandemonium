#!/bin/sh
#
# Packs the browser helper into the archive the window downloads when the reader
# turns the browser on, and its checksum: the release build of `pandemonium-browser`
# with the Chromium Embedded Framework runtime it needs, English as the only
# locale. It packs for the system it runs on.
#
#   scripts/bundle-browser.sh <archive>
#
# The helper is read from `$PANDEMONIUM_BROWSER_BUILD`, which defaults to
# `build/release` under the checkout; build it first with
# `CARGO_TARGET_DIR=build cargo build --release -p pm-browser-helper`. The
# runtime files are read from the same folder, where the build puts them beside
# the helper; `$PANDEMONIUM_BROWSER_RUNTIME` names another folder holding them.
# On macOS it names the folder holding `Chromium Embedded Framework.framework`.
#
# Exit status: 0 on success, 1 on a missing input or a failed step.

set -eu

# fail: prints a message to standard error and ends the script.
#   $1 the message.
fail() {
    echo "error: $1" >&2
    exit 1
}

# bundle_linux: lays out the Linux archive: the helper and the runtime files
# beside it, since the helper finds `libcef.so` next to itself.
#   $1 the folder with the helper, $2 the folder with the runtime, $3 the output folder.
bundle_linux() {
    cp "$1/pandemonium-browser" "$3/pandemonium-browser"
    for file in "$2"/*.so "$2"/*.so.* "$2"/*.pak "$2"/*.bin "$2"/*.dat "$2"/*.json; do
        [ -f "$file" ] || continue
        case "$(basename "$file")" in
            archive.json) ;;
            *) cp "$file" "$3/" ;;
        esac
    done
    mkdir -p "$3/locales"
    cp "$2/locales/en-US.pak" "$3/locales/"
    chmod 0755 "$3/pandemonium-browser"
    strip "$3/pandemonium-browser" 2>/dev/null || true
}

# bundle_windows: lays out the Windows archive: the helper and the runtime files beside it.
#   $1 the folder with the helper, $2 the folder with the runtime, $3 the output folder.
bundle_windows() {
    cp "$1/pandemonium-browser.exe" "$3/pandemonium-browser.exe"
    for file in "$2"/*.dll "$2"/*.pak "$2"/*.bin "$2"/*.dat "$2"/*.json; do
        [ -f "$file" ] || continue
        cp "$file" "$3/"
    done
    mkdir -p "$3/locales"
    cp "$2/locales/en-US.pak" "$3/locales/"
}

# write_plist: writes the Info.plist of an application bundle.
#   $1 the path of the Info.plist, $2 the executable's name, $3 the bundle identifier.
write_plist() {
    cat > "$1" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>$2</string>
  <key>CFBundleIdentifier</key><string>$3</string>
  <key>CFBundleName</key><string>$2</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSUIElement</key><string>1</string>
</dict>
</plist>
EOF
}

# bundle_macos: lays out the macOS archive: an application bundle holding the
# helper, the framework and the four subprocess bundles the framework starts,
# signed ad hoc, and a `pandemonium-browser` launcher that starts it.
#   $1 the folder with the helper, $2 the folder with the framework, $3 the output folder.
bundle_macos() {
    framework="Chromium Embedded Framework.framework"
    [ -d "$2/$framework" ] || fail "no $framework in $2"
    app="$3/pandemonium-browser.app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Frameworks"
    cp "$1/pandemonium-browser" "$app/Contents/MacOS/pandemonium-browser"
    write_plist "$app/Contents/Info.plist" pandemonium-browser io.github.joakimcarlsson.pandemonium.browser
    cp -R "$2/$framework" "$app/Contents/Frameworks/"
    for kind in "" " (GPU)" " (Renderer)" " (Plugin)" " (Alerts)"; do
        name="pandemonium-browser Helper$kind"
        bundle="$app/Contents/Frameworks/$name.app"
        mkdir -p "$bundle/Contents/MacOS"
        cp "$1/pandemonium-browser" "$bundle/Contents/MacOS/$name"
        write_plist "$bundle/Contents/Info.plist" "$name" "io.github.joakimcarlsson.pandemonium.browser.helper"
    done
    codesign --force --deep --sign - "$app"
    cat > "$3/pandemonium-browser" <<'LAUNCHER'
#!/bin/sh
here=$(CDPATH= cd -- "$(dirname -- "$(readlink -f -- "$0")")" && pwd)
exec "$here/pandemonium-browser.app/Contents/MacOS/pandemonium-browser" "$@"
LAUNCHER
    chmod 0755 "$3/pandemonium-browser"
}

[ $# -eq 1 ] || { echo "usage: $0 <archive>" >&2; exit 1; }
archive="$1"
root="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
built="${PANDEMONIUM_BROWSER_BUILD:-$root/build/release}"
runtime="${PANDEMONIUM_BROWSER_RUNTIME:-$built}"

scratch="${TMPDIR:-$HOME/.cache}"
mkdir -p "$scratch"
out="$(mktemp -d "$scratch/pandemonium-bundle.XXXXXX")"
trap 'rm -rf "$out"' EXIT
mkdir -p "$out/stage"

case "$(uname -s)" in
    Linux)
        [ -f "$built/pandemonium-browser" ] || fail "no $built/pandemonium-browser; build it first"
        [ -f "$runtime/libcef.so" ] || fail "no libcef.so in $runtime"
        bundle_linux "$built" "$runtime" "$out/stage"
        ;;
    Darwin)
        [ -f "$built/pandemonium-browser" ] || fail "no $built/pandemonium-browser; build it first"
        bundle_macos "$built" "$runtime" "$out/stage"
        ;;
    MINGW* | MSYS* | CYGWIN*)
        [ -f "$built/pandemonium-browser.exe" ] || fail "no $built/pandemonium-browser.exe; build it first"
        bundle_windows "$built" "$runtime" "$out/stage"
        ;;
    *)
        fail "no browser bundle for $(uname -s)"
        ;;
esac

mkdir -p "$(dirname "$archive")"
tar -czf "$archive" -C "$out/stage" .
(cd "$(dirname "$archive")" && sha256sum "$(basename "$archive")" > "$(basename "$archive").sha256")
