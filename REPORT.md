% Reusing Vimium inside Thunderbird — Feasibility & Strategy
% Investigation report
% 2026-12-23

## 1. Executive summary

**Short answer: partially — and it depends heavily on *which* part of Thunderbird you
want to control.**

Thunderbird is, under the hood, a Gecko (Firefox) application, and its add-on model is
the same **WebExtension** model that Vimium already targets. That is the good news: the
packaging format, the `manifest.json`, the `chrome.*` / `browser.*` APIs and the content-script
injection mechanism are all things Vimium is already written against.

The bad news is that a WebExtension in Thunderbird can only inject ordinary content
scripts into a **narrow set of documents** — the body of a *displayed message*, the body
of a *compose* window, and web pages opened in content tabs. It **cannot** inject a normal
content script into Thunderbird's own application window: the 3‑pane interface (folder
pane, message list/thread tree, toolbars, menus, tab bar). That chrome UI is privileged
and off‑limits to standard extensions.

So the feasibility splits cleanly in two:

| Target you want "`F`‑to‑hint" on | Feasible with reused Vimium code? | Mechanism |
|---|---|---|
| **The displayed e‑mail body** (links/buttons inside a message) | **Yes, cleanly** | `messageDisplayScripts` / `scripting.messageDisplay` |
| **The compose editor body** | **Yes, cleanly** | `composeScripts` / `scripting.compose` |
| **A web page in a content tab** | **Yes** (this is Vimium's home turf) | normal `content_scripts` |
| **The application chrome itself** — folder pane, message list, toolbars, menus ("the menu itself") | **Only via a privileged *Experiment API*** | parent‑scope script injected into `messenger.xhtml` |

If "work inside the menu itself" means *navigate the whole Thunderbird UI with the
keyboard*, that requires the **Experiment** route, which is the hard, maintenance‑heavy
path — and crucially, the part of Vimium you can reuse there is only its *DOM / rendering /
keyboard* core, not its extension plumbing. The clickable‑element heuristics also need
real work because the Thunderbird UI is built from **XUL / custom elements**, not the plain
HTML tags Vimium looks for.

A realistic, high‑value first deliverable is the message‑body / compose link‑hinting
extension (the first three rows above). It reuses Vimium almost verbatim and ships on
[addons.thunderbird.net](https://addons.thunderbird.net) without experiments. Full
chrome‑UI control is a credible phase 2, but budget for ongoing breakage on every
Thunderbird release.

---

## 2. How Vimium is built (what we are trying to reuse)

Vimium (vendored here as a submodule at `vimium/`, tag `v2.4.2-78-ge66c09c2`, MIT‑licensed)
is a **Manifest V3** WebExtension with three cooperating layers:

**a) Content scripts** — injected at `document_start` into `<all_urls>`, `all_frames: true`,
`match_about_blank: true`. This is the bulk of the interesting code and the part worth
reusing:

- `lib/` — browser‑agnostic utilities: `dom_utils.js`, `rect.js`, `keyboard_utils.js`,
  `handler_stack.js` (the event‑bubbling dispatcher), `utils.js`, `settings.js`.
- `content_scripts/` — the features: `link_hints.js` (60 KB — the "`F`" feature you want),
  `scroller.js`, `mode_*.js` (normal / insert / visual / find key‑handling modes),
  `hud.js`, `vomnibar.js`, `marks.js`, and the orchestrator `vimium_frontend.js`.

**b) A background service worker** (`background_scripts/main.js`, ~35 KB) — owns settings,
command dispatch, tab/frame bookkeeping, the omnibar completion engine, and cross‑frame
hint coordination. It leans on `tabs`, `scripting`, `webNavigation`, `bookmarks`,
`history`, `sessions`, `search`, `storage` — most of which are **browser‑oriented and
irrelevant or absent in a mail client**.

**c) Extension pages** (`pages/`) — options page, help dialog, HUD, vomnibar, all loaded
as iframes via `content_scripts/ui_component.js`.

### How the content layer talks to the browser

The important finding for portability: the content‑script layer's dependence on extension
APIs is **small and well‑contained**. Across `content_scripts/` + `lib/` the entire
`chrome.*` surface is:

```
 23  chrome.runtime.sendMessage      (talk to background)
 14  chrome.storage.session
  5  chrome.storage.sync             (settings)
  5  chrome.storage.onChanged
  5  chrome.runtime.getURL           (resource URLs)
  4  chrome.runtime.onMessage
  2  chrome.storage.local
  1  chrome.tabs.sendMessage
```

That is the whole shim surface. Everything else — finding clickable elements, drawing hint
markers, capturing keystrokes, scrolling — is plain DOM code. Vimium even ships
`lib/chrome_api_stubs.js`, which fakes exactly these APIs for its test harness; it is a
ready‑made template for a Thunderbird adapter.

### How Vimium finds "elements" for `F`

`link_hints.js` + `dom_utils.js` locate hintable elements with **CSS selectors and XPath
over HTML tag names and ARIA roles**: `a`, `button`, `input`, `select`, `textarea`,
`[onclick]`, `[role=button|link|option|...]`, `[contenteditable]`, `[tabindex]`, and a
heuristic for class names containing `button`/`btn`. It then filters by visibility using
`getBoundingClientRect()` and `getComputedStyle()`. **This assumption — that clickable
things are HTML elements — is the single biggest reuse caveat for the chrome‑UI target**
(see §5 and §7).

---

## 3. How Thunderbird extensions actually work (the constraint)

Thunderbird add-ons are **MailExtensions**: WebExtensions with an extra `messenger.*`
namespace (an alias of `browser.*`) for mail‑specific APIs. Both Manifest V2 and V3 are
supported on current releases. So far, so compatible.

The decisive limitation is **where content scripts may run**. Thunderbird's documentation
is explicit that content scripts apply to *documents loaded into tabs / message / compose
views* — not to the application's own UI. Concretely:

- **`messageDisplayScripts`** (manifest `message_display_scripts`) or the newer
  **`scripting.messageDisplay.registerScripts()`** inject JS+CSS into the document of a
  **displayed message**. Requires `messagesModify` (or `messagesRead` + `scripting`).
  *Scripts only apply to messages opened after registration.*
- **`composeScripts`** (manifest `compose_scripts`) / **`scripting.compose`** inject into
  the **compose editor body** — note: *body only, not the subject line*, and `run_at` is
  not honoured.
- **`content_scripts`** work for ordinary **web pages in content tabs** exactly as in
  Firefox.
- **`commands`** registers a handful of user‑rebindable keyboard shortcuts for the
  *extension itself* (e.g. a global "toggle"). It cannot rebind Thunderbird's built‑in
  commands and is not a general key‑capture mechanism.

What is **not** reachable by any of the above: the folder pane, the message list/thread
tree, toolbars, the menu bar, the tab strip — i.e. the "chrome". There is no supported
WebExtension API to inject scripts there, and there has been an **open feature request for
a keyboard‑shortcut API for the main window since 2019** ([Bugzilla
1591730](https://bugzilla.mozilla.org/show_bug.cgi?id=1591730)) that is still unresolved.

### The only door into the chrome: Experiment APIs

To touch the main window you must write a **WebExtension Experiment**: privileged
JavaScript that runs in Thunderbird's *parent* (chrome) process with full access to
internal objects, exposed to your extension through a custom API. This is exactly how the
existing [**tbkeys**](https://github.com/wshanks/tbkeys) add‑on binds keys to functions in
the main window. Experiments:

- can reach `mail3PaneWindow`, the folder tree, the DB view, `messenger.xhtml`, etc.;
- are **not** permitted on Firefox release/beta, but **are** allowed in Thunderbird and on
  [addons.thunderbird.net](https://addons.thunderbird.net);
- are explicitly **unstable** — they bind to Thunderbird internals that change frequently.
  Since TB 102/115 the 3‑pane tabs each load in their own `browser` element and
  child/parent experiment code is split across process boundaries
  ([TB 115 migration notes](https://developer.thunderbird.net/add-ons/updating/tb115/adapt-to-changes-in-thunderbird-103-115)).

This is the crux of the whole project: **reaching "the menu itself" means owning an
Experiment that re‑injects a Vimium‑derived DOM engine into the chrome document and keeps
up with Thunderbird internals release by release.**

---

## 4. Feasibility by target

### 4A. Message body & compose body — *feasible, high reuse* ✅

Here Thunderbird gives you a genuine (if sandboxed) HTML document and a *real* WebExtension
context, so `chrome.runtime`, `chrome.storage`, messaging and `getURL` all exist and behave
as Vimium expects. Reuse is close to verbatim:

- Register `link_hints.js`, `scroller.js`, `mode_*.js`, `hud.js` and their `lib/`
  dependencies as message‑display / compose scripts.
- Keep a trimmed background script for settings + the hint‑coordination messages.
- The clickable‑element heuristics already fit, because an e‑mail body *is* HTML
  (`<a>`, `<button>`, images, etc.).

Caveat: each message renders in its own frame, and registered scripts only attach to
*newly* opened messages — so on install you must also `executeScript` into already‑open
views, and you re‑pay Vimium's per‑frame init cost on every message you open (see §6).

### 4B. Full application chrome ("the menu itself") — *feasible only via Experiment* ⚠️

What you'd reuse: Vimium's **rendering and interaction core** — the hint‑marker generation
and overlay drawing in `link_hints.js`, the `linkHintKeystrokeQueue` logic, `rect.js`,
`keyboard_utils.js`, `handler_stack.js`, and `scroller.js`. These operate on *a* DOM and,
with adaptation, can operate on the chrome document's DOM.

What you'd have to replace or rewrite:

1. **All extension plumbing.** In the privileged scope there is no content‑script sandbox
   and the `chrome.runtime` messaging / `chrome.storage` surface from §2 is either absent
   or different. You shim those ~8 call sites against an Experiment bridge (`storage.*`
   can be proxied to real `browser.storage` via `callParentAsyncFunction`‑style plumbing).
2. **The element model.** The chrome UI is **XUL + custom elements**: `toolbarbutton`,
   `menu`/`menuitem`, `menulist`, and the message list is a virtualized `<tree>`‑like
   widget whose "rows" are not individual focusable DOM nodes. Vimium's HTML‑centric
   selectors will find almost nothing useful here. You must extend the clickable
   heuristics to XUL widgets, and for the virtualized message list you likely need a
   *bespoke* hinting path driven by the DB view / selection APIs rather than by DOM
   scanning.
3. **Cross‑frame coordination.** Vimium's `HintCoordinator` orchestrates hints across
   frames via the background page and `webNavigation` frame IDs. In the chrome window you
   have a different frame topology (each 3‑pane sub‑area is its own `browser`), so this
   layer must be re‑imagined.
4. **Keyboard capture & command routing** so Vim keys don't collide with Thunderbird's own
   accelerators, and an *insert/pass‑through* mode for when focus is in a real text field
   (search box, compose). Vimium already has the *mode* abstraction for this — reuse it.

Verdict: reuse is **real but partial** — roughly Vimium's "view/controller for a single
document" survives; its "extension application" is rebuilt.

---

## 5. Reuse scorecard

| Vimium component | Reusable for 4A (message/compose)? | Reusable for 4B (chrome)? | Notes |
|---|---|---|---|
| `lib/keyboard_utils.js`, `lib/rect.js`, `lib/handler_stack.js` | ✅ as‑is | ✅ as‑is | Pure, browser‑agnostic. The easiest wins. |
| `lib/dom_utils.js` | ✅ mostly | 🟡 adapt | Visibility maths reusable; clickable detection is HTML‑biased. |
| `content_scripts/link_hints.js` | ✅ mostly | 🟡 heavy adapt | Marker/overlay/keystroke logic reusable; element discovery needs XUL + virtualized‑list rework. |
| `content_scripts/scroller.js` | ✅ | 🟡 | Scrolls a DOM; chrome panes scroll differently. |
| `content_scripts/mode*.js`, `hud.js` | ✅ | ✅ with shimmed messaging | Mode state machine is a good fit for a modal UI. |
| `lib/settings.js` | 🟡 shim | 🟡 shim | Depends on `chrome.storage.sync`; proxy it. |
| `vomnibar.js` + completion engine | 🟡 | 🟡 | Browser‑URL oriented; a mail "command palette" would be a rewrite. |
| `background_scripts/*` | 🟡 trim hard | ❌ mostly | Full of `tabs`/`history`/`bookmarks`/`search` logic irrelevant to mail. |
| `pages/*` (options/help UI) | ✅ | ✅ | Plain HTML pages; reuse with edited key tables. |
| `chrome.*` API calls (§2) | ✅ native | 🟡 shim | ~8 distinct calls — small, contained adapter. |

---

## 6. Performance caveats of reusing Vimium's code

Reusing Vimium's design brings Vimium's performance profile, which was tuned for *web
pages*, into a *mail client* where the usage pattern (open many messages fast) is different.

1. **Per‑view re‑initialization.** Vimium injects ~15 scripts at `document_start` and runs
   full `installModes()` + settings load **in every frame**. In Thunderbird a message‑display
   script re‑runs this *on every message you open*. Opening/arrow‑keying through a mailbox
   quickly means paying that init repeatedly. Mitigation: trim the injected set to just the
   hinting/scroll/key modules; cache settings in memory; register scripts rather than
   re‑`executeScript`.
2. **`querySelectorAll("*")` + forced reflow.** Link‑hint discovery walks *all* elements and
   calls `getBoundingClientRect()` / `getComputedStyle()` per candidate, which forces
   layout. Fine for a typical e‑mail; **pathological** for the message list if you ever point
   it at a tree with thousands of rows. For the chrome list you should *not* DOM‑scan — drive
   hints from the virtualized view model instead.
3. **Global capture listeners on every event.** `vimium_frontend.js` installs capturing
   listeners for `keydown/keypress/keyup/click/focus/blur/mousedown/scroll` and bubbles each
   through `handlerStack`. Per‑keystroke it also checks `chrome.runtime?.id`. Negligible on a
   page; in the chrome window it competes with Thunderbird's own hot‑path handlers, so scope
   listeners tightly and remove them when the mode is inactive.
4. **Settings via `chrome.storage.sync` per frame + `onChanged` broadcasts.** Multiply by
   every open message frame. Load once in the background and push to frames.
5. **MV3 service‑worker lifecycle.** Vimium's background assumes a worker that can be killed
   and restarted; combined with Thunderbird's own background‑script semantics this adds
   state‑rehydration overhead. Keep the background minimal so cold starts are cheap.
6. **Experiment process hops (4B only).** Every parent↔child call in an Experiment crosses a
   process boundary (`callParentAsyncFunction`). Chatty per‑keystroke designs will feel
   laggy; keep the key handling *inside* the injected chrome script and cross the boundary
   only for genuinely privileged actions.

None of these are blockers for the message/compose extension; items 2, 3 and 6 are the ones
that decide whether a full chrome‑UI version feels snappy.

---

## 7. Recommended strategy for a true Thunderbird extension

A phased plan that front‑loads value and defers the fragile parts.

### Phase 0 — Scaffold the MailExtension
- Create a Thunderbird MailExtension: a `manifest.json` (MV3) with
  `browser_specific_settings.gecko.id`, an `applications`/`gecko` strict‑min‑version, a
  background script, and the `commands` entry for a global toggle.
- Vendor the needed Vimium `lib/` + `content_scripts/` files (keep the submodule as the
  upstream source of truth; copy/transpile into a `src/` the build controls so you can shim
  `chrome.*`). Preserve the MIT licence + attribution.
- Decide the build: Vimium builds with Deno + `make.js`; you only need a small bundler step
  that assembles the injected scripts and rewrites the ~8 API call sites. (A Rust/WASM
  component is **not** needed — a Thunderbird add-on is JS/HTML/CSS packaged as an `.xpi`;
  see §9.)

### Phase 1 — Hints in the message body (ship this first)
- Register `link_hints.js` + deps via `messageDisplayScripts` / `scripting.messageDisplay`.
- Minimal background: settings store + hint‑coordination relay (`messagesModify` or
  `messagesRead`+`scripting` permission).
- Bind `F`/`f` through the mode machinery already in the injected scripts; use the
  `commands` API only for a top‑level enable/disable.
- Handle "register applies to new messages only" by `executeScript`‑ing into already‑open
  displays on startup.
- **Deliverable:** keyboard link‑hinting + scrolling inside e‑mails. No experiments → ATN‑shippable.

### Phase 2 — Hints in the compose window
- Same engine via `composeScripts` / `scripting.compose`. Scope to the body (subject line
  is out of reach). Provide an insert/normal mode so typing isn't swallowed.

### Phase 3 (optional, hard) — The application chrome
- Author an **Experiment API** that injects a Vimium‑derived DOM engine into
  `messenger.xhtml` (tbkeys is the reference implementation for binding into the main
  window).
- Extend clickable detection to XUL/custom elements (`toolbarbutton`, `menuitem`,
  `menulist`, tab buttons).
- For the message list / folder tree, implement a **view‑model‑driven** hinting path (hints
  map to DB‑view indices / folder nodes and invoke selection APIs), *not* DOM scanning.
- Shim `chrome.storage`/messaging over a parent↔child bridge; keep key handling in‑process.
- Gate this behind a setting and pin a `strict_min_version`/`strict_max_version`; plan to
  re‑test and likely patch on **every** Thunderbird ESR/release bump.

### Cross‑cutting
- A shared **settings schema** and options page (reuse `pages/options.*` with mail‑relevant
  key tables).
- A thin **compat adapter** module that is the *only* place `chrome.*`/`messenger.*` is
  touched, so phases 1–3 share one shim and the upstream Vimium diff stays small.

---

## 8. Risks & maintenance

- **Experiment fragility (Phase 3):** binds to Thunderbird internals; expect breakage on
  releases. This is the dominant long‑term cost.
- **Upstream drift:** Vimium is actively developed; keeping the submodule current means
  re‑applying your shim. Minimise edits to vendored files; concentrate changes in the
  adapter.
- **ATN policy:** experiment‑using add‑ons are accepted on addons.thunderbird.net but
  scrutinised and must declare min/max versions; the non‑experiment Phases 1–2 are
  low‑friction.
- **Licensing:** Vimium is MIT — reuse/modification/redistribution is fine with the licence
  text and attribution retained.

---

## 9. One thing to confirm — the Rust scaffold

The repository was initialised as a **Rust/Cargo** project (`Cargo.toml`, `src/main.rs`).
A Thunderbird extension is fundamentally **JavaScript + HTML + CSS** packaged as an `.xpi`;
there is no supported way to write the extension itself in Rust. Rust→WASM could only play a
side role (e.g. a heavy pure‑computation helper called from JS), which this project does not
obviously need. Worth clarifying the intent before committing to a toolchain — the practical
build here is JS‑centric (a small bundler over the vendored Vimium sources).

---

## 10. Sources

- [messageDisplayScripts API](https://webextension-api.thunderbird.net/en/mv2/messageDisplayScripts.html)
- [scripting.messageDisplay API](https://webextension-api.thunderbird.net/en/mv2/scripting.messageDisplay.html)
- [composeScripts API](https://webextension-api.thunderbird.net/en/mv3/composeScripts.html)
- [commands API](https://webextension-api.thunderbird.net/en/mv3/commands.html)
- [WebExtension Experiments — introduction](https://webextension-api.thunderbird.net/en/115/experiments/introduction.html)
- [Adapt to changes in Thunderbird 103–115](https://developer.thunderbird.net/add-ons/updating/tb115/adapt-to-changes-in-thunderbird-103-115)
- [Bugzilla 1591730 — request for a main‑window keyboard‑shortcut API (open since 2019)](https://bugzilla.mozilla.org/show_bug.cgi?id=1591730)
- [tbkeys — keybinding add‑on using a main‑window experiment](https://github.com/wshanks/tbkeys)
- [Vimium source (vendored submodule)](https://github.com/philc/vimium)
