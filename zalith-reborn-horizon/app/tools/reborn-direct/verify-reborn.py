#!/usr/bin/env python3
"""Verify the reborn-direct APK contract before it becomes an artifact.

Checks (fail hard on any):
  - zip entries: lib/arm64-v8a/libminecraft.so present,
    assets/horizon-facts-26.4.1.zip present, menu dex present
    (classes.dex), NO assets/components/**, NO jre/lwjgl/pojavexec/
    renderer/AWT/SDL native libs, NO non-arm64 lib ABI dirs;
  - version grass-block icon entry bytes hash to Ben's exact image
    (zero modification; aapt2 must not re-encode it);
  - aapt2 badging: package com.movtery.zalithlauncher (original), label Zalith Reborn;
  - aapt2 xmltree: net.kdt.pojavlaunch.HorizonActivity declared with
    android.app.lib_name="minecraft", SplashActivity still declared,
    no hasCode=false (menu dex must stay loadable).
Prints size + SHA-256. Signing itself is verified by apksigner in the
workflow before this runs.

Usage:
    verify-reborn.py --apk ZalithReborn-7.apk \
        --badging badging.txt --xmltree xmltree.txt
"""
import argparse
import hashlib
import os
import re
import sys
import zipfile

BANNED_LIB_SUBSTRINGS = (
    "pojavexec", "osmesa", "angle", "gl4es", "vulkan_freedreno",
    "shaderc", "spirv", "shaderconv", "virgl", "awt", "unpack200",
    "linkerhook", "exithook", "driver_helper", "sdl2", "sdl3",
    "openal", "freetype", "imgui", "lwjgl",
)


def fail(msg):
    print(f"verify-reborn: FAIL: {msg}", file=sys.stderr)
    sys.exit(1)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--apk", required=True)
    ap.add_argument("--badging", required=True, help="aapt2 dump badging output file")
    ap.add_argument("--xmltree", required=True,
                    help="aapt2 dump xmltree --file AndroidManifest.xml output file")
    args = ap.parse_args()

    if not os.path.isfile(args.apk):
        fail(f"APK missing: {args.apk}")
    with zipfile.ZipFile(args.apk) as zf:
        entries = zf.namelist()
    entry_set = set(entries)
    print(f"verify-reborn: {len(entries)} zip entries")

    for required in ("AndroidManifest.xml", "resources.arsc", "classes.dex",
                     "lib/arm64-v8a/libminecraft.so",
                     "assets/horizon-facts-26.4.1.zip"):
        if required not in entry_set:
            fail(f"required entry missing: {required}")
    print("verify-reborn: engine .so + facts asset + menu dex present")

    # 26.4.1 must be registered as an installed version in the menu
    # dex (VersionsManager refresh creates its version folder; Ben
    # 2026-12-31: name is just "26.4.1", side text is the nightly).
    with zipfile.ZipFile(args.apk) as zf:
        dex = b"".join(zf.read(e) for e in entries
                       if re.fullmatch(r"classes\d*\.dex", e))
    if b"26.4.1.json" not in dex:
        fail("26.4.1 version registration missing from menu dex; "
             "Version Management would be empty")
    # Note: the old folder name string remains in dex only for the
    # one-time folder migration; the registered name is "26.4.1".
    if b"nightly-2026-12-29-fbf1ec3" not in dex:
        fail("nightly display string missing from menu dex")
    print("verify-reborn: 26.4.1 registration + nightly display in dex")

    # Download platform (Ben 2026-12-31): Horizon registry helper is
    # the default, Modrinth stays, CurseForge helper is not wired.
    if b"HorizonHelper" not in dex:
        fail("HorizonHelper missing from menu dex; Download Horizon "
             "platform not planted")
    if b"horizon-rust.github.io/horizon-mods" not in dex:
        fail("official Horizon registry URL missing from menu dex")
    print("verify-reborn: Horizon download platform in dex")

    # HorizonActivity must init Tools.currentDisplayMetrics itself
    # (NativeActivity in :game never runs BaseActivity's init);
    # without it ControlLayout.loadLayout crashes in
    # ControlData.<clinit> -> Tools.dpToPx NPE (Ben 2026-12-31).
    if b"initDisplayMetrics" not in dex:
        fail("HorizonActivity.initDisplayMetrics missing from dex; "
             "controls would crash on null currentDisplayMetrics")
    print("verify-reborn: HorizonActivity display-metrics init in dex")

    # Overlay and engine live in ONE activity/window, like ZaRust:
    # attachOverlay addContentViews the original ControlLayout above
    # the NativeActivity SurfaceView in the same window. The old
    # separate attached-window glue (addOverlay, ZalithReborn-16..18)
    # left the buttons undrawn over a black screen, so it must not
    # come back. Fail hard if the same-window glue or the
    # touch-fallthrough ControlLayout subclass is missing.
    for marker in (b"HorizonControlLayout", b"attachOverlay", b"showControls"):
        if marker not in dex:
            fail(f"{marker.decode()} missing from dex; Zalith same-window "
                 "overlay glue not planted")
    if b"addOverlay" in dex:
        fail("addOverlay still in dex; old separate overlay-window glue "
             "must stay removed")
    print("verify-reborn: Zalith same-window overlay glue in dex")

    # Old shell total-removed (Ben 2026-12-31): its menu/account/
    # download strings must not exist in the engine .so. Play boots
    # Horizon directly, no intermediate page.
    with zipfile.ZipFile(args.apk) as zf:
        so = zf.read("lib/arm64-v8a/libminecraft.so")
    for banned in (b"Minecraft shell", b"microsoft-client-id",
                   b"shell.log", b"Agree and Install"):
        if banned in so:
            fail(f"old shell string {banned!r} still in libminecraft.so; "
                 "shell not removed total")
    print("verify-reborn: no old shell strings in libminecraft.so")


    # Ben's grass-block image with white background transparent
    # (2026-12-31 14:02 white complaint) must survive apktool/aapt2
    # byte-for-byte. Fail hard if re-encoded/resized. The workflow
    # rebuilds with apktool --no-crunch for exactly this (run #17:
    # crunch turned 74f2af82... into b08a9712...).
    icon_entries = [e for e in entries
                    if re.fullmatch(r"res/drawable[^/]*/ic_minecraft\.(jpg|jpeg|png)", e)]
    if len(icon_entries) != 1:
        fail(f"version icon entries {icon_entries}, expected exactly one")
    with zipfile.ZipFile(args.apk) as zf:
        icon_hash = hashlib.sha256(zf.read(icon_entries[0])).hexdigest()
    if icon_hash != "74f2af825a49bb1cbe4c1d80795f20ca69857f351347bcc6f72cfcee00a964fc":
        fail(f"version icon {icon_entries[0]} sha256 {icon_hash} != "
             "transparent grass icon 74f2af82...; image was modified")
    print(f"verify-reborn: version icon {icon_entries[0]} is Ben's "
          "grass block, white background transparent")

    components = [e for e in entries if e.startswith("assets/components/")]
    if components:
        fail(f"assets/components/ still present ({len(components)} entries, "
             f"e.g. {components[0]}); Java runtime not stripped")
    for banned_asset in ("assets/mod_data.txt", "assets/modpack_data.txt"):
        if banned_asset in entry_set:
            fail(f"{banned_asset} still present")
    jre = [e for e in entries if re.search(r"(?i)(^|/)(jre[-_/]|lwjgl)", e)]
    if jre:
        fail(f"JRE/LWJGL entries still present: {jre[:5]}")

    libs = [e for e in entries if e.startswith("lib/") and e.endswith(".so")]
    print("verify-reborn: native libs:")
    for lib in sorted(libs):
        print(f"  {lib}")
    for lib in libs:
        if not lib.startswith("lib/arm64-v8a/"):
            fail(f"non-arm64 native lib present: {lib}")
        name = os.path.basename(lib).lower()
        for banned in BANNED_LIB_SUBSTRINGS:
            if banned in name:
                fail(f"banned Java/renderer native lib present: {lib}")
    print("verify-reborn: no assets/components, JRE, LWJGL, pojavexec, "
          "renderer or non-arm64 libs")

    badging = open(args.badging, encoding="utf-8", errors="replace").read()
    if not re.search(r"^package: name='com\.movtery\.zalithlauncher'", badging, re.M):
        fail("aapt2 badging package is not original com.movtery.zalithlauncher:\n" + badging[:500])
    if "application-label:'Zalith Reborn'" not in badging:
        fail("aapt2 badging application label is not original 'Zalith Reborn':\n" + badging[:500])
    vc = re.search(r"versionCode='(\d+)'", badging)
    if not vc or int(vc.group(1)) <= 142420:
        fail(f"versionCode must exceed original Reborn 142420, got {vc.group(1) if vc else None}")
    print(f"verify-reborn: badging package=com.movtery.zalithlauncher label=Zalith Reborn versionCode={vc.group(1)}")

    xmltree = open(args.xmltree, encoding="utf-8", errors="replace").read()
    if "net.kdt.pojavlaunch.HorizonActivity" not in xmltree:
        fail("HorizonActivity not declared in manifest xmltree")
    if "android.app.lib_name" not in xmltree:
        fail("android.app.lib_name meta-data missing in manifest xmltree")
    if not re.search(r'android\.app\.lib_name.{0,200}"minecraft"', xmltree, re.S):
        fail('android.app.lib_name value is not "minecraft"')
    if "SplashActivity" not in xmltree:
        fail("SplashActivity (menu entry) missing from manifest xmltree")
    if re.search(r"hasCode.*(false|=0x0\b)", xmltree, re.I):
        fail("hasCode=false present; menu dex would not load")
    if re.search(r"authorities.*com\.mojang", xmltree):
        fail("provider authority uses com.mojang; original Reborn authorities must stay")
    print("verify-reborn: HorizonActivity + lib_name=minecraft declared, "
          "SplashActivity kept, hasCode not false")

    size = os.path.getsize(args.apk)
    digest = hashlib.sha256()
    with open(args.apk, "rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            digest.update(chunk)
    print(f"verify-reborn: size {size} bytes")
    print(f"verify-reborn: sha256 {digest.hexdigest()}")
    print("verify-reborn: OK")


if __name__ == "__main__":
    main()
