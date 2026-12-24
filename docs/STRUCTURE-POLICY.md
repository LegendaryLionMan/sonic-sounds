# sonic-sounds Structure Policy

**Status:** Updated 2026-12-24 (Rust workspace in `crates/`)
**Owner:** Francisco (LegendaryLionMan)

This document records where things go in **Sonic Sounds**. [AGENTS.md](../AGENTS.md) has the short version.

---

## 1. Canonical layout

```
sonic-sounds/
├── Cargo.toml, Cargo.lock      ← workspace, version and exact dependencies
├── pipeline-deps.json          ← the 12 layers and their order
├── project-status.json         ← origin of the modules taken from the boilerplate
├── crates/
│   ├── core/                   ← data, albums, builds, MiniMax, mastering, tasks; migrations/
│   ├── studio/                 ← the `sonic-sounds` program: HTTP, files, command line; tests/
│   ├── web/                    ← the interface, compiled to WebAssembly
│   └── tools/                  ← `sonic-tools`: build, browser tests, audits, package, releases
├── site/                       ← pages, styles, six themes, boot.js; wasm/ is generated
├── intake-data/                ← 26-question schema
├── docs/                       ← manuals and pictures
├── qa_screenshots/             ← pictures of the pages, made by `sonic-tools screenshots`
├── tools/                      ← settings of the tools and the pages the pictures come from
├── .agents/skills/             ← instructions for agents; .github/skills/ is an identical copy
├── .github/                    ← workflows, templates, contributing guide
├── albums/                     ← local album folders (media is not in version control)
├── archive/                    ← old planning and design files (not in version control)
├── dist/, target/              ← generated (not in version control)
└── .meta/                      ← database, lock and log (not in version control)
```

### 1.1 Phases

The boilerplate numbers its folders by phase. This project keeps its own folders, and the phases map to them.

| Phase | Boilerplate folder | Here |
|---|---|---|
| 00 Research | `00. Research/` | `archive/`, `planning/` of each album |
| 01 Planning | `01. Planning/` | GitHub issues, `docs/STRUCTURE-POLICY.md`, `CHANGELOG.md` |
| 02 Design | `02. Design/` | `docs/DESIGN.md`, `docs/UX-ARCHITECTURE.md`, `site/themes/DESIGN.md`, `tools/branding/` |
| 03 Testing | `03. Testing/` | `crates/*/tests`, `crates/tools/src/e2e/`, `qa_screenshots/`, `docs/TECHNICAL.md` section 7 |
| 04 Documentation | `04. Documentation/` | `docs/`, `README.md` |
| 05 Release | `05. Release/` | `.github/workflows/`, `tools/release.json`, `CHANGELOG.md`, `dist/` |

---

## 2. The rules

### R1. One source of truth per artifact class.

| Class | Path | Why |
|---|---|---|
| Current plan | `planning/PLAN-2026-07-28-v3.2.md` | Single, dated, versioned |
| Schema | `intake-data/schema.json` | Single file |
| Template | `concept-briefs/TEMPLATE.md` | Single file |
| Design doc | `docs/DESIGN.md` | Single file |
| README | `README.md` (root) | Single file |
| Structure policy | `docs/STRUCTURE-POLICY.md` | This file |

When you revise the plan: the old one moves to `planning/archive/YYYY-MM-DD/`. The new
one replaces `planning/PLAN-YYYY-MM-DD-vN.M.md`. Never both at root.

### R2. REPORTs and session notes go in `planning/YYYY-MM-DD/`.

A "REPORT" or session note is anything ending in `-REPORT.md`, `-NOTES.md`, or named
`REPORT-*.md`. They go in `planning/YYYY-MM-DD/`. **Never at project root.** The 3
REPORTs that were at root on 2026-07-28 are now at `planning/2026-07-28/`.

### R3. Research sandboxes are dated dirs inside `planning/`.

Pattern: `planning/<topic>-YYYY-MM-DD/` (e.g. `audio-quality-2026-07-30`). Each
sandbox is self-contained: it has its own scripts, data, and a `report.md`. When the
research is done, the dir stays where it is — it's not moved to `archive/` unless
the data is no longer useful.

### R4. Music test sandboxes go in `music/archive/test-YYYY-MM-DD/`.

Music matrix sandboxes are large (200+ MB of mp3/wav + spectrograms). They go in
`music/archive/test-YYYY-MM-DD/` so they don't pollute `music/<album>/`. The
archive is gitignored-by-default but kept on disk for reference.

### R5. Prototypes live in `site/prototypes/<index-or-name>/`.

One folder per prototype. The folder contains `index.html` and optional `.placeholder`.
Screenshots from smoke tests go in `site/prototypes/screenshots/`, **not** in the
prototype's own folder.

### R6. Don't commit the noise.

The `.gitignore` blocks `target/`, `dist/`, `site/wasm/`, `.meta/`, `.od-skills/` and
OS junk. If you find yourself wanting to commit a file that the
`.gitignore` is blocking, ask "is this a build artifact?" — if yes, don't commit it.

### R7. Project mirror is byte-verified (NOT the album canonical).

`~/OneDrive/Hermes/Agents/planning/sonic-sounds/` is the **project mirror** —
a byte-verified backup of this repo (the sonic-sounds dev project). It must
byte-match the project for any source file. **It is NOT the album canonical.**

The **album canonical** is the user's playback/distribution folder, separate
from the dev project. See R10 for the album canonical rule. After any write
to the project source files, run the mirror loop:

```bash
PROJ="$HOME/Documents/Projects/sonic-sounds"
ONE="$HOME/OneDrive/Hermes/Agents/planning/sonic-sounds"
cd "$PROJ" && find . -type f -not -path "./.git/*" -not -path "./.od-skills/*" \
    -not -path "./archive/*" -not -path "./albums/*" | while read f; do
  [ ! -f "$ONE/$f" ] || [ "$(md5sum "$PROJ/$f" | cut -c1-32)" != "$(md5sum "$ONE/$f" | cut -c1-32)" ] \
    && mkdir -p "$(dirname "$ONE/$f")" && cp "$PROJ/$f" "$ONE/$f"
done
```

### R8. Album tools are commands of `sonic-sounds`.

They work on the album folder you give them. Album prompts live inside each album, under `albums/<slug>/prompts/` or `albums/<slug>/scripts/prompts/`.

| Command | Purpose | Reads | Writes |
|---|---|---|---|
| `sonic-sounds lrc` | Synced lyrics | `lyrics/*.md`, `music/*.mp3` | `lyrics-lrc/*.lrc` |
| `sonic-sounds tag` | ID3 tags and cover | `music/*.mp3`, `cover-art/*.jpg` | The MP3 files |
| `sonic-sounds manifest` | Origin of each track | `music/*.mp3`, `scripts/prompts/*.md` | `music/*.generation-manifest.json` |
| `sonic-sounds lock-brief` | Lock the sonic DNA | Intake file | Intake file |
| `sonic-sounds drift` | Compare with the locked sonic DNA | Intake file, manifests | Nothing. Exit code 0, 1 or 2 |

**Contract:** run `sonic-sounds manifest` after each music generation. Run
`sonic-sounds drift` before you generate a track again. They protect the album
against silent changes of sound.

### R9. The manifest of each track lives next to it in `<album>/music/`.

Each generated MP3 has a `.generation-manifest.json` with the exact model, prompt and flags.
`crates/core/src/production.rs` defines the format.

```
<album>/music/
├── 01-razor.mp3
├── 01-razor.generation-manifest.json   ← sibling to every MP3
├── 02-summer-of-19.mp3
├── 02-summer-of-19.generation-manifest.json
└── ...
```

**Why sibling, not separate dir:** the manifest is metadata FOR the MP3.
Same-name sibling is the standard "sidecar" pattern (LRC files, .srt
subtitles, .vtt tracks, .json presets). Keeping them in the music/
folder makes the per-track pair obvious in `ls` and prevents manifest
orphans (a manifest without its MP3, or vice versa).

### R10. ALBUM CANONICAL lives at `~/OneDrive/Hermes/albums/{slug}/` (NEW 2026-08-04).

**This is the user's playback/distribution folder. It is the canonical
home of the actual album artifacts (MP3s, lyrics, cover art, posters,
merch, scripts, planning notes).** NOT the project repo, NOT the project
mirror.

**Pattern:**

```
~/OneDrive/Hermes/albums/{slug}/
├── README.md                           ← album overview (Pyro Altar/Twenty-Two, etc.)
├── music/                              ← MP3s (with ID3v2.3 tags + cover art)
├── lyrics/                             ← lyrics .md
├── lyrics-lrc/                         ← synced lyrics .lrc
├── cover-art/                          ← cover variants (square, hero, etc.)
├── posters/                            ← promotional posters
├── merch/                              ← merch designs + tour plan
├── press/                              ← press kit, podcast, distribution
├── spotify/                            ← Spotify preparation
├── social/                             ← social assets
├── videos/                             ← music videos, reels
├── scripts/                            ← ALBUM-SPECIFIC helpers (lyrics-to-lrc, tag-album, prompts/)
└── planning/                           ← ALBUM-LEVEL planning notes (sessions, retros)
```

**When the dev project builds a new track, the artifact goes to BOTH:**

1. The **project repo**: `~/Documents/Projects/sonic-sounds/music/{slug}/{file}`
   (tracked in git for version history)
2. The **album canonical**: `~/OneDrive/Hermes/albums/{slug}/{file}`
   (where the user actually listens, distributes, edits)

**Common mistake (avoided as of 2026-08-04):** writing to the project mirror
(`~/OneDrive/Hermes/Agents/planning/sonic-sounds/`) thinking it was the album
canonical. The mirror is a backup of the dev repo, NOT the album folder.

**Three-way verification on every change:**

| Location | Role | What lives here |
|---|---|---|
| `~/Music/Twenty-Two/` | Local working copy | the latest generated files |
| `~/OneDrive/Hermes/albums/twenty-two/` | **ALBUM canonical** | the album artifacts |
| `~/Documents/Projects/sonic-sounds/` | Project repo (git) | the dev source |

Always byte-verify all three with `md5sum` after writing.

**Manifest schema version:** independent of intake-data/schema.json.
Bump `manifest_version` in `production.rs` when adding fields.

---

## 3. The antipatterns this prevents

The cleanup of 2026-08-01 was triggered by these antipatterns. Don't do them.

### ❌ AP1. Multiple PLAN-* files at the project root or planning/ root

We had 4: `v1`, `v3`, `v3.1`, `v3.2`. Only one was the canonical plan. The rest
are in `planning/archive/2026-07-28/` now.

**Why it happens:** the plan evolved during a single day and we never consolidated.
**Prevention:** when a new plan version ships, `mv` the old one to `planning/archive/<date>/`.

### ❌ AP2. REPORTs scattered at project root

We had 3 REPORTs at project root. They're historical, not current.

**Prevention:** R2. They're date-folderized inside `planning/`.

### ❌ AP3. Sandboxes without a home

`music-test-2026-07-29/` lived at the OneDrive top-level with no canonical home.
Now it's `music/archive/test-2026-07-29/`.

**Prevention:** R4. Music test sandboxes have a known canonical home.

### ❌ AP4. Orphan snapshot dirs

`sonic-sounds-2026-07-28-hybrids/`, `…-templates-v2/`, `…-GO-ALL/` — three
full-project snapshots from earlier in the day. Now in
`~/OneDrive/Hermes/Agents/planning/sonic-sounds-archive-2026-07-28/`.

**Why they accumulated:** iterative GO-ALL/HYBRIDS/TEMPLATES-V2 sessions, each
copying the whole project. The REPORTs reference them as evidence of past states.
**Prevention:** when a session creates a snapshot, give it a name that includes the
session's purpose (e.g. `snapshot-2026-07-28-1430-hybrids/`) and **delete the
predecessor when the next session supersedes it**. If the predecessor is referenced
in a report, move it under `…/planning/sonic-sounds-archive-YYYY-MM-DD/` instead.

### ❌ AP5. Mirrors out of sync with project

The OneDrive mirror had 36 missing source files and 4 misplaced PLANs.

**Prevention:** R7. The byte-verify mirror loop is the canonical mechanism.

### ❌ AP6. Nested mirror artifacts

`planning/audio-quality-2026-07-30/audio-quality-2026-07-30/` contained 39
duplicate + unique files from an earlier incomplete mirror. This kind of nested
dir is a strong signal of a botched `mkdir && cp` script.

**Prevention:** flat mirrors only. If you copy a dir into a mirror, verify the
mirror's parent doesn't already have a sibling of the same name.

---

## 4. Maintenance checklist

Run this every quarter or after any major session:

- [ ] `find . -name "REPORT-*.md" -not -path "./planning/*"` — should be empty
- [ ] `find . -maxdepth 1 -name "PLAN-*.md"` — should be at most one file (current plan)
- [ ] `find . -maxdepth 1 -name "*.md"` — should list only `README.md`, `AGENTS.md`, `CHANGELOG.md` and `SECURITY.md`
- [ ] Run the mirror byte-verify loop (R7); 0 mismatches
- [ ] `git status` — should show clean working tree or only intentional changes
- [ ] No `target/`, `dist/` or `.meta/` visible to `git status` (means `.gitignore` is working)

---

## 5. When you change this policy

1. Edit this file.
2. Run the mirror byte-verify loop to update the OneDrive copy.
3. Note the change in the plan v3.2 changelog or its successor.
### R10a. NEVER write album artifacts to `~/Music/` (HARD RULE 2026-08-04, user mandate).

> User mandate: "NEVER USE AGAIN /Music and move everything you have there or even delete!!!!"
> (4-exclamation rage, after I wrote v2-09 GNR to `~/Music/Twenty-Two/` instead of canonical.)

The `~/Music/` path is NOT a place to write album artifacts. The local working copy might be
useful for in-progress generation, but the FINAL write target is canonical. Every `mmx music
generate --out <FILE>` MUST use `~/OneDrive/Hermes/albums/{slug}/music/{slug}.mp3` as the
output path.

**The 3-way mirror (R7) is canonical ↔ project repo (git) ↔ project mirror (R7 backup).**
The canonical is the source of truth; the project repo and project mirror are downstream.

**The canonical write sequence for a new track:**
1. Write prompt to `albums/{album-slug}/scripts/prompts/{track-slug}.md` (or `prompts/{track-slug}.md`)
2. Write lyrics to `albums/{album-slug}/lyrics/{track-slug}.md` and synced LRC to `lyrics-lrc/{track-slug}.lrc`
3. Render/import mastered audio to `albums/{album-slug}/music/{track-slug}.mp3`
4. Keep local `albums/{album-slug}/` and OneDrive `~/OneDrive/Hermes/albums/{album-slug}/` identical

**Enforcement:**
- The program refuses models older than `music-3.0` (`crates/core/src/mmx.rs`).
- Before any album write, ALWAYS first `ls` the parent folder to confirm the path. If
  `~/Music/` is in the path, STOP — that's the wrong folder.

**If you discover files in `~/Music/{slug}/`:** they are LEFTOVER FROM A VIOLATION.
Move them to `~/OneDrive/Hermes/albums/{slug}/` (or delete if the user confirms) and
update the 3-way mirror to match.
