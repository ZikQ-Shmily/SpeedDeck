#!/usr/bin/env python3
"""Generate PNG, Windows ICO, macOS ICNS, and Web Favicon assets from assets/icon.svg."""
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ICON_SVG = ROOT / "assets" / "icon.svg"
LOGO_SVG = ROOT / "assets" / "logo.svg"
TAURI_ICONS = ROOT / "desktop" / "src-tauri" / "icons"
PUBLIC_DIR = ROOT / "frontend" / "public"


def render_png(size: int, out_path: Path) -> None:
    subprocess.run(
        ["rsvg-convert", "-w", str(size), "-h", str(size), str(ICON_SVG), "-o", str(out_path)],
        check=True,
    )


def main() -> None:
    TAURI_ICONS.mkdir(parents=True, exist_ok=True)
    PUBLIC_DIR.mkdir(parents=True, exist_ok=True)

    # Tauri required PNG icons
    for name, size in [
        ("32x32.png", 32),
        ("128x128.png", 128),
        ("128x128@2x.png", 256),
        ("256x256.png", 256),
        ("icon.png", 512),
        ("Square30x30Logo.png", 30),
        ("Square44x44Logo.png", 44),
        ("Square71x71Logo.png", 71),
        ("Square89x89Logo.png", 89),
        ("Square107x107Logo.png", 107),
        ("Square142x142Logo.png", 142),
        ("Square150x150Logo.png", 150),
        ("Square284x284Logo.png", 284),
        ("Square310x310Logo.png", 310),
        ("StoreLogo.png", 50),
    ]:
        render_png(size, TAURI_ICONS / name)

    # Multi-size Windows ICO via ImageMagick
    with tempfile.TemporaryDirectory(dir="/tmp") as tmp:
        tmp_dir = Path(tmp)
        ico_pngs = []
        for s in (16, 24, 32, 48, 64, 128, 256):
            p = tmp_dir / f"ico_{s}.png"
            render_png(s, p)
            ico_pngs.append(str(p))
        subprocess.run(
            ["magick", *ico_pngs, str(TAURI_ICONS / "icon.ico")],
            check=True,
        )
        shutil.copy2(TAURI_ICONS / "icon.ico", PUBLIC_DIR / "favicon.ico")

        # macOS ICNS (standard Apple PNG-chunk ICNS container, works cross-platform)
        import struct
        icns_chunks = []
        for ostype, sz in [
            (b"icp4", 16),
            (b"icp5", 32),
            (b"ic11", 32),
            (b"icp6", 64),
            (b"ic12", 64),
            (b"ic07", 128),
            (b"ic13", 256),
            (b"ic08", 256),
            (b"ic14", 512),
            (b"ic09", 512),
            (b"ic10", 1024),
        ]:
            png_path = tmp_dir / f"icns_{ostype.decode()}_{sz}.png"
            render_png(sz, png_path)
            data = png_path.read_bytes()
            icns_chunks.append(ostype + struct.pack(">I", len(data) + 8) + data)
        body = b"".join(icns_chunks)
        icns_bytes = b"icns" + struct.pack(">I", len(body) + 8) + body
        (TAURI_ICONS / "icon.icns").write_bytes(icns_bytes)

    # Web public SVGs & PNGs
    shutil.copy2(ICON_SVG, PUBLIC_DIR / "favicon.svg")
    shutil.copy2(LOGO_SVG, PUBLIC_DIR / "logo.svg")
    render_png(192, PUBLIC_DIR / "icon-192.png")
    render_png(512, PUBLIC_DIR / "icon-512.png")
    print("Generated all SpeedDeck icons successfully.")


if __name__ == "__main__":
    main()
