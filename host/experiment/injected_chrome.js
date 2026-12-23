// experiment/injected_chrome.js — runs INSIDE messenger.xhtml (chrome realm).
//
// Loaded by experiment/api.js into the main window's privileged scope. This is
// where chrome-UI key handling happens IN-PROCESS: it loads the wasm
// VimiumSession and drives it on captured keystrokes, exactly like the content
// scripts, so the hot path never crosses the parent↔child boundary (AGENTS.md
// §0; REPORT.md §6 item 6). Only privileged ACTIONS it can't apply locally are
// handed back to the parent API (VimiumChrome.performAction).
//
// Key differences from the content-script realms:
//   * Element model is XUL/custom elements (toolbarbutton, menuitem, menulist),
//     NOT plain HTML — hint discovery must handle these (REPORT.md §4B).
//   * The message list is a VIRTUALISED widget: hint/navigate it from the DB-view
//     model (row indices), NEVER a DOM scan (AGENTS.md §0; REPORT.md §6 item 2).
//   * The menu bar is out of scope — never captured or hinted (decision 0004).
//
// Status: scaffold — the fragile, version-sensitive path. NOT verified.

(function (win) {
  let session = null;

  // Current pane model → tbv_contract::Pane. Pane switching is Ctrl-w h/j/k/l
  // (decision 0002); the core emits SwitchPane{dir} and this realm moves focus.
  function discoverChromeTargets(/* pane */) {
    // For FolderTree / toolbars: query XUL widgets (toolbarbutton, treechildren,
    // menulist...). For MessageList: enumerate DB-view rows, NOT the DOM.
    return []; // scaffold
  }

  function applyActions(actions) {
    for (const a of actions) {
      switch (a.t) {
        case "RequestHintTargets":
          applyActions(session.handleEvent({
            t: "HintTargets",
            v: { targets: discoverChromeTargets(a.v.pane) }
          }));
          break;
        case "MoveSelection":
        case "SwitchPane":
        case "Scroll":
        case "Activate":
          // These touch privileged chrome state (DB view, folder tree, focus):
          // apply locally if possible, else hand to the parent API.
          win.VimiumChrome?.performAction?.(a);
          break;
        // ShowHints/UpdateHints/HideHints render a XUL overlay (scaffold);
        // EnterMode/PassThrough/Noop: nothing to apply.
        default:
          break;
      }
    }
  }

  function onKeyDown(e) {
    if (!session) return;
    const actions = session.handleEvent({
      t: "Key",
      v: {
        key: e.key, code: e.code,
        mods: { ctrl: e.ctrlKey, alt: e.altKey, shift: e.shiftKey, meta: e.metaKey },
        repeat: e.repeat
      }
    });
    if (actions.some((a) => a.t !== "PassThrough")) e.preventDefault();
    applyActions(actions);
  }

  // Load wasm (prefer --target no-modules in this scope; see host/README §2),
  // construct the session, then capture keys. Scaffold: wiring only.
  // init_no_modules(wasmBytes).then(() => { session = new VimiumSession(); ... });
  win.addEventListener("keydown", onKeyDown, true);
})(this);
