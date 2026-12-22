#!/usr/bin/env python3
"""Package SpeedDeck Chrome/Edge MV3 direct-connect extension into clean zip bundles.

Outputs:
1. frontend/public/extension/speeddeck-extension.zip (contains top-level speeddeck-extension/ folder for manual unpacked loading)
2. dist/chrome-web-store/speeddeck-chrome-webstore.zip (manifest.json directly at ZIP root for Chrome Web Store upload)
"""

import json
from pathlib import Path
import zipfile

ROOT = Path(__file__).resolve().parent.parent
EXT_DIR = ROOT / "extension"
OUT_ZIP = ROOT / "frontend" / "public" / "extension" / "speeddeck-extension.zip"
CWS_OUT_DIR = ROOT / "dist" / "chrome-web-store"
CWS_ZIP = CWS_OUT_DIR / "speeddeck-chrome-webstore.zip"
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


def validate_manifest_for_cws() -> dict:
    manifest = json.loads((EXT_DIR / "manifest.json").read_text(encoding="utf-8"))
    assert manifest.get("manifest_version") == 3, "manifest_version must be 3"
    assert len(manifest.get("name", "")) <= 75, "name exceeds Chrome Web Store 75-char limit"
    assert len(manifest.get("short_name", "")) <= 12, "short_name exceeds 12-char guideline"
    assert len(manifest.get("description", "")) <= 132, "description exceeds 132-char limit"
    for cs in manifest.get("content_scripts", []):
        matches = cs.get("matches", [])
        assert "<all_urls>" not in matches, "content_scripts must not match <all_urls>"
    perms = manifest.get("permissions", [])
    assert "declarativeNetRequest" not in perms, "use declarativeNetRequestWithHostAccess only"
    assert "declarativeNetRequestWithHostAccess" in perms

    rules = json.loads((EXT_DIR / "rules.json").read_text(encoding="utf-8"))
    assert isinstance(rules, list) and len(rules) >= 1
    assert rules[0]["condition"]["urlFilter"].startswith("|http://"), "DNR rule must be scoped to http://"
    return manifest


def write_zip(dest: Path, prefix: str) -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(dest, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        for rel in FILES:
            src = EXT_DIR / rel
            if not src.exists():
                raise FileNotFoundError(f"Missing extension asset: {src}")
            arcname = f"{prefix}{rel}"
            zf.write(src, arcname=arcname)


def main() -> None:
    manifest = validate_manifest_for_cws()
    PUBLIC_SCRIPTS_DIR.mkdir(parents=True, exist_ok=True)

    # Keep extension snapshot, static public/nodes.json, and installer scripts in sync
    nodes_bytes = SRC_NODES.read_bytes()
    (EXT_DIR / "nodes_snapshot.json").write_bytes(nodes_bytes)
    PUBLIC_NODES.write_bytes(nodes_bytes)
    for script_name in ("install.sh", "install.ps1"):
        (PUBLIC_SCRIPTS_DIR / script_name).write_bytes((SRC_SCRIPTS_DIR / script_name).read_bytes())

    # 1. Manual unpacked install zip (nested under speeddeck-extension/)
    write_zip(OUT_ZIP, prefix="speeddeck-extension/")

    # 2. Chrome Web Store upload zip (manifest.json at root)
    write_zip(CWS_ZIP, prefix="")

    version = manifest["version"]
    print(
        f"Packed v{version}: {OUT_ZIP} ({OUT_ZIP.stat().st_size} B) & "
        f"{CWS_ZIP} ({CWS_ZIP.stat().st_size} B, root manifest.json)"
    )


if __name__ == "__main__":
    main()
