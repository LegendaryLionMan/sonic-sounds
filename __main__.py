"""__main__.py — sonic-sounds daemon entrypoint (`python .` or `python -m build.serve`)."""
from __future__ import annotations

import sys
from pathlib import Path

_SRC = Path(__file__).resolve().parent / "src"
if str(_SRC) not in sys.path:
    sys.path.insert(0, str(_SRC))

from build.serve import main

if __name__ == "__main__":
    sys.exit(main())
