## What does this PR do?

A 1-2 sentence summary. The diff will tell the rest.

## Type of change

- [ ] Bug fix (non-breaking change that fixes an issue)
- [ ] New feature (non-breaking change that adds functionality)
- [ ] Breaking change (fix or feature that would change existing behavior)
- [ ] Documentation update
- [ ] Refactor (no functional change)
- [ ] Theme / visual change

## How did you verify it?

- [ ] Manual visual check (browser + screenshot)
- [ ] Tests pass (`cargo test --locked --workspace`)
- [ ] E2E pass (`cargo run -p sonic-tools -- e2e`)
- [ ] No new warnings / console errors
- [ ] Theme switching still works (6 themes verified)
- [ ] Keyboard shortcuts still work (15 shortcuts verified)

## Screenshots / recordings

If this is visual, attach before/after. **Required** for any UI change.

## AGENTS.md & docs update

If you added/changed a behavior, did you also update [AGENTS.md](../AGENTS.md) and matching docs in `docs/`? Run `cargo run -p sonic-tools -- docs` before opening the PR.

## Breaking changes

If you checked "Breaking change" above, describe:
- What breaks
- Migration path
- Why it's necessary

## Related issues

Link any related issues with `Closes #123` or `Refs #456`.

## Self-review checklist

- [ ] I tested my changes in at least one theme (default: Mixtape '85)
- [ ] I did not introduce any secrets (API keys, tokens, etc.)
- [ ] I did not break the cassette visual (no overlays on the sticker image)
- [ ] I did not put `shuffle` before play controls
- [ ] I did not use text labels for ±15s buttons (use `⟲`/`⟳` glyphs)
- [ ] I did not use a square cassette slot (78×46 ratio)
- [ ] I did not change the sleep-timer icon to a number
