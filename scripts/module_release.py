"""Route versioned Canopus updates separately from firmware and preserve both catalogs."""
from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import tempfile
import tomllib
from pathlib import Path

from scripts.build_canopus_store_manifest import QUARANTINED_MODULE_IDS, build_manifest, write_pages_bundle
from scripts.generate_release_notes import PUBLISHED_MODULE_DIRS, module_consumers
from scripts.release_ota import (
    FULL_IMAGES, STABLE_TAG_RE, download_verified, github_assets, published_history,
)

MODULES = dict(PUBLISHED_MODULE_DIRS)
WORKFLOW = ".github/workflows/build-release.yml"
CATALOG = "canopus_manifest.json"
OTA_SNAPSHOT = "firmware_ota.json"
# Release plumbing, docs and host tests do not ship on the watch. Everything
# else outside a module or its included sources defaults to full.
AUXILIARY = {
    ".github/workflows/module-regressions.yml", "rec_export_server/test_rec_server.py",
    ".github/workflows/build-companions.yml", ".github/workflows/deploy-docs.yml",
    ".github/workflows/ephemeris-lab.yml",
    WORKFLOW, "scripts/module_release.py", "scripts/stage_store_site.py",
    "scripts/release_ota.py", "scripts/generate_release_notes.py", "scripts/build_docs_site.py",
}


def changed_modules(paths: list[str]) -> list[str] | None:
    """None requires firmware, an empty list means validation only."""
    consumers = module_consumers(Path("."))
    folders = set()
    for path in paths:
        if (path in AUXILIARY or path.startswith(("docs/", "scripts/test_", "ephemeris_lab/")) or path.endswith(".md")
                or re.fullmatch(r"(?:canopus_store|debug_quickapp|hrv_quickapp|iptv_quickapp)/test/[^/]+\.test\.mjs", path)):
            continue
        if path in consumers:
            folders.update(consumers[path])
            continue
        match = re.fullmatch(r"canopus/modules/([a-z0-9-]+-o65m)/.+", path)
        if not match or match[1] not in MODULES:
            return None
        folders.add(match[1])
    return sorted(folders)


RUST_TOOLCHAIN_IF = (
    "needs.plan.outputs.mode == 'firmware' || "
    "contains(format(',{0},', needs.plan.outputs.changed), ',astrolink,') || "
    "contains(format(',{0},', needs.plan.outputs.changed), ',bandauth,')"
)
RUSTC_VERSION_STEP = {
    "name": "Record Rust compiler version",
    "id": "rustc",
    "run": 'echo "version=$(rustc -V | sha256sum | cut -c1-12)" >> "$GITHUB_OUTPUT"',
}
SELECTIVE_BUILD_ENV = {
    "BUILD_MODE": "${{ needs.plan.outputs.mode }}",
    "CHANGED_MODULES": "${{ needs.plan.outputs.changed }}",
}
SHOULD_BUILD_HELPER = (
    "should_build() {\n"
    '  [[ "$BUILD_MODE" == firmware || ",$CHANGED_MODULES," == *",$1,"* ]]\n'
    "}\n"
)


def _unwrap_selective_build(script: str) -> str:
    """Unwrap mode/module guards that are unconditionally true during firmware builds."""
    script = script.replace(SHOULD_BUILD_HELPER, "")
    known_ids = set(MODULES.values())
    lines = script.splitlines(keepends=True)
    out: list[str] = []
    i = 0
    while i < len(lines):
        line = lines[i]
        is_fw_guard = line in (
            'if [[ "${{ needs.plan.outputs.modules_only }}" == false ]]; then\n',
            'if [[ "${{ needs.plan.outputs.mode }}" == firmware ]]; then\n',
            'if [[ "$BUILD_MODE" == firmware ]]; then\n',
        )
        mod_match = re.fullmatch(r"if should_build ([a-z0-9_]+); then\n", line)
        if is_fw_guard or (mod_match and mod_match[1] in known_ids):
            body: list[str] = []
            heredoc: str | None = None
            j = i + 1
            while j < len(lines):
                cur = lines[j]
                if heredoc is not None:
                    body.append(cur)
                    if cur.rstrip("\r\n") == heredoc:
                        heredoc = None
                    j += 1
                    continue
                if cur == "fi\n":
                    out.extend(body)
                    i = j + 1
                    break
                if not cur.startswith("  "):
                    out.append(line)
                    i += 1
                    break
                dedented = cur[2:]
                body.append(dedented)
                hd = re.search(r"<<\s*'([A-Za-z0-9_]+)'\s*$", dedented)
                if hd:
                    heredoc = hd[1]
                j += 1
            else:
                out.append(line)
                i += 1
            continue
        out.append(line)
        i += 1
    return "".join(out)


def firmware_recipe(workflow: str) -> list[dict]:
    """Only allow CI changes alongside modules if the firmware build inputs stay intact."""
    import yaml

    jobs = yaml.safe_load(workflow)["jobs"]
    recipe = []
    for job in ("build-firmware", "build-rpk", "build-store-rpk", "build-debug-rpk", "build-canopus-module"):
        recipe.append({"job": job, "env": jobs[job].get("env"), "runner": jobs[job]["runs-on"]})
        steps = jobs[job]["steps"]
        for step in steps:
            name = step.get("name", "")
            if name.startswith("Build one incremental OTA"):
                break  # packaging, release notes, and deployment follow image creation
            if name.startswith(("Resolve firmware tag", "Test module settings", "Upload Canopus Supervisor")):
                continue
            if job == "build-canopus-module" and step == RUSTC_VERSION_STEP:
                continue
            if job == "build-canopus-module" and name == "Install Rust toolchain":
                if step.get("if") == RUST_TOOLCHAIN_IF:
                    step.pop("if")
            if job == "build-canopus-module" and name == "Cache Canopus CLI cargo build":
                cfg = step.get("with", {})
                if isinstance(cfg.get("key"), str):
                    cfg["key"] = cfg["key"].replace("${{ steps.rustc.outputs.version }}-", "")
                if isinstance(cfg.get("restore-keys"), str):
                    cfg["restore-keys"] = cfg["restore-keys"].replace(
                        "${{ runner.os }}-canopus-cli-${{ steps.rustc.outputs.version }}-\n", ""
                    )
            if name.startswith("Reuse the signed HRV"):
                step["env"].pop("TAG", None)
            if name.startswith("Build canopus-cli"):
                if step.get("env") == SELECTIVE_BUILD_ENV:
                    step.pop("env")
                step["run"] = _unwrap_selective_build(step["run"])
            recipe.append(step)
    return recipe


def changes_since(base: str) -> list[str] | None:
    paths = subprocess.check_output(
        ["git", "diff", "--name-only", "--no-renames", "-z", base, "HEAD"], text=True
    ).split("\0")
    folders = changed_modules([p for p in paths if p])
    if folders is not None and WORKFLOW in paths:
        old = subprocess.check_output(["git", "show", f"{base}:{WORKFLOW}"], text=True)
        if firmware_recipe(old) != firmware_recipe(Path(WORKFLOW).read_text()):
            return None
    return folders


def plan(tag: str, force: bool, before: str = "") -> dict[str, str]:
    result = dict(previous="", firmware="", mode="firmware", changed="")
    # A docs-only push to main shouldn't rebuild unrelated, unreleased work.
    # Tags always compare the entire range since the last published release.
    if not tag and not force and re.fullmatch(r"[a-f0-9]{40}", before) and before != "0" * 40:
        try:
            if changes_since(before) == []:
                return dict(result, mode="verify")
        except subprocess.CalledProcessError:
            # The old tip can be unreachable after a force push.
            print("Previous push unavailable, comparing against published history")

    history = published_history(tag)
    previous = next(iter(history), "")
    firmware = next((t for t, names in history.items() if FULL_IMAGES <= names), "")
    result.update(previous=previous, firmware=firmware)
    if (force or not firmware or CATALOG not in history[previous]
            or (tag and not STABLE_TAG_RE.fullmatch(tag))):
        return result

    folders = changes_since(previous)
    if folders is None:
        return result
    if not folders:
        return dict(result, mode="verify")
    ids = []
    for folder in folders:
        path = Path("canopus/modules") / folder / "Canopus.toml"
        if not path.is_file():
            return result
        mod = tomllib.loads(path.read_text())["module"]
        if mod["id"] != MODULES[folder]:
            raise ValueError(f"Invalid module ID in {path}")
        ids.append(mod["id"])
    return dict(result, mode="modules", changed=",".join(ids))


def restore_ota(firmware: str, pages_url: str, out: Path) -> None:
    """Pages deployments replace the whole site. Preserve the last real OTA verbatim."""
    assets = {a["name"]: a for a in github_assets(firmware)}
    out.mkdir(parents=True)
    manifest = out / "manifest.json"
    if OTA_SNAPSHOT in assets:
        snapshot = out / OTA_SNAPSHOT
        download_verified(firmware, assets[OTA_SNAPSHOT], snapshot)
        snapshot.rename(manifest)
    else:
        # Bootstrap from the live site for firmware published before snapshots.
        subprocess.run(["curl", "-fsSL", "--max-time", "30", "--retry", "2",
                        "-o", str(manifest), pages_url.rstrip("/") + "/ota/manifest.json"], check=True)
    data = json.loads(manifest.read_bytes())
    if data["schema"] != 1 or data["release_tag"] != firmware:
        raise ValueError(f"Expected OTA manifest for {firmware}")
    packages = data["packages"] + data["github_only"]
    expected = {name for name in assets if name.endswith(("_slim.zip", "_ddelta.zip"))}
    if len(packages) != len(expected) or {p["name"] for p in packages} != expected:
        raise ValueError("Incomplete prior OTA catalog")
    for pkg in packages:
        name = pkg["name"]
        asset = assets[name]
        if (not re.fullmatch(r"[A-Za-z0-9._-]+", name) or asset["size"] != pkg["size"]
                or asset["digest"] != "sha256:" + pkg["sha256"]):
            raise ValueError(f"Invalid prior OTA asset: {name}")
        if pkg in data["packages"]:
            download_verified(firmware, asset, out / name)


def should_resume(tag: str, previous: str) -> bool:
    """A failed Pages deployment can be retried, but never rewind a newer release."""
    if not STABLE_TAG_RE.fullmatch(tag):
        raise ValueError("Expected stable module tag")

    def query(path: str, field: str) -> str:
        return subprocess.check_output(
            ["gh", "api", "repos/{owner}/{repo}/" + path, "--jq", field], text=True
        ).strip()

    if query(f"commits/{tag}", ".sha") != subprocess.check_output(
            ["git", "rev-parse", "HEAD"], text=True).strip():
        raise ValueError("Release tag no longer matches this checkout")
    latest = query("releases/latest", ".tag_name")
    if latest not in (previous, tag):
        raise ValueError(f"Refusing to replace the store for {latest}")
    return latest == tag


def stage_catalog(tag: str, previous: str, changed: set[str], repo: str, pages_url: str,
                  builds: Path, release: Path, pages: Path, cache: Path,
                  *, resume: bool = False, repo_root: Path = Path(".")) -> list[str]:
    """Publish only changed files. Preserve byte identity and original URLs for all others."""
    # Once the release exists, its verified catalog is authoritative. A rerun
    # can produce different bytes for the same version and must never publish those.
    if not changed:
        raise ValueError("Incomplete or unexpected set of module builds")
    base = tag if resume else previous
    assets = {a["name"]: a for a in github_assets(base)}
    download_verified(base, assets[CATALOG], cache / CATALOG)
    old = json.loads((cache / CATALOG).read_bytes())
    if old["release_tag"] != base or old["schema"] != 1:
        raise ValueError("Unexpected previous module catalog")
    prior = {m["id"]: m for m in old["modules"]}
    if len(prior) != len(old["modules"]):
        raise ValueError("Incomplete or unexpected set of module builds")
    # Retire quarantined binaries when carrying forward the previous catalog.
    # A resume must preserve the already published catalog byte-for-byte.
    if not resume:
        for mid in QUARANTINED_MODULE_IDS:
            prior.pop(mid, None)
    if resume:
        if not changed <= prior.keys():
            raise ValueError("Incomplete or unexpected set of module builds")
        names = {prior[mid]["filename"] for mid in changed}
        if set(assets) != names | {CATALOG, "SHA256SUMS.txt"}:
            raise ValueError("Existing release does not match the planned module update")

    # Selective builds only populate `builds` with changed modules. Reconstruct a
    # complete input directory using verified prior binaries for unchanged modules
    # (or all modules when resuming Pages), so build_manifest checks every
    # Canopus.toml version without rebuilding untouched packages.
    prefix = f"https://github.com/{repo}/releases/download/"
    catalog_dir = cache / "catalog"
    catalog_dir.mkdir()
    preserved: dict[str, Path] = {}
    for mid, before in prior.items():
        if mid in changed and not resume:
            continue
        filename = before["filename"]
        url = before["github_url"]
        source = url.removeprefix(prefix).split("/")[0]
        if (not STABLE_TAG_RE.fullmatch(source) or url != f"{prefix}{source}/{filename}"
                or not re.fullmatch(r"[a-z0-9_]+-\d+\.\d+\.\d+\.canopus", filename)):
            raise ValueError(f"Invalid module source for {mid}")
        if (source == tag) != (mid in changed):
            raise ValueError(f"Unexpected release tag for {mid}")
        meta = {"digest": "sha256:" + before["sha256"], "size": before["size"]}
        if source == tag and any(assets[filename][k] != v for k, v in meta.items()):
            raise ValueError(f"Published asset conflicts with catalog for {mid}")
        binary = cache / filename
        download_verified(source, meta, binary)
        preserved[mid] = binary
        shutil.copy2(binary, catalog_dir / filename)
    if not resume:
        for path in sorted(builds.glob("*.canopus")):
            if path.name.split("-", 1)[0] in changed:
                dst = catalog_dir / path.name
                if not dst.exists():
                    shutil.copy2(path, dst)

    manifest, items = build_manifest(repo_root, catalog_dir, tag, repo, pages_url)
    if old["target"] != manifest["target"]:
        raise ValueError("Unexpected previous module catalog")
    ids = {m["id"] for m, _ in items}
    expected = set(prior) if resume else prior.keys() | changed
    if not changed <= ids or ids != expected or len(items) != len(ids):
        raise ValueError("Incomplete or unexpected set of module builds")

    if not resume:
        stale = [item["id"] for item, _ in items if item["id"] in changed & prior.keys()
                 and (item["version_code"] <= prior[item["id"]]["version_code"]
                      or item["version"] == prior[item["id"]]["version"])]
        if stale:
            raise ValueError(f"{', '.join(stale)}: bump both version and version_code before releasing")
        release.mkdir()
    sources = []
    updates = []
    for item, binary in items:
        mid = item["id"]
        before = prior.get(mid)
        if mid in changed and not resume:
            shutil.copy2(binary, release / binary.name)
            updates.append(f"- `{mid}` → `{item['version']}`")
        else:
            if any(before[k] != item[k] for k in ("version", "version_code", "filename")):
                raise ValueError(f"Unexpected version change for {mid}")
            if resume and before["pages_path"] != item["pages_path"]:
                raise ValueError(f"Unexpected Pages path for {mid}")
            if not resume:
                item.update({k: before[k] for k in ("size", "sha256", "github_url")})
            binary = preserved[mid]
        sources.append((item, binary))
    write_pages_bundle(pages, old if resume else manifest, sources)
    if not resume:
        (release / CATALOG).write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n")
    return updates


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["plan", "stage"])
    parser.add_argument("--tag", default="")
    parser.add_argument("--force-firmware", action="store_true")
    args = parser.parse_args()
    if args.command == "plan":
        result = plan(args.tag, args.force_firmware, os.environ.get("PUSH_BEFORE", ""))
        print(result)
        if "GITHUB_OUTPUT" in os.environ:
            with open(os.environ["GITHUB_OUTPUT"], "a") as f:
                for k, v in result.items():
                    print(f"{k}={v}", file=f)
        return

    repo, url = os.environ["GITHUB_REPOSITORY"], os.environ["PAGES_BASE_URL"]
    previous, firmware = os.environ["PREVIOUS"], os.environ["FIRMWARE"]
    resume = should_resume(args.tag, previous)
    pages = Path("pages_dist")
    with tempfile.TemporaryDirectory() as tmp:
        updates = stage_catalog(args.tag, previous, set(os.environ["CHANGED"].split(",")), repo, url,
                                Path("out_canopus"), Path("release_assets"), pages, Path(tmp), resume=resume)
    if os.environ.get("DEPLOY_PAGES") == "true":
        restore_ota(firmware, url, pages / "ota")
    if "GITHUB_OUTPUT" in os.environ:
        with open(os.environ["GITHUB_OUTPUT"], "a") as f:
            print(f"resume={str(resume).lower()}", file=f)
    if resume:
        print(f"Restored published {args.tag} assets for Pages, leaving GitHub untouched")
        return
    Path("release_notes.md").write_text(
        f"## Canopus 模块更新 · {args.tag}\n\n已安装 Canopus 的用户直接在模块商店更新即可，无需刷机。\n\n"
        + "\n".join(updates)
        + f"\n\n本次不发布全量包或 Slim，不改变固件版本及代码、资源基线。"
          f"首次刷机请下载 [固件 {firmware}](https://github.com/{repo}/releases/tag/{firmware})。\n"
    )


if __name__ == "__main__":
    main()
