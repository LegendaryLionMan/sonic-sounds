"""tools/render_branding.py — Generate Casio-style docs/header-banner.png (1120x360).

Renders a crisp, deterministic Mixtape '85 hero banner with a vector cassette
shell and spectrum visualizer using headless Chromium.
"""
from __future__ import annotations

import sys
from pathlib import Path

from PIL import Image
from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parent.parent
OUT_PATH = ROOT / "docs" / "header-banner.png"


def _build_html() -> str:
    bars = [24, 46, 66, 38, 82, 96, 56, 88, 70, 44, 78, 98, 62, 48, 84, 52, 34, 68, 42, 26]
    bar_divs = []
    for idx, h in enumerate(bars):
        if idx < 7:
            color = "#f0c53c"
        elif idx < 14:
            color = "#2dd8f0"
        else:
            color = "#f25cb0"
        bar_divs.append(
            f'<div class="eq-bar" style="height:{h}%;background:linear-gradient(180deg,{color},{color}44);"></div>'
        )
    eq_html = "\n".join(bar_divs)

    cassette_svg = """
    <svg viewBox="0 0 340 198" width="340" height="198" xmlns="http://www.w3.org/2000/svg">
      <defs>
        <linearGradient id="shell" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stop-color="#1e2230"/>
          <stop offset="100%" stop-color="#12151f"/>
        </linearGradient>
        <linearGradient id="labelGold" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0%" stop-color="#f7d354"/>
          <stop offset="55%" stop-color="#f0c53c"/>
          <stop offset="100%" stop-color="#d99f1c"/>
        </linearGradient>
        <linearGradient id="stripe" x1="0" y1="0" x2="1" y2="0">
          <stop offset="0%" stop-color="#f25cb0"/>
          <stop offset="50%" stop-color="#f0c53c"/>
          <stop offset="100%" stop-color="#2dd8f0"/>
        </linearGradient>
      </defs>
      <!-- Outer cassette shell -->
      <rect x="4" y="4" width="332" height="190" rx="14" fill="url(#shell)" stroke="#2dd8f0" stroke-opacity="0.45" stroke-width="1.5"/>
      <!-- Corner screws -->
      <circle cx="20" cy="20" r="4" fill="#090b12" stroke="#475569" stroke-width="1"/>
      <circle cx="320" cy="20" r="4" fill="#090b12" stroke="#475569" stroke-width="1"/>
      <circle cx="20" cy="178" r="4" fill="#090b12" stroke="#475569" stroke-width="1"/>
      <circle cx="320" cy="178" r="4" fill="#090b12" stroke="#475569" stroke-width="1"/>

      <!-- Warm Mixtape '85 sticker label -->
      <rect x="24" y="20" width="292" height="120" rx="8" fill="url(#labelGold)"/>
      <rect x="24" y="42" width="292" height="5" fill="url(#stripe)"/>
      <text x="36" y="36" font-family="Consolas, monospace" font-size="11" font-weight="700" fill="#14141a" letter-spacing="1.6">SIDE A · MIXTAPE '85</text>
      <text x="304" y="36" text-anchor="end" font-family="Consolas, monospace" font-size="11" font-weight="700" fill="#14141a">C-90</text>

      <!-- Dark tape window -->
      <rect x="52" y="58" width="236" height="56" rx="10" fill="#0a0c13" stroke="#1e293b" stroke-width="1.5"/>
      <!-- Tape ribbon -->
      <rect x="110" y="76" width="120" height="20" rx="2" fill="#161b28"/>
      <rect x="136" y="73" width="68" height="26" rx="3" fill="#05070c" stroke="#334155" stroke-width="1"/>
      <line x1="150" y1="79" x2="150" y2="93" stroke="#2dd8f0" stroke-width="1.5"/>
      <line x1="170" y1="79" x2="170" y2="93" stroke="#f0c53c" stroke-width="1.5"/>
      <line x1="190" y1="79" x2="190" y2="93" stroke="#f25cb0" stroke-width="1.5"/>

      <!-- Left reel -->
      <circle cx="92" cy="86" r="22" fill="#181c28" stroke="#64748b" stroke-width="1.5"/>
      <circle cx="92" cy="86" r="11" fill="#0a0c13" stroke="#f0c53c" stroke-width="1.5"/>
      <rect x="90" y="71" width="4" height="7" fill="#cbd5e1"/>
      <rect x="90" y="94" width="4" height="7" fill="#cbd5e1"/>
      <rect x="77" y="84" width="7" height="4" fill="#cbd5e1"/>
      <rect x="100" y="84" width="7" height="4" fill="#cbd5e1"/>

      <!-- Right reel -->
      <circle cx="248" cy="86" r="22" fill="#181c28" stroke="#64748b" stroke-width="1.5"/>
      <circle cx="248" cy="86" r="11" fill="#0a0c13" stroke="#2dd8f0" stroke-width="1.5"/>
      <rect x="246" y="71" width="4" height="7" fill="#cbd5e1"/>
      <rect x="246" y="94" width="4" height="7" fill="#cbd5e1"/>
      <rect x="233" y="84" width="7" height="4" fill="#cbd5e1"/>
      <rect x="256" y="84" width="7" height="4" fill="#cbd5e1"/>

      <text x="170" y="131" text-anchor="middle" font-family="Segoe UI, Arial, sans-serif" font-size="11.5" font-weight="800" fill="#14141a" letter-spacing="1.4">HALF-LIGHT HOURS · MAREN SOL</text>

      <!-- Bottom trapezoid bridge -->
      <polygon points="78,194 96,154 244,154 262,194" fill="#0b0d14" stroke="#334155" stroke-width="1.2"/>
      <circle cx="116" cy="176" r="5" fill="#05070c" stroke="#475569" stroke-width="1.2"/>
      <circle cx="224" cy="176" r="5" fill="#05070c" stroke="#475569" stroke-width="1.2"/>
      <rect x="148" y="170" width="12" height="10" rx="2" fill="#05070c" stroke="#475569" stroke-width="1"/>
      <rect x="180" y="170" width="12" height="10" rx="2" fill="#05070c" stroke="#475569" stroke-width="1"/>
    </svg>
    """

    return f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<style>
  * {{ box-sizing: border-box; margin: 0; padding: 0; }}
  html, body {{
    width: 1120px;
    height: 360px;
    overflow: hidden;
    background: #07090f;
    font-family: 'Inter', 'Segoe UI', system-ui, -apple-system, sans-serif;
    color: #f8fafc;
  }}
  .banner {{
    position: relative;
    width: 1120px;
    height: 360px;
    border-radius: 18px;
    overflow: hidden;
    background:
      radial-gradient(circle at 82% 52%, rgba(45, 216, 240, 0.16), transparent 44%),
      radial-gradient(circle at 72% 28%, rgba(240, 197, 60, 0.14), transparent 36%),
      radial-gradient(circle at 18% 85%, rgba(242, 92, 176, 0.10), transparent 40%),
      linear-gradient(135deg, #090b12 0%, #0e1320 55%, #090c14 100%);
    border: 1px solid rgba(255, 255, 255, 0.10);
    display: grid;
    grid-template-columns: 1.28fr 0.92fr;
    align-items: center;
    padding: 36px 46px;
    gap: 28px;
  }}
  .banner::before {{
    content: "";
    position: absolute;
    inset: 0;
    background-image:
      linear-gradient(rgba(255,255,255,0.025) 1px, transparent 1px),
      linear-gradient(90deg, rgba(255,255,255,0.025) 1px, transparent 1px);
    background-size: 28px 28px;
    pointer-events: none;
  }}
  .left {{
    position: relative;
    z-index: 2;
    display: flex;
    flex-direction: column;
    gap: 13px;
  }}
  .eyebrow {{
    font-family: 'JetBrains Mono', 'Cascadia Mono', 'Consolas', monospace;
    font-size: 12px;
    font-weight: 700;
    letter-spacing: 0.16em;
    color: #2dd8f0;
    text-transform: uppercase;
  }}
  .title {{
    font-size: 58px;
    font-weight: 900;
    line-height: 0.96;
    letter-spacing: -0.02em;
    display: flex;
    gap: 14px;
    align-items: baseline;
  }}
  .title .sonic {{ color: #ffffff; }}
  .title .sounds {{
    color: #f0c53c;
    font-style: italic;
    text-shadow: 0 0 28px rgba(240, 197, 60, 0.25);
  }}
  .subtitle {{
    font-size: 21px;
    font-weight: 700;
    color: #e2e8f0;
    letter-spacing: -0.01em;
  }}
  .desc {{
    font-size: 14.5px;
    line-height: 1.48;
    color: #94a3b8;
    max-width: 580px;
  }}
  .pills {{
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    margin-top: 6px;
  }}
  .pill {{
    font-family: 'JetBrains Mono', 'Cascadia Mono', 'Consolas', monospace;
    font-size: 11.5px;
    font-weight: 600;
    padding: 6px 13px;
    border-radius: 999px;
    border: 1px solid rgba(255, 255, 255, 0.14);
    background: rgba(15, 23, 42, 0.72);
    color: #e2e8f0;
  }}
  .pill.cyan {{
    border-color: rgba(45, 216, 240, 0.48);
    color: #67e8f9;
    background: rgba(8, 47, 73, 0.45);
  }}
  .pill.gold {{
    border-color: rgba(240, 197, 60, 0.55);
    color: #fde047;
    background: rgba(66, 32, 6, 0.42);
  }}
  .pill.pink {{
    border-color: rgba(242, 92, 176, 0.48);
    color: #f9a8d4;
    background: rgba(74, 14, 48, 0.40);
  }}

  .right {{
    position: relative;
    z-index: 2;
    display: flex;
    align-items: center;
    justify-content: center;
  }}
  .deck {{
    width: 396px;
    background: linear-gradient(180deg, #161925 0%, #0d1018 100%);
    border: 1.5px solid rgba(45, 216, 240, 0.35);
    border-radius: 16px;
    padding: 14px 18px 12px;
    box-shadow:
      0 22px 48px rgba(0, 0, 0, 0.65),
      0 0 36px rgba(45, 216, 240, 0.12),
      inset 0 1px 0 rgba(255, 255, 255, 0.08);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }}
  .deck-top {{
    display: flex;
    justify-content: space-between;
    align-items: center;
    font-family: 'JetBrains Mono', 'Consolas', monospace;
    font-size: 10.5px;
    letter-spacing: 0.12em;
    color: #94a3b8;
  }}
  .deck-top .rec {{
    color: #f0c53c;
    font-weight: 700;
  }}
  .deck-top .dot {{
    display: inline-block;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: #2dd8f0;
    margin-right: 6px;
    box-shadow: 0 0 8px #2dd8f0;
  }}
  .cassette-bay {{
    display: flex;
    align-items: center;
    justify-content: center;
  }}
  .eq-strip {{
    height: 36px;
    display: flex;
    align-items: flex-end;
    gap: 5px;
    padding: 5px 10px;
    border-radius: 8px;
    background: rgba(5, 7, 12, 0.85);
    border: 1px solid rgba(255, 255, 255, 0.07);
  }}
  .eq-bar {{
    flex: 1;
    border-radius: 3px 3px 1px 1px;
    min-height: 5px;
  }}
  .deck-foot {{
    display: flex;
    justify-content: space-between;
    align-items: center;
    font-family: 'JetBrains Mono', 'Consolas', monospace;
    font-size: 10px;
    color: #64748b;
  }}
  .deck-foot .badge-mini {{
    color: #2dd8f0;
    font-weight: 700;
  }}
</style>
</head>
<body>
  <div class="banner">
    <div class="left">
      <div class="eyebrow">MIXTAPE '85 · QUART ASGI + SQLITE WAL · LOCAL-FIRST</div>
      <div class="title"><span class="sonic">SONIC</span><span class="sounds">SOUNDS</span></div>
      <div class="subtitle">Music-Album Design &amp; Production Studio</div>
      <div class="desc">
        3-Pane Unified Workspace with Suno-inspired Create Deck, 12-folder Maren Sol Vault,
        persistent cassette player, 6 curated themes, and MiniMax <code>mmx</code> multimodality.
      </div>
      <div class="pills">
        <span class="pill cyan">3-Pane Workspace · 12-Folder Vault</span>
        <span class="pill pink">MiniMax mmx 1.0.31</span>
        <span class="pill">6 Themes · 15 Keys</span>
        <span class="pill gold">MIT · Local-First</span>
      </div>
    </div>
    <div class="right">
      <div class="deck">
        <div class="deck-top">
          <span><span class="dot"></span>DECK A · 127.0.0.1:8765</span>
          <span class="rec">● MASTERING -14 LUFS</span>
        </div>
        <div class="cassette-bay">
          {cassette_svg}
        </div>
        <div class="eq-strip">
          {eq_html}
        </div>
        <div class="deck-foot">
          <span>10 TRACKS · 40 MIN</span>
          <span class="badge-mini">ID3v2.4 · ISRC</span>
        </div>
      </div>
    </div>
  </div>
</body>
</html>
"""


def main() -> int:
    OUT_PATH.parent.mkdir(parents=True, exist_ok=True)
    html = _build_html()
    with sync_playwright() as pw:
        browser = pw.chromium.launch(headless=True)
        page = browser.new_page(viewport={"width": 1120, "height": 360}, device_scale_factor=2)
        page.set_content(html, wait_until="load")
        page.wait_for_timeout(150)
        page.screenshot(path=str(OUT_PATH))
        browser.close()

    with Image.open(OUT_PATH) as im:
        if im.size != (1120, 360):
            resized = im.resize((1120, 360), Image.Resampling.LANCZOS)
            resized.save(OUT_PATH, optimize=True)

    print(f"Generated {OUT_PATH} ({OUT_PATH.stat().st_size} bytes)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
