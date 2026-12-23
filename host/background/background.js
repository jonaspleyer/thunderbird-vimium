// background/background.js — the coordinator (NOT on the keystroke hot path).
//
// Responsibilities (decision 0001, host/README §1):
//   * own settings (read from browser.storage, push to realms as a RawSettings blob);
//   * register the message-display / compose content scripts that load wasm;
//   * own the `commands` toggle (global enable/disable);
//   * own the Experiment lifecycle for the chrome-UI path (phase 3).
//
// It must never be on the per-keystroke path: each content/chrome realm loads
// its own VimiumSession and handles keys locally (see host/README §1 "in-process
// rule"). This file only moves settings and coordinates.
//
// Status: scaffold — not verified against a live Thunderbird build.

const SETTINGS_KEY = "tbv.settings";

/** Read the opaque settings blob the core will merge with its defaults. */
async function loadRawSettings() {
  const stored = await messenger.storage.local.get(SETTINGS_KEY);
  // The host does NOT interpret settings (decision 0009, R3) — pass the blob through.
  return stored[SETTINGS_KEY] ?? {};
}

/** Register the content scripts that run (and load wasm) in message/compose realms. */
async function registerContentScripts() {
  // Message body (phase 1). Scripts only attach to messages opened AFTER
  // registration (REPORT.md §4A), so background also executeScripts into any
  // already-open displays on startup — omitted in this scaffold.
  await messenger.scripting.messageDisplay.registerScripts([
    {
      id: "tbv-message-display",
      js: ["content/message_display.js"],
      css: ["content/hints.css"]
    }
  ]);

  // Compose body (phase 2). `scripting.compose` is only exposed when the add-on
  // holds the `compose` permission (confirmed: Thunderbird docs,
  // scripting.compose API — requires `compose` + `scripting`). We do NOT request
  // `compose` yet (phase 1 is the message body only), so this namespace is
  // expected to be undefined for now — guard it so init never aborts. Add the
  // `compose` permission to manifest.json when phase 2 begins.
  if (messenger.scripting.compose) {
    await messenger.scripting.compose.registerScripts([
      {
        id: "tbv-compose",
        js: ["content/compose.js"],
        css: ["content/hints.css"]
      }
    ]);
  } else {
    console.info(
      "[tbv] scripting.compose unavailable (no `compose` permission) — " +
      "skipping compose scripts; this is expected in phase 1."
    );
  }
}

/** The global enable/disable toggle (the ONLY thing the `commands` API does here). */
messenger.commands.onCommand.addListener((command) => {
  if (command === "toggle-vimium") {
    // Broadcast enable/disable to realms; details omitted in scaffold.
    messenger.runtime.sendMessage({ t: "Toggle" }).catch(() => {});
  }
});

/** Relay the settings blob to a realm that asks for it. */
messenger.runtime.onMessage.addListener(async (msg) => {
  if (msg?.t === "GetSettings") {
    const raw = await loadRawSettings();
    // Shape matches tbv_contract::HostEvent::SettingsLoaded(RawSettings).
    return { t: "SettingsLoaded", v: raw };
  }
  return undefined;
});

(async () => {
  await registerContentScripts();
  // Phase 3 (chrome UI): start the Experiment-injected engine. Gated behind a
  // setting and a strict_min/max version; see REPORT.md §7 phase 3.
  // await messenger.VimiumChrome.attach();
})().catch((e) => console.error("[tbv] background init failed", e));
