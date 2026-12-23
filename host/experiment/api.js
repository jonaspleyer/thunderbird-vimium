// experiment/api.js — privileged parent-side Experiment implementation.
//
// Runs in Thunderbird's parent (chrome) process with access to internals. Its
// job is to INJECT experiment/injected_chrome.js into each messenger.xhtml main
// window; that injected script loads wasm and handles chrome-UI keys IN-PROCESS
// (host/README §1). This parent code is crossed only for privileged actions the
// injected script cannot do locally (REPORT.md §6 item 6).
//
// Reference implementation for binding into the main window: tbkeys
// (REPORT.md §3). This is the fragile, version-sensitive part — it binds to TB
// internals that change across releases (pin strict_min/max_version).
//
// Status: scaffold — NOT verified against a live Thunderbird build.

/* global ExtensionCommon, Services */

var VimiumChrome = class extends ExtensionCommon.ExtensionAPI {
  getAPI(context) {
    const injected = new WeakSet();

    const injectInto = (win) => {
      if (injected.has(win)) return;
      // Load injected_chrome.js into the chrome window's scope. In this
      // privileged, non-module scope prefer the wasm-bindgen `--target
      // no-modules` build (host/README §2) and instantiate from packaged bytes.
      Services.scriptloader.loadSubScript(
        context.extension.rootURI.resolve("experiment/injected_chrome.js"),
        win
      );
      injected.add(win);
    };

    return {
      VimiumChrome: {
        async attach() {
          // Enumerate open 3-pane windows and hook future ones.
          for (const win of Services.wm.getEnumerator("mail:3pane")) injectInto(win);
          // A windowListener for future windows is registered here (omitted).
        },
        async detach() {
          // Tear down injected engine + listeners in every window (scaffold).
        },
        async performAction(action) {
          // Apply a privileged CoreAction against the DB view / folder tree.
          // e.g. action.t === "MoveSelection" -> move the DB-view selection.
          // Implemented per TB version; scaffold returns nothing.
          return undefined;
        }
      }
    };
  }
};
