// content/message_display.js — the displayed-message realm (phase 1 deliverable).
//
// Loads the wasm VimiumSession IN THIS REALM and handles keys in-process
// (AGENTS.md §0). This is the `f`-to-hint feature on the body of a mail.
//
// Status: scaffold — not verified against a live Thunderbird build.

import initWasm, { VimiumSession } from "../pkg/thunderbird_vimium_plugin.js";

let session = null;

/** Discover hintable targets in the message body (host-side; decision 0009). */
function discoverHintTargets() {
  // A mail body IS plain HTML (REPORT.md §4A), so a bounded querySelectorAll over
  // actionable tags is acceptable here (NOT for the virtualised chrome list).
  const nodes = document.querySelectorAll(
    "a[href], button, input, textarea, select, [role=button], [role=link], [onclick]"
  );
  const targets = [];
  window.__tbvTargets = new Map();
  nodes.forEach((el, i) => {
    // Visibility filtering omitted in scaffold; cache id -> element for Activate.
    window.__tbvTargets.set(i, el);
    targets.push({ id: i, text: (el.textContent || el.value || "").trim() });
  });
  return targets;
}

/** Apply one batch of CoreActions the (synchronous) core returned. */
function applyActions(actions) {
  for (const a of actions) {
    switch (a.t) {
      case "RequestHintTargets":
        // Feed discovery straight back as a follow-up event (still synchronous).
        applyActions(session.handleEvent({ t: "HintTargets", v: { targets: discoverHintTargets() } }));
        break;
      case "ShowHints":
      case "UpdateHints":
        renderHints(a.v.hints, a.v.active);
        break;
      case "HideHints":
        clearHints();
        break;
      case "Activate": {
        const el = window.__tbvTargets?.get(a.v.target);
        if (el) el.click();
        clearHints();
        break;
      }
      case "Scroll":
        applyScroll(a.v);
        break;
      case "EnterMode":
      case "Noop":
      case "PassThrough":
        break; // PassThrough: do NOT preventDefault (let Thunderbird handle it).
      default:
        break;
    }
  }
}

function renderHints(/* hints, active */) { /* draw overlay markers (CSS) — scaffold */ }
function clearHints() { /* remove overlay — scaffold */ }
function applyScroll(/* delta */) { /* scroll the body — scaffold */ }

function onKeyDown(e) {
  if (!session) return;
  const actions = session.handleEvent({
    t: "Key",
    v: {
      key: e.key,
      code: e.code,
      mods: { ctrl: e.ctrlKey, alt: e.altKey, shift: e.shiftKey, meta: e.metaKey },
      repeat: e.repeat
    }
  });
  // Only preventDefault when we consumed the key (anything other than PassThrough).
  if (actions.some((a) => a.t !== "PassThrough")) e.preventDefault();
  applyActions(actions);
}

(async () => {
  await initWasm(messenger.runtime.getURL("pkg/thunderbird_vimium_plugin_bg.wasm"));
  session = new VimiumSession();
  // Prime settings once (core merges the blob).
  const s = await messenger.runtime.sendMessage({ t: "GetSettings" });
  if (s) session.handleEvent(s);
  // Capture-phase so we see keys before the page; scope tightly (AGENTS.md §0).
  window.addEventListener("keydown", onKeyDown, true);
})().catch((e) => console.error("[tbv] message_display init failed", e));
