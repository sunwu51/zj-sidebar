#!/usr/bin/env bash
# Install the Herdr App mod, its private helper and a personal sidebar layout.
set -euo pipefail

usage() {
  echo "usage: bash herdr/install.sh [--helper /path/to/zjsb-helper] [--activate | --mod-only]"
}

here=$(cd -- "$(dirname -- "$0")" && pwd)
app_dir=${HERDR_APP_HOME:-"$HOME/.config/herdr-app"}
mod=zjsb-project-panel
helper=
mode=
while [ "$#" -gt 0 ]; do
  case "$1" in
    --helper) if [ "$#" -lt 2 ] || [ -n "$helper" ]; then usage >&2; exit 2; fi; helper=$2; shift ;;
    --activate|--mod-only) if [ -n "$mode" ]; then usage >&2; exit 2; fi; mode=$1 ;;
    --help|-h) usage; exit 0 ;;
    *) usage >&2; exit 2 ;;
  esac
  shift
done
if [ "$mode" != --mod-only ]; then
  command -v node >/dev/null || { echo "Install Node.js for the sidebar layout, or pass --mod-only." >&2; exit 1; }
fi

if [ -z "$helper" ]; then
  command -v cargo >/dev/null && command -v rustc >/dev/null || {
    echo "Install Rust or pass --helper with a helper built from this checkout." >&2
    exit 1
  }
  host=$(rustc -vV | sed -n 's/^host: //p')
  cargo build --release --locked --target "$host" --manifest-path "$here/../helper/Cargo.toml"
  helper="${CARGO_TARGET_DIR:-"$here/../helper/target"}/$host/release/zjsb-helper"
fi

test -f "$helper" && test -x "$helper" || { echo "Helper is not executable: $helper" >&2; exit 1; }
command -v herdr-app >/dev/null || { echo "Install Herdr App and its CLI first." >&2; exit 1; }
herdr-app check "$here/$mod"

mods="$app_dir/mods"
mkdir -p "$mods"
stage=$(mktemp -d "$mods/.$mod.XXXXXX")
trap 'rm -rf -- "$stage"' EXIT
mkdir "$stage/bin"
install -m 755 "$helper" "$stage/bin/zjsb-helper"
files=(data.js diff-data.js ui.js git-ui.js git-actions-ui.js sessions-ui.js main.js mod.json)
for file in "${files[@]}"; do
  install -m 644 "$here/$mod/$file" "$stage/$file"
done
if [ ! -e "$mods/$mod" ]; then
  mv "$stage" "$mods/$mod"
else
  mkdir -p "$mods/$mod/bin"
  mv -f "$stage/bin/zjsb-helper" "$mods/$mod/bin/zjsb-helper"
  for file in "${files[@]}"; do mv -f "$stage/$file" "$mods/$mod/$file"; done
fi
printf 'Installed %s\n' "$mods/$mod"
if [ "$mode" = --mod-only ]; then
  printf 'Open the Herdr command palette and choose “Open Git + Sessions Split Pane”.\n'
else
  node "$here/sidebar-layout.mjs" "$app_dir" "$mode"
fi
