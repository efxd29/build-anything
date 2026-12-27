#!/usr/bin/env python3
"""Build the phone input package from Ben's own verified Minecraft files.

Runs on the coordinator's machine (never in CI, never uploaded to the
public repository): it packs exactly what the shell's Java-free assemble
reads from input/ -- the facts archive from CI, Ben's client jar, the
asset index, and only the asset-store subset assemble copies (panorama,
fonts, built-in packs, languages; sounds are a separate later step) --
into one zip whose top level is input/, ready to extract into
/storage/emulated/0/games/com.mojang/ on the phone.

Every packed file is SHA-1 verified against the pin / asset index first;
a mismatch aborts instead of shipping a package that fails on the phone.
The zip contains Mojang files: deliver it to Ben privately only, never
to the public repo/release/artifact.
"""

import argparse
import hashlib
import json
import os
import zipfile

# Pin: upstream research-lock.json at nightly 0342a42 (Minecraft 26.4.1).
CLIENT_SHA1 = "c51ee711a01fe08367403248f57ab6be85b372ac"
INDEX_SHA1 = "0ce67b61b37acccf33b9851b92095c2b8343f9a9"
INDEX_ID = "36"
VERSION = "26.4.1"

PANORAMA = {
    f"minecraft/textures/gui/title/background/panorama_{i}.png" for i in range(6)
} | {"minecraft/textures/gui/title/background/panorama_overlay.png"}


def is_assemble_object(name):
    """Same subset as fetch-mojang-inputs.py / sounds.rs optional_imports."""
    return (
        name in PANORAMA
        or name.startswith("minecraft/font/")
        or name.startswith("minecraft/resourcepacks/")
        or name == "pack.mcmeta"
        or name.startswith("minecraft/lang/")
    )


def sha1_file(path):
    h = hashlib.sha1()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--private-assets", required=True,
                    help="folder holding minecraft/ + server-jars/ (Ben's copy)")
    ap.add_argument("--facts",
                    help="horizon-facts-26.4.1.zip from the CI artifact; "
                         "without it the package is marked INCOMPLETE")
    ap.add_argument("--out", required=True, help="zip to write")
    args = ap.parse_args()

    mc = os.path.join(args.private_assets, "minecraft")
    jar = os.path.join(mc, "versions", VERSION, f"{VERSION}.jar")
    index = os.path.join(mc, "assets", "indexes", f"{INDEX_ID}.json")
    store = os.path.join(mc, "assets", "objects")
    if sha1_file(jar) != CLIENT_SHA1:
        raise SystemExit(f"client jar sha1 != pin {CLIENT_SHA1}")
    if sha1_file(index) != INDEX_SHA1:
        raise SystemExit(f"asset index sha1 != pin {INDEX_SHA1}")
    objects = json.load(open(index))["objects"]
    subset = {n: o for n, o in objects.items() if is_assemble_object(n)}

    entries = []  # (source path, zip name)
    if args.facts:
        if not os.path.isfile(args.facts):
            raise SystemExit(f"facts archive missing: {args.facts}")
        entries.append((args.facts, f"input/horizon-facts-{VERSION}.zip"))
    entries.append((jar, f"input/{VERSION}.jar"))
    entries.append((index, f"input/assets/indexes/{INDEX_ID}.json"))
    total = 0
    for name, info in sorted(subset.items()):
        h = info["hash"]
        src = os.path.join(store, h[:2], h)
        if not os.path.isfile(src) or os.path.getsize(src) != info["size"] \
                or sha1_file(src) != h:
            raise SystemExit(f"asset object {name} ({h}) missing/corrupt")
        entries.append((src, f"input/assets/objects/{h[:2]}/{h}"))
        total += info["size"]

    complete = bool(args.facts)
    readme = (
        f"Minecraft {VERSION} input package"
        f"{'' if complete else ' -- INCOMPLETE: horizon-facts zip not included yet'}\n"
        "\n"
        "Extract this zip into /storage/emulated/0/games/com.mojang/\n"
        "(so input/26.4.1.jar and input/assets/indexes/36.json exist),\n"
        "then reopen the Minecraft app. It assembles resources itself\n"
        "(no Java) and should reach the title screen. If all-files access\n"
        "is not granted yet, extract into\n"
        "Android/data/com.mojang/files/games/com.mojang/ instead -- the\n"
        "app log (logs/shell.log) names the folder it actually uses.\n"
        "\n"
        f"Contents: client jar + asset index {INDEX_ID} + {len(subset)} asset\n"
        f"objects ({total} bytes, panorama/fonts/packs/languages subset\n"
        "assemble copies; sounds come later, audio is off in Tahap 2)"
        + (f" + horizon-facts-{VERSION}.zip (computed tables from CI).\n"
           if complete else ".\n")
    )
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    fixed = zipfile.ZipInfo("x")
    fixed.date_time = (2026, 12, 27, 0, 0, 0)
    fixed.compress_type = zipfile.ZIP_DEFLATED
    with zipfile.ZipFile(args.out, "w", zipfile.ZIP_DEFLATED,
                         compresslevel=6) as z:
        info = zipfile.ZipInfo("input/READ-ME-PACKAGE.txt",
                               date_time=fixed.date_time)
        info.compress_type = zipfile.ZIP_DEFLATED
        z.writestr(info, readme)
        for src, name in entries:
            info = zipfile.ZipInfo(name, date_time=fixed.date_time)
            info.compress_type = zipfile.ZIP_DEFLATED
            with open(src, "rb") as f:
                z.writestr(info, f.read())
    print(f"{args.out}: {os.path.getsize(args.out)} bytes, "
          f"{len(entries) + 1} entries, objects {len(subset)} "
          f"({total} bytes), facts {'yes' if complete else 'NO - incomplete'}")


if __name__ == "__main__":
    main()
