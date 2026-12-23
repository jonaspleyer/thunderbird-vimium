// content/compose.js — the compose-body realm (phase 2).
//
// Same engine and driving contract as message_display.js, scoped to the compose
// editor body (the subject line is out of reach — REPORT.md §4A). The core's
// Insert mode keeps typing from being swallowed (FocusChanged{editable:true}).
//
// Status: scaffold. The hint-discovery, action-apply and key-capture wiring are
// identical to content/message_display.js; factor into a shared module when the
// real implementation lands (decision 0005 allows a small shared host module).

import initWasm, { VimiumSession } from "../pkg/thunderbird_vimium_plugin.js";

let session = null;

(async () => {
  await initWasm(messenger.runtime.getURL("pkg/thunderbird_vimium_plugin_bg.wasm"));
  session = new VimiumSession();
  // Tell the core focus is in an editable region so it drops to Insert mode.
  session.handleEvent({ t: "FocusChanged", v: { pane: "Compose", editable: true } });
  // Key capture + applyActions mirror content/message_display.js (scaffold).
})().catch((e) => console.error("[tbv] compose init failed", e));
