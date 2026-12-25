#!/usr/bin/env python3
"""Validate Shelf's Community catalog and publisher manifest schemas.

Offline mode (default):
  - Validates catalog/schema.json and catalog/manifest-schema.json (Draft-07).
  - Validates catalog/community.json against catalog/schema.json and semantic rules.

Live mode (--live, optional --repo owner/repo):
  - Verifies each target repo is public and has an open-source license.
  - Fetches root shelf.json (if present) and validates against catalog/manifest-schema.json.
  - Verifies icon_url returns HTTP 200, is a valid square PNG (128-512px, <= 512 KB).
  - Verifies the latest GitHub release contains matching setup installer and checksum assets.
"""

from __future__ import annotations

import argparse
import fnmatch
import json
import os
import struct
import sys
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any

from jsonschema import Draft7Validator

ROOT = Path(__file__).resolve().parent.parent
SCHEMA_PATH = ROOT / "catalog" / "schema.json"
MANIFEST_SCHEMA_PATH = ROOT / "catalog" / "manifest-schema.json"
PERSONAL_SCHEMA_PATH = ROOT / "catalog" / "personal-shelf-schema.json"
CATALOG_PATH = ROOT / "catalog" / "community.json"

ALLOWED_KINDS_BY_OS = {
    "windows": ("nsis_installer", "msi_installer"),
    "macos": ("macos_dmg", "macos_app_zip", "macos_pkg"),
    "linux": ("linux_appimage", "linux_tarball", "linux_deb", "linux_rpm"),
}

PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
MAX_ICON_BYTES = 512 * 1024
MIN_ICON_DIM = 128
MAX_ICON_DIM = 512
USER_AGENT = "ShelfCatalogValidator/1.0"


def load_json(path: Path) -> Any:
    with path.open("r", encoding="utf-8") as f:
        return json.load(f)


def validate_offline() -> tuple[dict[str, Any], dict[str, Any]]:
    schema = load_json(SCHEMA_PATH)
    manifest_schema = load_json(MANIFEST_SCHEMA_PATH)
    personal_schema = load_json(PERSONAL_SCHEMA_PATH)
    data = load_json(CATALOG_PATH)

    Draft7Validator.check_schema(schema)
    Draft7Validator.check_schema(manifest_schema)
    Draft7Validator.check_schema(personal_schema)

    validator = Draft7Validator(schema)
    errors = sorted(validator.iter_errors(data), key=lambda e: list(e.absolute_path))
    if errors:
        details = "\n".join(
            f"  - {'/'.join(str(p) for p in e.absolute_path) or '<root>'}: {e.message}"
            for e in errors
        )
        raise SystemExit(f"Schema validation failed for {CATALOG_PATH}:\n{details}")

    apps = data["apps"]
    assert len(apps) > 0, "apps must be a non-empty list"

    seen_ids: set[str] = set()
    for app in apps:
        app_id = app["id"]
        assert app_id not in seen_ids, f"Duplicate app id: {app_id}"
        seen_ids.add(app_id)
        assert not app.get("user_added", False), (
            f"Community app {app_id} must not set user_added=true"
        )
        icon_url = app["icon_url"]
        assert icon_url.startswith("https://"), f"{app_id}.icon_url must use https://"
        homepage = app.get("homepage")
        if homepage is not None:
            assert homepage.startswith("https://"), f"{app_id}.homepage must use https://"

        src = app["source"]
        assert src["install_kind"] in ALLOWED_KINDS_BY_OS["windows"], (
            f"{app_id}.source.install_kind must be nsis_installer or msi_installer"
        )
        assert len(src["asset_patterns"]) > 0, (
            f"{app_id}.source.asset_patterns must be non-empty"
        )
        assert src["executable"].strip(), f"{app_id}.source.executable must be non-empty"
        for os_name, pcfg in src.get("platforms", {}).items():
            allowed = ALLOWED_KINDS_BY_OS.get(os_name, ())
            assert pcfg["install_kind"] in allowed, (
                f"{app_id}.source.platforms.{os_name}.install_kind must be one of {allowed}"
            )
            assert len(pcfg["asset_patterns"]) > 0, (
                f"{app_id}.source.platforms.{os_name}.asset_patterns must be non-empty"
            )
            assert pcfg["executable"].strip(), (
                f"{app_id}.source.platforms.{os_name}.executable must be non-empty"
            )

    seen_removed: set[str] = set()
    for removed in data.get("removed_apps", []):
        rid = removed["id"]
        assert rid not in seen_removed, f"Duplicate removed_apps id: {rid}"
        assert rid not in seen_ids, f"App id appears in both apps and removed_apps: {rid}"
        seen_removed.add(rid)

    print(
        f"Validated {len(apps)} community catalog entries and "
        f"{len(seen_removed)} tombstones offline."
    )
    return data, manifest_schema


def http_get(url: str, *, accept: str = "*/*", token: str | None = None) -> tuple[int, bytes]:
    headers = {"User-Agent": USER_AGENT, "Accept": accept}
    if token and url.startswith("https://api.github.com/"):
        headers["Authorization"] = f"Bearer {token}"
        headers["X-GitHub-Api-Version"] = "2022-11-28"
    req = urllib.request.Request(url, headers=headers, method="GET")
    try:
        with urllib.request.urlopen(req, timeout=20) as resp:
            return resp.status, resp.read()
    except urllib.error.HTTPError as err:
        return err.code, err.read()


def check_png_icon(url: str) -> list[str]:
    errors: list[str] = []
    status, body = http_get(url)
    if status != 200:
        return [f"icon_url returned HTTP {status}: {url}"]
    if len(body) > MAX_ICON_BYTES:
        errors.append(f"icon exceeds {MAX_ICON_BYTES} bytes ({len(body)} bytes): {url}")
    if len(body) < 24 or body[:8] != PNG_SIGNATURE:
        errors.append(f"icon is not a valid PNG file: {url}")
        return errors
    width, height = struct.unpack(">II", body[16:24])
    if width != height:
        errors.append(f"icon must be square (got {width}x{height}): {url}")
    if not (MIN_ICON_DIM <= width <= MAX_ICON_DIM):
        errors.append(
            f"icon dimensions must be between {MIN_ICON_DIM} and {MAX_ICON_DIM}px "
            f"(got {width}x{height}): {url}"
        )
    return errors


def matches_any(name_lower: str, patterns: list[str]) -> bool:
    return any(fnmatch.fnmatchcase(name_lower, p.lower()) for p in patterns)


def validate_app_live(
    app: dict[str, Any], manifest_schema: dict[str, Any], token: str | None
) -> list[str]:
    errors: list[str] = []
    app_id = app["id"]
    src = app["source"]
    repo = src["repo"]

    # 1. Verify repository is public and licensed.
    st, body = http_get(
        f"https://api.github.com/repos/{repo}",
        accept="application/vnd.github+json",
        token=token,
    )
    if st != 200:
        return [f"{app_id}: GitHub repo {repo} returned HTTP {st}"]
    repo_meta = json.loads(body.decode("utf-8"))
    if repo_meta.get("private"):
        errors.append(f"{app_id}: repository {repo} must be public")
    lic = repo_meta.get("license") or {}
    if not lic.get("spdx_id") or lic.get("spdx_id") == "NOASSERTION":
        errors.append(f"{app_id}: repository {repo} must have an open-source license")

    # 2. Validate root shelf.json when present.
    m_st, m_body = http_get(f"https://raw.githubusercontent.com/{repo}/HEAD/shelf.json")
    if m_st == 200:
        try:
            manifest = json.loads(m_body.decode("utf-8"))
            validator = Draft7Validator(manifest_schema)
            m_errors = sorted(validator.iter_errors(manifest), key=lambda e: list(e.absolute_path))
            for err in m_errors:
                path = "/".join(str(p) for p in err.absolute_path) or "<root>"
                errors.append(f"{app_id}: shelf.json {path}: {err.message}")
        except json.JSONDecodeError as exc:
            errors.append(f"{app_id}: shelf.json is invalid JSON: {exc}")
    elif m_st != 404:
        errors.append(f"{app_id}: failed fetching shelf.json (HTTP {m_st})")

    # 3. Validate icon_url.
    errors.extend(f"{app_id}: {e}" for e in check_png_icon(app["icon_url"]))

    # 4. Validate latest release assets & checksums.
    r_st, r_body = http_get(
        f"https://api.github.com/repos/{repo}/releases/latest",
        accept="application/vnd.github+json",
        token=token,
    )
    if r_st != 200:
        errors.append(f"{app_id}: latest release check for {repo} returned HTTP {r_st}")
        return errors

    release = json.loads(r_body.decode("utf-8"))
    asset_names = [a["name"].lower() for a in release.get("assets", [])]
    checks = [("windows", src)]
    for os_name, pcfg in src.get("platforms", {}).items():
        checks.append((os_name, pcfg))
    for label, cfg in checks:
        excludes = cfg.get("exclude_patterns", [])
        matching_installers = [
            name
            for name in asset_names
            if matches_any(name, cfg["asset_patterns"]) and not matches_any(name, excludes)
        ]
        if not matching_installers:
            errors.append(
                f"{app_id} ({label}): latest release has no asset matching {cfg['asset_patterns']} "
                f"(excluding {excludes})"
            )
        checksum_patterns = cfg.get("checksum_patterns", [])
        if checksum_patterns:
            matching_checksums = [
                name for name in asset_names if matches_any(name, checksum_patterns)
            ]
            if not matching_checksums:
                errors.append(
                    f"{app_id} ({label}): latest release has no checksum asset matching {checksum_patterns}"
                )

    return errors


def main() -> int:
    parser = argparse.ArgumentParser(description="Validate Shelf Community catalog.")
    parser.add_argument("--live", action="store_true", help="Run live GitHub checks.")
    parser.add_argument(
        "--repo",
        action="append",
        default=[],
        help="Limit --live checks to specific owner/repo slug(s).",
    )
    args = parser.parse_args()

    data, manifest_schema = validate_offline()

    if not args.live:
        return 0

    token = os.environ.get("GITHUB_TOKEN") or None
    targets = {r.lower() for r in args.repo}
    apps = [
        app
        for app in data["apps"]
        if not targets or app["source"]["repo"].lower() in targets
    ]
    if not apps:
        print("No matching catalog apps for live validation.")
        return 0

    all_errors: list[str] = []
    for app in apps:
        errs = validate_app_live(app, manifest_schema, token)
        if errs:
            all_errors.extend(errs)
        else:
            print(f"Live OK: {app['id']} ({app['source']['repo']})")

    if all_errors:
        print("Live validation failed:", file=sys.stderr)
        for err in all_errors:
            print(f"  - {err}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
