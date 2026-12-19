#!/usr/bin/env bash
# Point this workspace at the latest oh-my-crab and rustle instead of their tags.
#
# Clones both repositories next to this one (default branch, depth 1) unless
# they already exist, and writes a `.cargo/config.toml` that patches every one
# of their crates to the clone. CI runs this before building so a change here
# never waits for a release of either; the tags in the manifests only matter
# when releasing.
#
# Arguments: none.
# Output: the written `.cargo/config.toml` on standard output.
# Exit status: non-zero when a clone or a write fails.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
parent="$(dirname "$root")"

# Print a path in the form cargo reads: Windows form under Git Bash, unchanged elsewhere.
# Arguments: the path.
native_path() {
  if command -v cygpath >/dev/null; then cygpath -m "$1"; else echo "$1"; fi
}

# Print the patch table of one sibling repository, cloning it when missing.
# Arguments: the repository name.
patch_table() {
  local name="$1" dir="$parent/$1" crate
  [ -d "$dir" ] || git clone --quiet --depth 1 "https://github.com/JoakimCarlsson/$name" "$dir"
  echo "[patch.\"https://github.com/JoakimCarlsson/$name\"]"
  for crate in "$dir"/crates/*/; do
    crate="${crate%/}"
    if [ -f "$crate/Cargo.toml" ]; then
      echo "$(basename "$crate") = { path = \"$(native_path "$crate")\" }"
    fi
  done
}

mkdir -p "$root/.cargo"
{
  patch_table oh-my-crab
  patch_table rustle
} >"$root/.cargo/config.toml"
cat "$root/.cargo/config.toml"
