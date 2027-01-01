#!/usr/bin/env python3
"""Fetch the pinned Minecraft Java Edition files from Mojang's official CDN.

Generic Mojang-input fetching for Reborn Horizon only.

CI-only helper for the prepare-facts / assemble-check jobs. It replaces the
old "upload Ben's minecraft-inputs.tar.gz to a release" route: this
repository is public, so Mojang files must never be uploaded to it (repo,
release or artifact). Instead Ben's own GitHub Actions downloads the exact
pinned files from the official piston-meta / piston-data / libraries /
resources hosts -- the same download the official launcher and
`horizon-launcher prepare --download` perform for the game's owner -- and
verifies every file's SHA-1 against the pin in upstream research-lock.json
and the version JSON. Nothing downloaded here leaves the CI workspace;
only the computed-tables facts archive (no Mojang code/assets/jars, see
upstream docs/prepare-without-java.md) is uploaded as an artifact.

Layout written under --out (what horizon-prepare --minecraft-dir expects):
  minecraft/versions/<version>/<version>.jar + <version>.json
  minecraft/libraries/<maven path>          (Linux rule selection)
  minecraft/assets/indexes/<index-id>.json
  minecraft/assets/objects/<hash[:2]>/<hash>
  server.jar

--objects all       every asset object (prepare --complete needs sounds)
--objects assemble  only the subset `assemble` copies from the store:
                    panorama, fonts, built-in packs, languages
                    (crates/horizon-prepare/src/sounds.rs optional_imports)

--dry-run with --version-json/--asset-index local files prints the plan
(counts/bytes) without any network access; used to verify the selection
logic against a known install.
"""

import argparse
import concurrent.futures
import hashlib
import json
import os
import sys
import urllib.request

PANORAMA = {
    f"minecraft/textures/gui/title/background/panorama_{i}.png" for i in range(6)
} | {"minecraft/textures/gui/title/background/panorama_overlay.png"}


def is_assemble_object(name):
    """The asset-store subset assemble copies (sounds.rs optional_imports)."""
    return (
        name in PANORAMA
        or name.startswith("minecraft/font/")
        or name.startswith("minecraft/resourcepacks/")
        or name == "pack.mcmeta"
        or name.startswith("minecraft/lang/")
    )


def sha1_bytes(data):
    return hashlib.sha1(data).hexdigest()


def sha1_file(path):
    h = hashlib.sha1()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def download(url, dest, sha1, size):
    """Download url to dest, verifying size+SHA-1; skip a correct file."""
    if os.path.isfile(dest) and os.path.getsize(dest) == size \
            and sha1_file(dest) == sha1:
        return "kept"
    os.makedirs(os.path.dirname(dest), exist_ok=True)
    tmp = dest + ".part"
    last = None
    for attempt in range(4):
        try:
            req = urllib.request.Request(
                url, headers={"User-Agent": "Minecraft-prepare/26.4.1"})
            with urllib.request.urlopen(req, timeout=120) as resp, \
                    open(tmp, "wb") as f:
                while True:
                    chunk = resp.read(1 << 20)
                    if not chunk:
                        break
                    f.write(chunk)
            if os.path.getsize(tmp) != size:
                raise IOError(f"size {os.path.getsize(tmp)} != {size}")
            got = sha1_file(tmp)
            if got != sha1:
                raise IOError(f"sha1 {got} != {sha1}")
            os.replace(tmp, dest)
            return "downloaded"
        except Exception as e:  # retry transient CDN/network failures
            last = e
            if os.path.exists(tmp):
                os.remove(tmp)
    raise IOError(f"{url} -> {dest}: {last}")


def fetch_bytes(url):
    req = urllib.request.Request(
        url, headers={"User-Agent": "Minecraft-prepare/26.4.1"})
    with urllib.request.urlopen(req, timeout=120) as resp:
        return resp.read()


def linux_libraries(version_json):
    """Libraries the official launcher installs on Linux.

    Rule shape at the pin is only {"action":"allow","os":{"name":...}};
    anything more complex fails loudly instead of guessing.
    """
    selected = []
    for lib in version_json["libraries"]:
        rules = lib.get("rules")
        if rules:
            for rule in rules:
                if set(rule) - {"action", "os"} or set(rule.get("os", {})) - {"name"}:
                    raise SystemExit(f"unsupported library rule: {rule}")
            if not any(r.get("action") == "allow"
                       and r.get("os", {}).get("name") == "linux"
                       for r in rules):
                continue
        artifact = lib["downloads"]["artifact"]
        selected.append(artifact)
    return selected


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--lock", required=True,
                    help="upstream research-lock.json (the pin)")
    ap.add_argument("--out", required=True, help="inputs folder to write")
    ap.add_argument("--objects", choices=["all", "assemble"], default="all")
    ap.add_argument("--dry-run", action="store_true",
                    help="print the plan only; needs local JSON files")
    ap.add_argument("--version-json", help="local version JSON (dry-run)")
    ap.add_argument("--asset-index", help="local asset index JSON (dry-run)")
    args = ap.parse_args()

    lock = json.load(open(args.lock))["minecraft"]
    version = lock["version"]

    if args.version_json:
        version_bytes = open(args.version_json, "rb").read()
    elif args.dry_run:
        raise SystemExit("--dry-run needs --version-json and --asset-index")
    else:
        # Version JSON address pattern named in upstream artifacts.rs.
        url = (f"https://piston-meta.mojang.com/v1/packages/"
               f"{lock['manifest_sha1']}/{version}.json")
        version_bytes = fetch_bytes(url)
    if sha1_bytes(version_bytes) != lock["manifest_sha1"]:
        raise SystemExit("version JSON sha1 != research-lock manifest_sha1")
    vj = json.loads(version_bytes)
    if vj["id"] != version:
        raise SystemExit(f"version JSON id {vj['id']} != lock {version}")
    for side in ("client", "server"):
        if vj["downloads"][side]["sha1"] != lock[f"{side}_sha1"]:
            raise SystemExit(f"{side} sha1 != research-lock pin")
    index_info = vj["assetIndex"]
    if index_info["sha1"] not in lock["accepted_asset_index_sha1"]:
        raise SystemExit("asset index sha1 not accepted by research-lock")

    if args.asset_index:
        index_bytes = open(args.asset_index, "rb").read()
    else:
        index_bytes = fetch_bytes(index_info["url"])
    if sha1_bytes(index_bytes) != index_info["sha1"]:
        raise SystemExit("asset index sha1 mismatch")
    objects = json.loads(index_bytes)["objects"]
    if args.objects == "assemble":
        objects = {n: o for n, o in objects.items() if is_assemble_object(n)}
    libraries = linux_libraries(vj)

    plan = [
        ("client jar", vj["downloads"]["client"]["size"]),
        ("server jar", vj["downloads"]["server"]["size"]),
        ("libraries", sum(a["size"] for a in libraries)),
        ("asset objects", sum(o["size"] for o in objects.values())),
    ]
    print(f"Minecraft {version}, asset index {index_info['id']}, "
          f"objects mode {args.objects}")
    for label, size in plan:
        print(f"  {label}: {size} bytes")
    print(f"  libraries: {len(libraries)} files, "
          f"objects: {len(objects)} files")
    if args.dry_run:
        print("dry-run: nothing downloaded")
        return

    mc = os.path.join(args.out, "minecraft")
    jobs = []  # (url, dest, sha1, size)

    def add(url, dest, sha1, size):
        jobs.append((url, dest, sha1, size))

    version_dir = os.path.join(mc, "versions", version)
    os.makedirs(version_dir, exist_ok=True)
    with open(os.path.join(version_dir, f"{version}.json"), "wb") as f:
        f.write(version_bytes)
    client = vj["downloads"]["client"]
    add(client["url"], os.path.join(version_dir, f"{version}.jar"),
        client["sha1"], client["size"])
    server = vj["downloads"]["server"]
    add(server["url"], os.path.join(args.out, "server.jar"),
        server["sha1"], server["size"])
    indexes = os.path.join(mc, "assets", "indexes")
    os.makedirs(indexes, exist_ok=True)
    with open(os.path.join(indexes, f"{index_info['id']}.json"), "wb") as f:
        f.write(index_bytes)
    for artifact in libraries:
        add(artifact["url"],
            os.path.join(mc, "libraries", artifact["path"]),
            artifact["sha1"], artifact["size"])
    store = os.path.join(mc, "assets", "objects")
    for info in objects.values():
        h = info["hash"]
        add(f"https://resources.download.minecraft.net/{h[:2]}/{h}",
            os.path.join(store, h[:2], h), h, info["size"])

    done = 0
    with concurrent.futures.ThreadPoolExecutor(max_workers=16) as pool:
        futures = [pool.submit(download, *job) for job in jobs]
        for fut in concurrent.futures.as_completed(futures):
            fut.result()  # raises with the failing URL named
            done += 1
            if done % 500 == 0 or done == len(jobs):
                print(f"  {done}/{len(jobs)} files verified", flush=True)
    print(f"inputs ready in {args.out} "
          f"({len(jobs)} files, every SHA-1 verified)")


if __name__ == "__main__":
    main()
