# CLAUDE.md

This file is loaded automatically at the start of every Claude session. It imports the
project's agent guide and the ledger of ratified decisions so that both are always in
context. **Read the imported `AGENTS.md` in full before doing any work**, and open the full
text of any decision record before implementing the behaviour it governs.

@AGENTS.md

@.claude/decisions/INDEX.md

---

Quick reminders (full rules live in `AGENTS.md`):

- **Performance is the top priority** — input latency and UI responsiveness outrank every
  other concern. See `AGENTS.md` §0.
- This is a **Rust-core-compiled-to-wasm + JavaScript-host** Thunderbird add-on. There is no
  pure-Rust extension. See `AGENTS.md` §2.
- **Never guess a user-facing behaviour or key binding.** Stop and ask the developer with
  `AskUserQuestion`, then record the answer under `.claude/decisions/` before coding it.
  See `AGENTS.md` §4.
- Use `/new-decision` to record a ratified decision and `/check-decisions` to audit the log
  for contradictions (which only the developer may resolve).
- `vimium/` is read-only inspiration, never an imported dependency.
