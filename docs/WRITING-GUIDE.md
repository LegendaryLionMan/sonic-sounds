# Technical Writing Guide

Use this guide whenever you write or update user manuals, READMEs, release guides, or skill instructions (`TPL-007`).

---

## 1. Core Writing Rules

- **Lead with the condition.** Put "If …" or "When …" before the action so readers know whether a step applies.
- **Put warnings before the action.** Place a `> [!WARNING]` callout directly above commands that spend API quota, overwrite user files, or alter remote GitHub settings.
- **One action per numbered step.** Split compound steps instead of chaining three unrelated commands into one sentence.
- **Prefer active voice.** Name who or what performs the action (`sonic-tools package` writes `dist/`, rather than `dist/` is written).
- **Use canonical terms.** Follow [`docs/GLOSSARY.md`](GLOSSARY.md) instead of mixing synonyms across docs and UI labels.
- **Keep facts separate from assumptions.** Mark results as **observed** only after running and reading output in the current session.

---

## 2. Soft Readability Targets (`--advisory`)

`cargo run -p sonic-tools -- docs --advisory` flags dense prose for review without breaking CI:

| Element | Target | Purpose |
| :--- | :--- | :--- |
| Instruction step | `<= 20` words | Keeps procedural steps scannable while typing commands |
| Descriptive sentence | `<= 25` words | Prevents buried conditions or nested clauses |
| Paragraph length | `<= 6` sentences | Keeps sections broken into digestable blocks |

---

## 3. Separating Command Safety Tiers

Always label commands in manuals and Quick Starts under explicit execution tiers so users never trigger side effects unintentionally:

1. **Read-only local checks** — `sonic-sounds status`, `sonic-sounds doctor`, `cargo test`, `sonic-tools docs`, `sonic-tools security --offline`.
2. **Local builds and pictures** — `sonic-tools web`, `sonic-tools package`, `sonic-tools screenshots`, `sonic-tools branding`.
3. **Local server (`127.0.0.1`)** — `sonic-sounds serve` (never `0.0.0.0`).
4. **Commands that change data** — `sonic-sounds restore`, `sonic-sounds seed --force`, `sonic-tools sql --write`.
5. **Paid work and remote changes** — `sonic-sounds invoke` without `--dry-run`, GitHub changes with `gh`.

---

## 4. Warnings Before Side-Effecting Actions

- **Live MiniMax calls**: run `sonic-sounds invoke … --dry-run` first. A live request spends credits and writes files.
- **Restore**: stop the daemon first. The program keeps the replaced database next to the new one.
