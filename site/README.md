# Interface files

The program serves this folder at `/site/`. Open the pages through the daemon, not from disk.

| File | Page |
|---|---|
| `workspace.html` | Workspace with three panes. `/` opens it |
| `studio.html` | Session: layers, tracks, events and decisions |
| `albums.html`, `album.html` | Albums and sessions; one album with its gallery |
| `library.html` | Cassette wall and tracklist |
| `intake.html` | Questions for a new album |
| `dashboard.html` | Progress of the 12 layers |

| File | Purpose |
|---|---|
| `themes.css` | Colours of the six themes. Load it before any other style |
| `common.css`, `header-player.css`, other `.css` | Shared styles, player and pages |
| `boot.js` | Applies the theme and loads the interface |
| `wasm/` | The interface, built from `crates/web`. Not in version control |

Build the interface with this command:

```bash
cargo run -p sonic-tools -- web
```

[TECHNICAL.md](../docs/TECHNICAL.md#6-interface) describes how the parts work together. [themes/DESIGN.md](themes/DESIGN.md) describes the themes.
