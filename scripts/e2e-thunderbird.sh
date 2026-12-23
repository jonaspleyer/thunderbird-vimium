#!/usr/bin/env bash
#
# e2e-thunderbird.sh — first-pass end-to-end check against a REAL Thunderbird.
#
# Launches a headless Thunderbird with a fresh, EMPTY profile, connects over
# Marionette, installs the bundled .xpi as a temporary add-on, runs a tiny smoke
# assertion, then always quits Thunderbird and deletes the throwaway profile.
#
# Assumes `thunderbird` is on PATH. Needs the Marionette Python client:
#     pip install marionette_driver
# (This is the only extra dependency; it is Mozilla's official client.)
#
# This is a STARTING POINT for layer "D": it proves the harness — clean launch,
# add-on install, teardown — works. Real behavioural assertions (synthesising
# keystrokes against the 3-pane, checking selection/folders) build on top of
# this once the host JS is past scaffold stage.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$ROOT"

PORT="${TBV_MARIONETTE_PORT:-2828}"
TB_BIN="${TBV_THUNDERBIRD:-thunderbird}"

command -v "$TB_BIN" >/dev/null 2>&1 || { echo "error: '$TB_BIN' not on PATH" >&2; exit 1; }
python3 -c "import marionette_driver" 2>/dev/null \
  || { echo "error: need the Marionette client -> pip install marionette_driver" >&2; exit 1; }

# Build a fresh bundle so we test the real artifact.
./scripts/build.sh
XPI="$(ls -1t dist/thunderbird-vimium-*.xpi | head -1)"
[ -f "$XPI" ] || { echo "error: no .xpi in dist/" >&2; exit 1; }
XPI="$(cd "$(dirname "$XPI")" && pwd)/$(basename "$XPI")"   # absolutise

# --- fresh, empty profile; guaranteed cleanup --------------------------------
PROFILE="$(mktemp -d "${TMPDIR:-/tmp}/tbv-e2e-profile.XXXXXX")"
TB_LOG="$(mktemp "${TMPDIR:-/tmp}/tbv-e2e-tb.XXXXXX.log")"   # Thunderbird's own output
TB_PID=""
cleanup() {
  [ -n "$TB_PID" ] && kill "$TB_PID" 2>/dev/null || true
  wait 2>/dev/null || true
  rm -rf "$PROFILE" "$TB_LOG"
  echo "[e2e] cleaned up profile $PROFILE"
}
trap cleanup EXIT INT TERM

# Minimal prefs: enable Marionette + experiments, silence first-run/update/telemetry noise.
cat > "$PROFILE/user.js" <<EOF
user_pref("marionette.port", $PORT);
user_pref("extensions.experiments.enabled", true);
user_pref("extensions.autoDisableScopes", 0);
user_pref("extensions.update.enabled", false);
user_pref("app.update.enabled", false);
user_pref("app.update.auto", false);
user_pref("datareporting.policy.dataSubmissionEnabled", false);
user_pref("datareporting.healthreport.uploadEnabled", false);
user_pref("toolkit.telemetry.enabled", false);
user_pref("mail.shell.checkDefaultClient", false);
user_pref("mailnews.start_page.enabled", false);
user_pref("mail.provider.suppress_default_current_weight", 1);
user_pref("mail.rights.version", 999);
EOF

echo "[e2e] launching headless Thunderbird (profile: $PROFILE, marionette: $PORT)"
# MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1 lets Marionette run privileged chrome scripts
# (required by recent Thunderbird) — needed to drive the 3-pane UI later.
# Thunderbird's own stdout/stderr (Marionette INFO lines, graphics warnings, and
# the benign "Exiting due to channel error." it prints on shutdown) goes to a log
# file, not the terminal — only our own [e2e] lines show, and the log is dumped
# only if something fails.
MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1 "$TB_BIN" -no-remote -headless -marionette -profile "$PROFILE" >"$TB_LOG" 2>&1 &
TB_PID=$!

# --- wait for the Marionette port to open ------------------------------------
echo -n "[e2e] waiting for Marionette"
for _ in $(seq 1 60); do
  if (exec 3<>"/dev/tcp/127.0.0.1/$PORT") 2>/dev/null; then exec 3>&- 3<&-; echo " — up"; break; fi
  kill -0 "$TB_PID" 2>/dev/null || { echo; echo "error: Thunderbird exited early" >&2; exit 1; }
  echo -n "."; sleep 1
done

# --- drive it: install the add-on temporarily and smoke-check ----------------
set +e
python3 - "$XPI" "$PORT" <<'PY'
import sys
from marionette_driver.marionette import Marionette
from marionette_driver.addons import Addons

xpi, port = sys.argv[1], int(sys.argv[2])
m = Marionette(host="127.0.0.1", port=port, socket_timeout=120)
m.start_session()
try:
    addon_id = Addons(m).install(xpi, temp=True)
    print(f"[e2e] installed temporary add-on: {addon_id}")
    assert addon_id, "add-on install returned no id"

    with m.using_context("chrome"):
        app = m.execute_script("return Services.appinfo.name;")
    print(f"[e2e] host application: {app}")
    assert app == "Thunderbird", f"expected Thunderbird, got {app!r}"

    print("[e2e] PASS")
finally:
    try:
        m.quit()
    except Exception:
        pass
PY
rc=$?
set -e
if [ "$rc" -ne 0 ]; then
  echo "[e2e] marionette step failed (rc=$rc) — last Thunderbird log lines:" >&2
  tail -n 50 "$TB_LOG" >&2
  exit "$rc"
fi

echo "[e2e] done"
