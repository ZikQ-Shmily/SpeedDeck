#!/usr/bin/env python3
"""Package SpeedDeck Chrome/Edge MV3 direct-connect extension into a clean zip."""

from pathlib import Path
import zipfile

ROOT = Path(__file__).resolve().parent.parent
EXT_DIR = ROOT / "extension"
OUT_ZIP = ROOT / "frontend" / "public" / "extension" / "speeddeck-extension.zip"
PUBLIC_NODES = ROOT / "frontend" / "public" / "nodes.json"
PUBLIC_SCRIPTS_DIR = ROOT / "frontend" / "public" / "scripts"
SRC_NODES = ROOT / "resources" / "nodes.json"
SRC_SCRIPTS_DIR = ROOT / "scripts"

FILES = [
    "manifest.json",
    "rules.json",
    "md5.js",
    "core.js",
    "background.js",
    "content.js",
    "popup.html",
    "popup.js",
    "nodes_snapshot.json",
    "icons/icon16.png",
    "icons/icon48.png",
    "icons/icon128.png",
]


def main() -> None:
    OUT_ZIP.parent.mkdir(parents=True, exist_ok=True)
    PUBLIC_SCRIPTS_DIR.mkdir(parents=True, exist_ok=True)
    # Keep extension snapshot, static public/nodes.json, and installer scripts in sync
    nodes_bytes = SRC_NODES.read_bytes()
    (EXT_DIR / "nodes_snapshot.json").write_bytes(nodes_bytes)
    PUBLIC_NODES.write_bytes(nodes_bytes)
    for script_name in ("install.sh", "install.ps1"):
        (PUBLIC_SCRIPTS_DIR / script_name).write_bytes((SRC_SCRIPTS_DIR / script_name).read_bytes())
    with zipfile.ZipFile(OUT_ZIP, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        for rel in FILES:
            src = EXT_DIR / rel
            if not src.exists():
                raise FileNotFoundError(f"Missing extension asset: {src}")
            zf.write(src, arcname=f"speeddeck-extension/{rel}")
    print(f"Packed {OUT_ZIP} ({OUT_ZIP.stat().st_size} bytes, {len(FILES)} files) + synced nodes.json & installer scripts")


if __name__ == "__main__":
    main()
