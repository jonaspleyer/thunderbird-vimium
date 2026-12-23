#!/usr/bin/env bash
#
# build.sh — build the Rust core to wasm and bundle the whole add-on into a
# single .xpi that can be loaded into Thunderbird.
#
# Output: dist/thunderbird-vimium-<version>.xpi  (version read from host/manifest.json)
#
# The compiled wasm is OS-independent; this script only needs a Rust toolchain
# with the wasm32-unknown-unknown target, a matching `wasm-bindgen-cli`, and
# either `zip` or Python for packaging. It runs on Linux, macOS and Windows
# (git-bash). `wasm-opt` (binaryen) is used if present, otherwise skipped.
#
# Build flavour (decision 0012): the DEFAULT is a DEBUG build, which includes
# step logging (the `logging` feature) and is unoptimised. Pass --release (or set
# TBV_RELEASE=1) for the optimised, logging-free artifact that gets shipped: it
# links no `log` dependency and emits no logging code.
#
#   ./scripts/build.sh            # debug  (default): logging ON, unoptimised
#   ./scripts/build.sh --release  # release: logging OFF, optimised + wasm-opt
#
# NOTE: debug wasm is much larger and slower than release and is NOT
# representative of real latency — benchmark and ship the --release build only.
#
# Env:
#   TBV_SKIP_WASM_BINDGEN_INSTALL=1  do not auto-install wasm-bindgen-cli; fail
#                                    instead if the matching version is absent
#                                    (CI installs it with a prebuilt binary).
#   TBV_RELEASE=1                    same as passing --release.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$ROOT"

CRATE="thunderbird-vimium-plugin"
WASM_NAME="thunderbird_vimium_plugin"   # crate name with hyphens -> underscores
HOST="host"
PKG="$HOST/pkg"
DIST="dist"

log()  { printf '\033[1;34m[build]\033[0m %s\n' "$*"; }
die()  { printf '\033[1;31m[build:error]\033[0m %s\n' "$*" >&2; exit 1; }

PY="$(command -v python3 || command -v python || true)"

# --- build flavour (decision 0012: default debug, with logging) --------------
PROFILE="debug"
for arg in "$@"; do
  case "$arg" in
    --release) PROFILE="release" ;;
    --debug)   PROFILE="debug" ;;
    *) die "unknown argument: $arg (use --release or --debug)" ;;
  esac
done
[ "${TBV_RELEASE:-0}" = "1" ] && PROFILE="release"

# --- read versions -----------------------------------------------------------
PLUGIN_VERSION="$(grep -m1 '"version"' "$HOST/manifest.json" \
  | sed -E 's/.*"version"[[:space:]]*:[[:space:]]*"([^"]+)".*/\1/')"
[ -n "$PLUGIN_VERSION" ] || die "could not read version from $HOST/manifest.json"

# wasm-bindgen-cli MUST match the wasm-bindgen crate version from Cargo.lock,
# or glue generation errors out. Derive it so there is a single source of truth.
WB_VERSION="$(awk '/^name = "wasm-bindgen"$/{f=1} f&&/^version = /{gsub(/[",]/,"");print $3; exit}' Cargo.lock)"
[ -n "$WB_VERSION" ] || die "could not read wasm-bindgen version from Cargo.lock"

log "plugin version $PLUGIN_VERSION ; required wasm-bindgen $WB_VERSION"

# --- ensure the wasm target --------------------------------------------------
if command -v rustup >/dev/null 2>&1; then
  rustup target list --installed | grep -qx wasm32-unknown-unknown \
    || rustup target add wasm32-unknown-unknown
fi

# --- ensure a matching wasm-bindgen-cli --------------------------------------
need_install=1
if command -v wasm-bindgen >/dev/null 2>&1; then
  have="$(wasm-bindgen --version | awk '{print $2}')"
  if [ "$have" = "$WB_VERSION" ]; then
    need_install=0
  else
    log "found wasm-bindgen $have but need $WB_VERSION"
  fi
fi
if [ "$need_install" -eq 1 ]; then
  if [ "${TBV_SKIP_WASM_BINDGEN_INSTALL:-0}" = "1" ]; then
    die "wasm-bindgen-cli $WB_VERSION required but not found (auto-install disabled)"
  fi
  log "installing wasm-bindgen-cli $WB_VERSION (may take a few minutes)…"
  cargo install wasm-bindgen-cli --version "$WB_VERSION" --locked
fi

# --- 1. compile the core to wasm --------------------------------------------
if [ "$PROFILE" = "release" ]; then
  log "compiling $CRATE -> wasm (RELEASE: optimised, logging OFF, no \`log\` dep)…"
  cargo build --release --target wasm32-unknown-unknown -p "$CRATE"
  WASM_IN="target/wasm32-unknown-unknown/release/${WASM_NAME}.wasm"
else
  log "compiling $CRATE -> wasm (DEBUG: unoptimised, logging ON)…"
  cargo build --target wasm32-unknown-unknown -p "$CRATE" --features logging
  WASM_IN="target/wasm32-unknown-unknown/debug/${WASM_NAME}.wasm"
fi
[ -f "$WASM_IN" ] || die "expected wasm not found: $WASM_IN"

# --- 2. generate JS glue + wasm into host/pkg (ES-module target) -------------
log "wasm-bindgen --target web -> $PKG"
rm -rf "$PKG"
wasm-bindgen --target web --out-dir "$PKG" "$WASM_IN"

# --- 3. optional size optimisation ------------------------------------------
if [ "$PROFILE" != "release" ]; then
  log "debug build — skipping wasm-opt"
elif command -v wasm-opt >/dev/null 2>&1; then
  log "wasm-opt -Oz"
  wasm-opt -Oz "$PKG/${WASM_NAME}_bg.wasm" -o "$PKG/${WASM_NAME}_bg.wasm"
else
  log "wasm-opt not found — skipping (optional size pass)"
fi

# --- 4. package host/ into the .xpi (manifest.json at the zip root) ----------
mkdir -p "$DIST"
XPI="$DIST/thunderbird-vimium-${PLUGIN_VERSION}.xpi"
rm -f "$XPI"
log "packaging -> $XPI"
if command -v zip >/dev/null 2>&1; then
  ( cd "$HOST" && zip -r -X -FS "../$XPI" . -x '.gitignore' -x '*/.DS_Store' >/dev/null )
elif [ -n "$PY" ]; then
  "$PY" - "$HOST" "$XPI" <<'PYEOF'
import os, sys, zipfile
host, xpi = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(xpi, "w", zipfile.ZIP_DEFLATED) as z:
    for root, _dirs, files in os.walk(host):
        for name in sorted(files):
            if name in (".gitignore", ".DS_Store"):
                continue
            full = os.path.join(root, name)
            arc = os.path.relpath(full, host).replace(os.sep, "/")  # zip uses '/'
            z.write(full, arc)
PYEOF
else
  die "need 'zip' or Python to build the .xpi"
fi

log "done: $XPI  (profile: $PROFILE)"
[ "$PROFILE" = "release" ] || log "reminder: this is a DEBUG build (logging on, unoptimised) — use --release to ship"
ls -l "$XPI" 2>/dev/null || true
