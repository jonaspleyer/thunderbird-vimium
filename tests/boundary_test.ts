// WASM-boundary end-to-end test (layer "B").
//
// Loads the *actual built* wasm bundle (host/pkg, produced by scripts/build.sh)
// in Deno, feeds it `HostEvent`s exactly as the JS host would, and asserts the
// `CoreAction`s that come back across the serde-wasm-bindgen boundary. This
// exercises the shipping artifact and the Rust<->WASM contract itself — the one
// thing the pure-Rust `cargo test`s cannot cover.
//
// Prereq: run `./scripts/build.sh` first so host/pkg/ exists.
// Run:     deno test --allow-read tests/boundary_test.ts

import init, { VimiumSession } from "../host/pkg/thunderbird_vimium_plugin.js";

// Load the wasm from bytes (no fetch / no DOM needed).
const wasmBytes = await Deno.readFile(
  new URL("../host/pkg/thunderbird_vimium_plugin_bg.wasm", import.meta.url),
);
await init({ module_or_path: wasmBytes });

// --- tiny dependency-free assert helpers (keep the test offline) -------------
function assert(cond: unknown, msg: string): asserts cond {
  if (!cond) throw new Error("assertion failed: " + msg);
}
type Action = { t: string; v?: unknown };
const tags = (actions: Action[]) => actions.map((a) => a.t);
function has(actions: Action[], t: string): boolean {
  return actions.some((a) => a.t === t);
}

// --- event constructors mirroring tbv_contract::HostEvent --------------------
function key(
  k: string,
  code: string,
  mods: Partial<{ ctrl: boolean; alt: boolean; shift: boolean; meta: boolean }> = {},
): unknown {
  return {
    t: "Key",
    v: {
      key: k,
      code,
      mods: { ctrl: false, alt: false, shift: false, meta: false, ...mods },
      repeat: false,
    },
  };
}
function hintTargets(n: number): unknown {
  const targets = Array.from({ length: n }, (_, i) => ({ id: i, text: `t${i}` }));
  return { t: "HintTargets", v: { targets } };
}

// --- tests -------------------------------------------------------------------

Deno.test("session constructs and handleEvent returns an array", () => {
  const s = new VimiumSession();
  const out = s.handleEvent(key("x", "KeyX")) as Action[];
  assert(Array.isArray(out), "handleEvent must return an array of actions");
});

Deno.test("pressing 'f' enters hint mode and requests targets", () => {
  const s = new VimiumSession();
  const out = s.handleEvent(key("f", "KeyF")) as Action[];
  assert(has(out, "EnterMode"), "expected EnterMode, got " + tags(out).join(","));
  assert(has(out, "RequestHintTargets"), "expected RequestHintTargets, got " + tags(out).join(","));
});

Deno.test("supplying hint targets yields hints to show", () => {
  const s = new VimiumSession();
  s.handleEvent(key("f", "KeyF"));
  const out = s.handleEvent(hintTargets(3)) as Action[];
  const show = out.find((a) => a.t === "ShowHints" || a.t === "UpdateHints") as
    | { t: string; v: { hints: unknown[] } }
    | undefined;
  assert(show !== undefined, "expected ShowHints/UpdateHints, got " + tags(out).join(","));
  assert(Array.isArray(show.v.hints) && show.v.hints.length > 0, "expected non-empty hints");
});

Deno.test("Escape leaves hint mode", () => {
  const s = new VimiumSession();
  s.handleEvent(key("f", "KeyF"));
  s.handleEvent(hintTargets(3));
  const out = s.handleEvent(key("Escape", "Escape")) as Action[];
  assert(
    has(out, "HideHints") || has(out, "EnterMode"),
    "expected HideHints/EnterMode on Escape, got " + tags(out).join(","),
  );
});
