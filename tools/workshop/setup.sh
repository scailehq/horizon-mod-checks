#!/usr/bin/env bash
# Puts everything one mod needs on a new Linux computer: Horizon's source and mod tool, its launcher, the lists of
# ready-made mods, and All the Mods 11. Safe to run again: what is there already is kept.
#
#   tools/workshop/setup.sh          # about 8 minutes, 4 GB
#
# CHOSEN="speed twin" leaves out what those checks don't need, for a computer that does a part of a run.
#
# It all goes in the folder $HZ (~/hz unless set). The saved copy of Horizon is in the project's files, see
# docs/frozen-build.md; $FROZEN says where when it's somewhere else.
set -euo pipefail
source "$(dirname "$0")/env.sh"
mkdir -p "$HZ"

needed_for() { [[ -z ${CHOSEN:-} || " $CHOSEN " == *" $1 "* ]]; }

steady() { # seconds, command: a download that hangs is stopped and tried again
  local n
  for n in 1 2 3; do
    timeout -k 5 "$1" "${@:2}" && return
    echo "Try $n didn't work or took over $1 s: ${*:2:3}"
  done
  return 1
}

at_commit() { # folder, address, commit
  [ -e "$1/.git" ] || git init -q "$1"
  git -C "$1" cat-file -e "$3^{commit}" 2>/dev/null || steady 120 git -C "$1" fetch -q --depth 1 "$2" "$3"
  git -C "$1" checkout -q --force "$3"
}

if [ "$(id -u)" = 0 ]; then
  packages=$(for p in libxkbcommon-x11-0 libasound2t64 libasound2-dev pkg-config; do dpkg -s "$p" >/dev/null 2>&1 || echo "$p"; done)
  [ -z "$packages" ] || { apt-get update -qq || true; apt-get install -qq -y $packages >/dev/null; }
fi
rustup target list --installed | grep -qx wasm32-unknown-unknown || steady 120 rustup target add wasm32-unknown-unknown >/dev/null 2>&1
# Horizon packs a mod that needs another mod with exactly this Rust.
if needed_for other-mods; then
  rustup toolchain list | grep -q '^1\.99\.1-' || steady 180 rustup toolchain install 1.99.1 --profile minimal >/dev/null 2>&1
fi
echo "Rust after $SECONDS s"

if [ ! -x "$HZ/launcher/horizon-launcher" ]; then
  mkdir -p "$HZ/launcher"
  tar -xzf "$FROZEN/$LAUNCHER_BUILD"/horizon-launcher-linux-x86_64.tar.gz -C "$HZ/launcher" --strip-components=0
  program=$(find "$HZ/launcher" -name horizon-launcher -type f | head -1)
  [ "$program" = "$HZ/launcher/horizon-launcher" ] || ln -sf "$program" "$HZ/launcher/horizon-launcher"
fi

# A tool from an older Horizon packs files a little differently than the one that everybody else has. GitHub keeps one for each version by itself
if [ -z "${GITHUB_ACTIONS:-}" ] && [ -d "$HZ/tool" ] && [ "$(cat "$HZ/tool/made-from" 2>/dev/null)" != "$COMMIT" ]; then
  rm -rf "$HZ/tool" "$HZ/perf"
fi

# A computer that got the built parts ready-made needs the source for only a few things
if needed_for rules || { needed_for speed && [ ! -x "$HZ/perf/horizon-perf" ]; } || [ ! -x "$HZ/tool/bin/cargo-horizon-mod" ] || [ ! -f "$HZ/launcher-work/launcher/native/source/$COMMIT/.pin" ]; then
  at_commit "$HZ/src" https://github.com/horizon-rust/horizon.git "$COMMIT"
fi
echo "Horizon's source after $SECONDS s"
if needed_for papers; then
  at_commit "$HZ/atm" https://github.com/AllTheMods/ATM-11.git 08e362476679449bd91af11cf3882fb834daf2e2 & atm=$!
  # Horizon's list changes daily, and has to be looked at right before a mod is started: always the newest.
  [ -e "$HZ/mods/.git" ] || steady 120 git clone -q --depth 1 https://github.com/horizon-rust/horizon-mods.git "$HZ/mods"
  git -C "$HZ/mods" fetch -q --depth 1 origin HEAD && git -C "$HZ/mods" checkout -q --force FETCH_HEAD
  wait $atm
  # The originals of the mods we have, so that a note in a MOD.md can be looked up.
  python3 "$(dirname "$0")/../mod-list/lists.py" --fetch >/dev/null || echo "Not every original could be fetched. Notes about them aren't looked up."
fi

# Horizon's own settings make this tool quick to run and slow to build. It only packs and checks files, and packs the very same
# ones without them (tried on five mods), so it is built in 2 minutes instead of 5.
[ -x "$HZ/tool/bin/cargo-horizon-mod" ] ||
  steady 600 cargo install -q --locked --config "$(dirname "$0")/quick-build.toml" --root "$HZ/tool" --path "$HZ/src/crates/cargo-horizon-mod" --target-dir "$HZ/tool/target"
rm -rf "$HZ/tool/target"
[ -n "${GITHUB_ACTIONS:-}" ] || echo "$COMMIT" > "$HZ/tool/made-from"
# Reads Horizon's speed captures and names the slowest parts
if needed_for speed && [ ! -x "$HZ/perf/horizon-perf" ]; then
  (cd "$HZ/src" && steady 600 cargo build -q --release -p horizon-perf --target-dir "$HZ/perf/target")
  mv "$HZ/perf/target/release/horizon-perf" "$HZ/perf/"
  rm -rf "$HZ/perf/target"
fi
echo "Ready in $HZ after $SECONDS s. Next: the twin run's own setup, see docs/porting-guide.md."
