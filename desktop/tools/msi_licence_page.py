#!/usr/bin/env python3
"""Write INTCAD-LICENSE.rtf, the licence page of the Windows MSI.

WiX shows `desktop/packaging/windows/INTCAD-LICENSE.rtf` as `WixUILicenseRtf`
(`desktop/assets/platforms/windows/solidcraft.wxs`); the installer's Next button
stays disabled until the terms on it are accepted. The page is two paragraphs
about Intcad's own licences followed by the complete text of
`desktop/packaging/windows/VC-RUNTIME-TERMS.txt`, the Microsoft Visual C++
runtime terms the end user accepts.

The terms are copied, not summarised. A paragraph of the terms file (a run of
non-blank lines) becomes one RTF paragraph; inside it the hard line breaks and
continuation indents become single spaces, because the installer wraps the
paragraph itself. Every other character is carried over: `\\`, `{` and `}` are
escaped, and anything outside ASCII is written as `\\uN?`.

The terms text was confirmed by PP on 2026-11-27
(`desktop/packaging/windows/vc-runtime-compliance.md`). This tool refuses any
other bytes: a changed terms file needs that confirmation again, and only then
a new CONFIRMED_TERMS_SHA256 here.

Usage:
    python3 desktop/tools/msi_licence_page.py
    python3 desktop/tools/msi_licence_page.py --check
"""

from __future__ import annotations

import argparse
import hashlib
import sys
from pathlib import Path

WINDOWS = Path(__file__).resolve().parents[1] / "packaging" / "windows"
TERMS = WINDOWS / "VC-RUNTIME-TERMS.txt"
OUTPUT = WINDOWS / "INTCAD-LICENSE.rtf"

# SHA-256 of the terms text PP confirmed on 2026-11-27.
CONFIRMED_TERMS_SHA256 = "25a6b3b843dd55636e57560a791f552f22fea3b2bac09fc747e073c36549c8e4"

# The page's own opening, unchanged from the imported page.
INTCAD_PARAGRAPHS = (
    "Intcad - License Agreement",
    "Intcad is free software under the MIT License or the Apache License 2.0; see LICENSE-MIT, "
    "LICENSE-APACHE and THIRD-PARTY-LICENSES.txt in the installation folder. Upstream SolidCraft "
    "is credited there too.",
)

# Segoe UI, 10 pt. The tests whitelist exactly the control words used here and in PARAGRAPH.
HEADER = "{\\rtf1\\ansi\\deff0{\\fonttbl{\\f0 Segoe UI;}}\\f0\\fs20 "
PARAGRAPH = "\\pard\\sa200\\fs20 "


def escape(text: str) -> str:
    """Escape text so an RTF reader shows exactly these characters."""
    out = []
    for char in text:
        if char in "\\{}":
            out.append("\\" + char)
        elif " " <= char <= "~":
            out.append(char)
        else:
            # RTF takes signed 16-bit UTF-16 code units, each followed by a fallback character.
            raw = char.encode("utf-16-le")
            for offset in range(0, len(raw), 2):
                unit = int.from_bytes(raw[offset : offset + 2], "little", signed=True)
                out.append(f"\\u{unit}?")
    return "".join(out)


def paragraphs(text: str) -> list[str]:
    """Split plain text at blank lines and join each paragraph's lines with single spaces."""
    result: list[str] = []
    lines: list[str] = []
    for line in text.splitlines() + [""]:
        if line.strip():
            lines.append(line)
        elif lines:
            result.append(" ".join(" ".join(lines).split()))
            lines = []
    return result


def render(terms: str) -> str:
    """The whole RTF document for the given terms text."""
    body = [*INTCAD_PARAGRAPHS, *paragraphs(terms)]
    return HEADER + "".join(f"{PARAGRAPH}{escape(paragraph)}\\par\n" for paragraph in body) + "}\n"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--check", action="store_true", help="fail if the page is not what this tool writes")
    parser.add_argument("--terms", type=Path, default=TERMS, help="terms text to present")
    parser.add_argument("--output", type=Path, default=OUTPUT, help="licence page to write or check")
    arguments = parser.parse_args(argv)

    raw = arguments.terms.read_bytes()
    if hashlib.sha256(raw).hexdigest() != CONFIRMED_TERMS_SHA256:
        print(
            f"licence page: {arguments.terms} is not the terms text confirmed on 2026-11-27 "
            f"(SHA-256 {CONFIRMED_TERMS_SHA256}); a changed text needs PP's confirmation first",
            file=sys.stderr,
        )
        return 1

    page = render(raw.decode("utf-8")).encode("ascii")
    if arguments.check:
        if not arguments.output.is_file() or arguments.output.read_bytes() != page:
            print(
                f"licence page: {arguments.output} is out of date; run desktop/tools/msi_licence_page.py",
                file=sys.stderr,
            )
            return 1
        return 0

    arguments.output.write_bytes(page)
    return 0


if __name__ == "__main__":
    sys.exit(main())
