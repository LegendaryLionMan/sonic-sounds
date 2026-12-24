# Visual & Accessibility Guide

Use this guide whenever you add diagrams, screenshots, icons, inline SVGs, or HTML views (`TPL-008`).

---

## 1. Diagram + Written Equivalent Rule

Every Mermaid diagram or structural illustration **must** sit next to a written equivalent (numbered steps, a summary table, or concise bullets) in the same section. Screen readers, plain-text diffs, and PDF exports must carry the exact same information without relying on rendered pixels.

---

## 2. Images, SVGs, and Screenshots

| Visual Element | Accessibility Requirement | Verification |
| :--- | :--- | :--- |
| Markdown / HTML `<img>` | Non-empty, descriptive `alt` text explaining the state shown | `sonic-tools docs` |
| Informative inline `<svg>` | `aria-label`, `aria-labelledby`, inner `<title>`, or enclosing `<figcaption>` | `sonic-tools docs` |
| Decorative inline `<svg>` | `aria-hidden="true"` (on `<svg>` or an enclosing wrapper) | `sonic-tools docs` |
| Header banner (`2240×720`) | Transparent corners outside the rounded card | `sonic-tools branding` |
| `qa_screenshots/` | Taken from test data on desktop and mobile sizes, in three themes | `sonic-tools screenshots` |

---

## 3. Cross-Device & Zero-CDN Offline Rules

- **Mobile (`360–767px`)**, **Tablet (`768–1023px`)**, and **Desktop 3-Pane (`>= 1024px / 1200px+`)**: maintain `0px` horizontal overflow and `>= 44×44 px` tap targets on primary interactive controls.
- **Zero external CDNs in `site/`**: never load remote scripts or stylesheets (`sonic-tools docs` rejects external scripts and styles in `site/*.html`, except the two Google Fonts hosts).
- **Accessible contrast & motion**: support `:root[data-theme="..."]` themes with zero-FOUC boot, `>= 4.5:1` text contrast, keyboard navigation, and `prefers-reduced-motion`.
