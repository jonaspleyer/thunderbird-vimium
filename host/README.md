# `host/` — the JavaScript MailExtension (the `.xpi` source)

This directory is the **host layer** (AGENTS.md §2, decision `0001`): the actual
Thunderbird MailExtension. It owns everything that touches the DOM/XUL, the
`messenger.*`/WebExtension APIs, keyboard capture, and overlay rendering, and it
**loads and drives the wasm module** built from `crates/plugin`.

> **Status: scaffold.** The Rust/wasm side (`crates/`) is compiled and tested.
> The JS here is a faithful, documented scaffold of the entrypoints and wiring;
> it has **not** been run against a live Thunderbird build. Treat file-level
> behaviour as a plan to verify, not a verified fact. Where a claim is grounded
> in docs it is cited in `REPORT.md`.

Owner: interface side (Agent 1).

---

## 1. Entrypoint map — what each entry can and cannot reach

Thunderbird add-ons are **MailExtensions** (WebExtensions + a `messenger.*`
namespace). The decisive constraint is **where code may run**. The table maps
every entrypoint we use, what it reaches, whether wasm runs *in that same JS
realm* (so key handling is in-process — the perf-critical property, AGENTS.md
§0), and the matching source file here.

| Entrypoint | JS realm / process | Reaches | Runs wasm in-realm? | Our file |
|---|---|---|---|---|
| **Background script** | extension background (privileged-ish, own realm) | `messenger.*` APIs, storage, `scripting.*` registration, `commands`, coordinates other realms | yes, but **not** on the keystroke hot path — it is the coordinator/settings owner only | `background/background.js` |
| **`commands` API** | declared in manifest, fires in background | a handful of *extension* shortcuts (e.g. a global enable/disable toggle). **Cannot** rebind Thunderbird's own accelerators, not a general key-capture | n/a (just fires an event) | `manifest.json` + `background/background.js` |
| **`scripting.messageDisplay` / `message_display_scripts`** | content-script sandbox of the **displayed message** document | the HTML body of a displayed message (links/buttons inside the mail). Requires `messagesModify` or `messagesRead`+`scripting` | **yes** — wasm loads here; `f`-hints on the mail body are in-process | `content/message_display.js` |
| **`scripting.compose` / `compose_scripts`** | content-script sandbox of the **compose editor body** | the compose body **only** (not the subject line); `run_at` not honoured | **yes** — wasm loads here | `content/compose.js` |
| **`content_scripts`** | content-script sandbox of a **web page in a content tab** | ordinary web pages (Vimium's home turf) | yes | *(not scaffolded; phase ≥1 reuse of message_display path)* |
| **WebExtension Experiment** → injected script in `messenger.xhtml` | **privileged chrome**, parent process | the 3-pane chrome: folder tree, message list (virtualised `<tree>`-like widget), toolbars, tabs — the "menu itself" minus the out-of-scope menu bar (`0004`) | **yes** — the Experiment *injects a script into `messenger.xhtml`* that loads wasm there, so chrome key handling is **in-process**; the parent↔child/privileged hop is crossed only for genuinely privileged actions | `experiment/api.js` (+ `experiment/schema.json`), injecting `experiment/injected_chrome.js` |

**Not reachable by anything above:** the top menu bar (File/Edit/View/…) — and
it is out of scope anyway (`0004`). There is no supported WebExtension key API
for the main window (Bugzilla 1591730, open since 2019), which is *why* the
chrome path requires an Experiment. See `REPORT.md` §3–§4.

### The in-process rule (performance)

Each realm that captures keystrokes **loads its own wasm `VimiumSession`** and
handles keys locally: `keydown → session.handleEvent(event) → actions → apply`,
all in one JS task, no cross-realm/cross-process hop (AGENTS.md §0;
`REPORT.md` §6 items 3 & 6). The background script is **never** on the keystroke
path — it only owns settings and cross-realm coordination. The Experiment's
parent↔child boundary is crossed only for privileged *actions* (e.g. "select
this folder in the DB view"), never per keystroke.

---

## 2. How the wasm module is loaded and driven

`crates/plugin` builds to `pkg/` via `wasm-bindgen`. `pkg/` is generated and
git-ignored. Verified build path (run from the repo root):

```sh
# 1. compile the cdylib to wasm (verified: release artifact ~585 KB)
cargo build --release --target wasm32-unknown-unknown -p thunderbird-vimium-plugin
# 2. generate JS glue + trimmed wasm into host/pkg/ (needs `wasm-bindgen-cli`;
#    `cargo install wasm-bindgen-cli` — NOT run/verified in this scaffold)
wasm-bindgen --target web \
  target/wasm32-unknown-unknown/release/thunderbird_vimium_plugin.wasm \
  --out-dir host/pkg
# 3. optional: shrink with wasm-opt (binaryen)
```

Step 1 is verified here. Steps 2–3 are documented but not run (no
`wasm-bindgen-cli` installed in this environment). The chrome/Experiment realm
needs a `--target no-modules` build of step 2 instead (see §1 last row).

- **Content-script realms** (message display, compose, content tabs) are ES-module
  friendly: use the `--target web` output and `await init(wasmUrl)`, then
  `new VimiumSession()`.
- **The Experiment-injected chrome script** runs in a privileged, non-module
  scope: prefer the `--target no-modules` output (defines a global init) and
  instantiate the wasm from the packaged bytes. (This is the fiddliest load path;
  verify per Thunderbird version — see `REPORT.md` §3 on Experiment fragility.)

Driving contract (identical in every realm):

```js
const session = new VimiumSession();           // one per realm
// on a captured keydown:
const actions = session.handleEvent({           // plain object === tbv_contract::HostEvent
  t: "Key",
  v: { key: e.key, code: e.code,
       mods: { ctrl: e.ctrlKey, alt: e.altKey, shift: e.shiftKey, meta: e.metaKey },
       repeat: e.repeat }
});
applyActions(actions);                           // Array === Vec<tbv_contract::CoreAction>
```

`handleEvent` is **synchronous** (decision `0007`). Any action that needs
`messenger.*`/storage is run with a Promise by the host *after* applying, and its
result is fed back as another event (e.g. `{ t: "SettingsLoaded", v: [ ... ] }`).

---

## 3. File index

- `manifest.json` — MV3 MailExtension manifest: background, `commands` toggle,
  permissions, and the `experiment_apis` declaration.
- `background/background.js` — loads settings, registers the message-display /
  compose scripts, relays settings, owns the Experiment lifecycle. Coordinator
  only; not on the keystroke path.
- `content/message_display.js` — loads wasm in the displayed-message realm,
  captures keys, applies actions on the mail body. Phase 1 deliverable.
- `content/compose.js` — same engine in the compose-body realm. Phase 2.
- `experiment/schema.json` — the Experiment API surface exposed to the extension.
- `experiment/api.js` — the privileged parent-side implementation: injects the
  chrome script into `messenger.xhtml`, bridges privileged actions.
- `experiment/injected_chrome.js` — the script that runs *inside* `messenger.xhtml`,
  loads wasm, and handles chrome-UI keys in-process. Phase 3 (fragile).

See `REPORT.md` §7 for the phased build plan these files follow.
