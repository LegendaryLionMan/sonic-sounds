# Contributing to Sonic Sounds

Thank you for contributing to **Sonic Sounds**. These rules keep the studio local, small and tested.

## Development Setup

1. Install [Rust](https://rustup.rs/), [FFmpeg](https://ffmpeg.org/download.html) and Chrome or Chromium. Use the current stable Rust.
2. Get the code:

   ```bash
   git clone https://github.com/LegendaryLionMan/sonic-sounds.git
   ```

3. In the new folder, add the WebAssembly target:

   ```bash
   rustup target add wasm32-unknown-unknown
   ```

4. Build the interface. Do it again after each change in `crates/web`:

   ```bash
   cargo run -p sonic-tools -- web
   ```

5. Start the program:

   ```bash
   cargo run -p sonic-sounds -- serve
   ```

Set `SONIC_SOUNDS_DB_PATH` and `SONIC_SOUNDS_ALBUMS_ROOT` to a temporary folder if you do not want to work on your own albums.

To run the quick checks before each commit, turn on the hooks once:

```bash
git config core.hooksPath .githooks
```

## Rules

1. **Interface in Rust.** Interactive logic goes in `crates/web`. `site/boot.js` is the only handwritten JavaScript.
2. **Player.** Keep the 78×46 cassette and the order of the controls: `⟲ ⏮ ▷ ⏭ ⟳ ↻ 🔀`.
3. **Themes.** Colours come from the tokens in `site/themes.css`. A change must work in the six themes.
4. **Local only.** The daemon listens on `127.0.0.1`. Do not add telemetry. Never commit secrets, databases or personal albums.
5. **Paths and Windows.** Get folders from `crates/core/src/paths.rs`. Never send a signal to a process to find out if it exists.
6. **MiniMax.** Every call goes through `crates/core/src/mmx.rs`. Tests use `fake-mmx`, never a real key.
7. **Versions.** Do not change the version in a pull request. Describe the change under `## [Unreleased]` in `CHANGELOG.md`.

## Checks Before a Pull Request

```bash
cargo fmt --all -- --check
```

```bash
cargo clippy --locked --workspace --all-targets -- -D warnings
```

```bash
cargo test --locked --workspace
```

```bash
cargo run -p sonic-tools -- e2e
```

```bash
cargo run -p sonic-tools -- docs
```

```bash
cargo run -p sonic-tools -- security --offline --fail-on high
```
