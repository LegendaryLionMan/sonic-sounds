# sonic-sounds Structure Policy

**Status:** Updated 2026-12-08 (v0.3.0 Casio-inspired `src/` + `albums/` + `archive/` layout)
**Owner:** Francisco (LegendaryLionMan)

This document records the canonical layout conventions for **Sonic Sounds**. See `AGENTS.md` for the live quick-start architecture summary.

---

## 1. Canonical layout

```
sonic-sounds/
├── AGENTS.md                          ← AI agent quick-start & invariants
├── README.md                          ← project overview & visual gallery
├── CHANGELOG.md                       ← semantic release history
├── SECURITY.md                        ← threat model & secret-audit instructions
├── pyproject.toml                     ← package metadata & dependencies
├── pipeline-deps.json                 ← 12-layer DAG definition
├── .gitignore                         ← keeps runtime DBs & heavy media out of git
│
├── src/                               ← Python package root (installed via pip install -e .)
│   ├── sonic_sounds/                  ← paths.py, mmx.py (1.0.31+), package entry
│   ├── build/                         ← Quart ASGI daemon, blueprints, runner, singleton
│   ├── db/                            ← SQLite WAL connection, schema.sql, tracked migrations/, seed
│   ├── sweepers/                      ← 5 background health threads
│   └── cli.py                         ← CLI verb surface (serve, status, invoke, finalize, doctor)
│
├── site/                              ← zero-build HTML/CSS/JS frontend + 6 themes
├── scripts/                           ← mastering, ID3 tagging, drift guard, CSS/HTML audits
├── tests/                             ← unit + HTTP integration test suite
├── e2e/                               ← 5-layer E2E orchestrator + Playwright + advanced suites
├── tools/                             ← render_branding.py, qa_capture.py, security_audit.py
├── qa_screenshots/                    ← deterministic Playwright UI/theme captures
├── docs/                              ← USER_MANUAL.md, TECHNICAL.md, DESIGN.md, WRITING-GUIDE.md, VISUAL-GUIDE.md, GLOSSARY.md, header-banner.png
├── intake-data/                       ← 26-question schema (schema.json)
├── albums/                            ← local album outputs (media binaries gitignored)
└── archive/                           ← historical planning, sandboxes, and design assets (gitignored)
```

---

## 2. The rules

### R1. One source of truth per artifact class.

| Class | Path | Why |
|---|---|---|
| Current plan | `planning/PLAN-2026-07-28-v3.2.md` | Single, dated, versioned |
| Schema | `intake-data/schema.json` | Single file |
| Template | `concept-briefs/TEMPLATE.md` | Single file |
| Design doc | `DESIGN.md` (root) | Single file |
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

The `.gitignore` blocks `__pycache__/`, `.od-skills/`, `.placeholder` files,
`*.pyc`, OS junk. If you find yourself wanting to commit a file that the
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

### R8. Canonical scripts live in `scripts/` (NEW v2.2).

As of v0.4.0, canonical helper scripts live at `scripts/`. Per-album prompt mirrors live inside each album workspace under `albums/<slug>/prompts/` or `albums/<slug>/scripts/prompts/` (managed via `src/sonic_sounds/storage.py`).

| Script | Purpose | Per-album inputs | Per-album outputs |
|---|---|---|---|
| `lyrics-to-lrc.py` | Lyrics → LRC synced lyrics | `<album>/lyrics/*.md`, `<album>/music/*.mp3` | `<album>/lyrics-lrc/*.lrc` |
| `tag-album.py` | ID3v2.3 metadata + cover art | `<album>/music/*.mp3`, `<album>/cover-art/*.jpg` | (mutates MP3s in place) |
| `generation-manifest.py` | Per-track build manifest (NEW v2.2) | `<album>/music/*.mp3`, `<album>/scripts/prompts/*.md` | `<album>/music/*.generation-manifest.json` |
| `check-sonic-drift.py` | Build-time drift guard (NEW v2.2) | intake JSON's M09_sonicDNA, manifests | exit 0/1/2 |

**Contract:** every `mmx music generate` call MUST be followed by
`scripts/generation-manifest.py`. Every regen MUST be preceded by
`scripts/check-sonic-drift.py`. These are not optional — they're the
studio's defense against silent sonic pivots (see `planning/2026-08-03/
twenty-two-as-exercise-retro.md` for the failure mode they prevent).

### R9. Per-track generation manifests live in `<album>/music/` (NEW v2.2).

Each generated MP3 has a sibling `.generation-manifest.json` capturing
exactly what `mmx music generate` was called with. Format and field
documentation: see `scripts/generation-manifest.py` docstring.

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
Bump `manifest_version` in the script when adding fields.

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
- [ ] `find . -maxdepth 1 -name "*.md" -not -name "README.md" -not -name "DESIGN.md"` — should be empty
- [ ] Run the mirror byte-verify loop (R7); 0 mismatches
- [ ] `git status` — should show clean working tree or only intentional changes
- [ ] No `__pycache__/` visible to `git status` (means `.gitignore` is working)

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

**The canonical write sequence for a new track (via `AlbumWorkspace`):**
1. Write prompt to `albums/{album-slug}/scripts/prompts/{track-slug}.md` (or `prompts/{track-slug}.md`)
2. Write lyrics to `albums/{album-slug}/lyrics/{track-slug}.md` and synced LRC to `lyrics-lrc/{track-slug}.lrc`
3. Render/import mastered audio to `albums/{album-slug}/music/{track-slug}.mp3`
4. Keep local `albums/{album-slug}/` and OneDrive `~/OneDrive/Hermes/albums/{album-slug}/` mirrored via `AlbumWorkspace`

**Enforcement:**
- Pre-commit hook at `~/Documents/Projects/sonic-sounds/.git/hooks/pre-commit` blocks
  old-model markers in any staged prompt file (see R11).
- Before any album write, ALWAYS first `ls` the parent folder to confirm the path. If
  `~/Music/` is in the path, STOP — that's the wrong folder.

**If you discover files in `~/Music/{slug}/`:** they are LEFTOVER FROM A VIOLATION.
Move them to `~/OneDrive/Hermes/albums/{slug}/` (or delete if the user confirms) and
update the 3-way mirror to match.
