#!/usr/bin/env python3
"""Plant libminecraft.so (our Horizon desktop port) into the Reborn APK.

Input is an apktool-decoded Zalith Reborn 1.4.4.0-TOWO tree (the exact
file audited 2026-12-30, sha256 29d9a74e...48f8e; fetch-reborn.py pins
it). Every pattern below comes from that audit; if a pattern is not
found exactly as audited, this script fails HARD instead of guessing.
It is idempotent: running it on an already-patched tree verifies and
succeeds without duplicating anything.

What it does, in order:

1. Manifest: package, label, icon/roundIcon, custom permission and
   provider authorities stay ORIGINAL Reborn
   (com.movtery.zalithlauncher / "Zalith Reborn"), so this APK
   replaces installed Zalith Reborn and never updates the separate
   com.mojang Minecraft app. SplashActivity stays MAIN/LAUNCHER, menu
   untouched. A new HorizonActivity (NativeActivity subclass, porting glue:
   original ControlLayout/Touchpad overlay, original fullscreen/
   notch behaviour, visible download progress) is added in process
   :game, launchMode singleTask, sensorLandscape, configChanges
   keyboard|keyboardHidden|navigation|orientation|screenLayout|
   screenSize|smallestScreenSize (= 0xdf0, copied from original
   MainActivity), framework fullscreen theme, meta-data
   android.app.lib_name=minecraft. hasCode stays absent/true (menu
   dex stays). versionCode/versionName from --version-code/--version-name
   (workflow passes a code above original 142420 so Android accepts
   it as an update; signing key differs from the original developer
   key, so first install over stock Reborn needs uninstall first).

2. Resources and smali branding are NOT touched: menu, label, icon
   and every Zalith Reborn string stay original.

3. Smali Tier 1 (audit section 3, recommended seam): the body of
   LauncherActivity.event(LaunchGameEvent) is replaced with a direct
   startActivity(new Intent(this, HorizonActivity.class)). This cuts
   every Java gate in one method (empty account -> login, unselected
   version, renderer plugin, Java Minecraft download, mod check, JRE)
   while the Play button and menu stay byte-identical. Original method
   annotations (EventBus @Subscribe) are preserved. No finish(): the
   menu process (:launcher) stays alive behind the :game process, and
   the engine exits its own process when the game ends, so Play can be
   pressed again into a fresh :game process. Play boots Horizon
   directly: libminecraft.so has no intermediate menu/account/download
   page (removed total 2026-12-31 at Ben's order).

4. Splash Agree/install page bypass (Ben 2026-12-31: no Agree page):
   SplashActivity.onCreate is replaced with super.onCreate + toMain()
   + return. The original onCreate inflated the Agree and Install
   page, checked storage, and waited for the install list; with the
   Java runtime stripped there is nothing to install, so opening the
   app goes straight to the original Reborn menu (LauncherActivity),
   exactly where the original completion callback (toMain) went.

5. Strip the Java runtime (audit section 5): assets/components/**
   (4x JRE + LWJGL + caciocavallo + login agents, 213.3 MiB compressed)
   and assets/mod_data.txt + modpack_data.txt are deleted; all lib/
   except a small arm64 keep-list is deleted (renderer, pojavexec,
   AWT, SDL, LWJGL natives, every non-arm64 ABI). Keep-list, because
   the audit could not prove the menu never loads them at boot:
   libbytehook.so (ByteHook.init is reachable from dex; caller not
   pinned down), libc++_shared.so (its likely dependency),
   libzstd-jni*.so and libjnidispatch.so (generic menu features:
   modpack compression / JNA). Everything else in lib/arm64-v8a goes.
   MainActivity/JavaGUILauncherActivity manifest entries and the
   Pojav dex stay for now (audit: menu still references them).

5b. Boot native-load trap (phone crash 2026-12-30, ZalithReborn-2
   "terus berhenti" on open): PojavApplication.attachBaseContext ->
   LocaleHelper.setLocale -> LauncherPreferences.loadPreferences ->
   JREUtils.parseJavaArguments, and JREUtils.<clinit> loadLibrary()s
   exithook/pojavexec/pojavexec_awt -- all stripped in step 5, so
   class init died with UnsatisfiedLinkError before the splash.
   The clinit loadLibrary calls for stripped libs are removed in
   JREUtils, AWTInputBridge and CallbackBridge (their native methods
   belong to the deleted Java runtime and Play no longer reaches
   them; pure-Java helpers like parseJavaArguments keep working).

5c. Horizon version registration (Ben phone test 2026-12-30: menu
   opened but Version Management was empty, "mana horizonnya?").
   VersionsManager.handleRefreshOperation lists every directory in
   ProfilePathHome.getVersionsHome() and marks it valid when
   <name>/<name>.json exists; getCurrentVersion() falls back to the
   first valid version, and selecting a version saves it through the
   original path. So before that listing, ensure
   versionsHome/"26.4.1"/"26.4.1.json" exists (minimal
   vanilla-shaped version json, id 26.4.1; Ben 2026-12-31: no
   "Horizon" in the name, and the version text beside it shows the
   installed nightly, nightly-2026-12-29-fbf1ec3, patched at the
   two display sites only so MC-version filters keep 26.4.1). An
   old "Horizon 26.4.1" folder from earlier builds is renamed to
   "26.4.1" (contents kept) or, if both exist, its marker json is
   deleted so it leaves the list. Play (Tier 1) runs the embedded
   engine. Written only when missing; failures are swallowed so
   refresh never dies.

5d. Download platform (Ben 2026-12-31): Search Platform keeps
   Modrinth, CurseForge is removed and replaced by Horizon (the
   official horizon-mods registry index, same catalogue as the
   official Horizon launcher), Horizon is the default, and no menu
   is added or changed: mods/native-mods land in Download Mod,
   modpacks in Download Modpack, resource packs in Download
   Resource Pack, shader/shader packs in Download Shader Pack,
   datapacks in Download World (the registry has no world kind).
   Installs download the reviewed file (SHA-256 checked) into the
   engine user folders hmods/resourcepacks/shaderpacks/
   world-downloads. The Platform enum constant keeps its internal
   CURSEFORGE name (dex references stay valid); its display name
   and helper become Horizon/HorizonHelper (porting glue).

5e. Java remnants Ben ordered gone (2026-12-31): the Install new
   version entry (RELEASE/SNAPSHOT/BETA/ALPHA Java version list)
   and the Execute .jar file menu item are set visibility=gone in
   their original layouts (binding fields stay, so no crash; the
   items no longer appear).

5f. Version grass-block icon (Ben 2026-12-31): res/drawable/
   ic_minecraft is Ben's own grass-block image with the white
   background made transparent (he complained the white was still
   there 2026-12-31 14:02; grass pixels unchanged, version-icon.png
   beside this script, SHA-256 pinned before and after the copy).

6. Plant the engine: lib/arm64-v8a/libminecraft.so (verified ELF64
   little-endian AArch64) and assets/horizon-facts-26.4.1.zip (the
   engine reads its facts archive from the host APK's assets).

Folder note: the engine's user folder is hardcoded in lib.rs to
/storage/emulated/0/games/com.movtery.zalithlauncher (MANAGE_EXTERNAL_STORAGE is
already declared by Reborn; the grant is manual in Android Settings).
The Reborn menu's own home folder (ZalithReborn under app storage) is
NOT moved by this patch; menu and engine do not share a folder yet.
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import sys
import xml.etree.ElementTree as ET

PACKAGE = "com.movtery.zalithlauncher"  # original Reborn package, kept
OLD_PACKAGE = PACKAGE
NEW_PACKAGE = PACKAGE
ANDROID_NS = "http://schemas.android.com/apk/res/android"
CONFIG_CHANGES_0XDF0 = (
    "keyboard|keyboardHidden|navigation|orientation|"
    "screenLayout|screenSize|smallestScreenSize"
)
# arm64 libs kept for menu boot safety; everything else in lib/ goes.
KEEP_LIBS = {"libbytehook.so", "libc++_shared.so", "libjnidispatch.so"}
KEEP_LIB_PREFIXES = ("libzstd-jni",)
AUTHORITY_SUFFIXES = (
    ".provider",
    ".fx.provider",
    ".androidx-startup",
    ".storage_provider",
    ".DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION",
)

report = {"warnings": [], "counts": {}}


def fail(msg):
    print(f"patch-reborn: FAIL: {msg}", file=sys.stderr)
    sys.exit(1)


def warn(msg):
    report["warnings"].append(msg)
    print(f"patch-reborn: WARNING: {msg}")


def count(key, n=1):
    report["counts"][key] = report["counts"].get(key, 0) + n


def a(name):
    return f"{{{ANDROID_NS}}}{name}"


# ---------------------------------------------------------------- manifest
def patch_manifest(decoded, version_code, version_name):
    path = os.path.join(decoded, "AndroidManifest.xml")
    if not os.path.isfile(path):
        fail(f"decoded manifest missing: {path}")
    text = open(path, encoding="utf-8").read()
    # Register every namespace prefix the file declares so ElementTree
    # writes android:/app:/tools: back instead of ns0:/ns1:.
    for prefix, uri in re.findall(r'xmlns:([\w-]+)="([^"]+)"', text):
        ET.register_namespace(prefix, uri)
    ET.register_namespace("android", ANDROID_NS)
    try:
        tree = ET.parse(path)
    except ET.ParseError as exc:
        fail(f"cannot parse decoded AndroidManifest.xml: {exc}")
    root = tree.getroot()
    if root.tag != "manifest":
        fail(f"manifest root is <{root.tag}>, expected <manifest>")

    package = root.get("package")
    if package != PACKAGE:
        fail(f"manifest package is {package!r}, expected original {PACKAGE!r} (audited file)")
    # Package stays original so this APK replaces installed Zalith Reborn,
    # never the separate com.mojang Minecraft app.
    root.set(a("versionCode"), str(version_code))
    root.set(a("versionName"), version_name)
    count("manifest_package_kept_original")

    # Custom permission + provider authorities stay original too:
    # they already carry the original package prefix.
    renamed = 0
    for elem in root.iter():
        attrs = []
        if elem.tag in ("permission", "uses-permission", "uses-permission-sdk-23"):
            attrs.append("name")
        if elem.tag == "provider":
            attrs.append("authorities")
        for attr in attrs:
            value = elem.get(a(attr))
            if value and value.startswith("com.mojang."):
                fail(f"manifest {elem.tag} {attr}={value!r} uses com.mojang; "
                     "original Reborn authorities must stay")
    count("manifest_authority_permission_renames", 0)

    app = root.find("application")
    if app is None:
        fail("manifest has no <application>")
    label = app.get(a("label"))
    if label != "Zalith Reborn":
        fail(f"application label is {label!r}, expected original 'Zalith Reborn'")
    # Label, icon and roundIcon stay exactly as the original Reborn APK.
    if not app.get(a("icon")) or not app.get(a("roundIcon")):
        fail("application icon/roundIcon missing; original Reborn icon must stay")
    if app.get(a("hasCode")) == "false":
        fail("application hasCode=false would kill the menu dex; refusing")
    if app.get(a("extractNativeLibs")) not in (None, "true"):
        warn(f"extractNativeLibs={app.get(a('extractNativeLibs'))!r}, expected true (audit)")
    app_name = app.get(a("name"))
    if app_name != "net.kdt.pojavlaunch.PojavApplication":
        warn(f"application android:name is {app_name!r}, audit said PojavApplication; left as-is")

    # Menu entry must survive exactly: SplashActivity MAIN/LAUNCHER and
    # LauncherActivity host. Fail hard if the audited shape is absent.
    activities = {}
    for act in app.findall("activity") + app.findall("activity-alias"):
        activities.setdefault(act.get(a("name")), []).append(act)
    splash = activities.get("com.movtery.zalithlauncher.ui.activity.SplashActivity")
    if not splash:
        fail("SplashActivity not declared; menu entry point missing")
    splash_text = ET.tostring(splash[0], encoding="unicode")
    if "android.intent.action.MAIN" not in splash_text or \
            "android.intent.category.LAUNCHER" not in splash_text:
        fail("SplashActivity lost its MAIN/LAUNCHER intent-filter")
    if "net.kdt.pojavlaunch.LauncherActivity" not in activities:
        fail("LauncherActivity (menu host) not declared")

    native = activities.get("net.kdt.pojavlaunch.HorizonActivity", [])
    if len(native) > 1:
        fail(f"{len(native)} HorizonActivity declarations; expected at most one")
    if native:
        act = native[0]
        print("patch-reborn: HorizonActivity already declared (idempotent re-run)")
    else:
        act = ET.SubElement(app, "activity")
        count("native_activity_added")
    act.set(a("name"), "net.kdt.pojavlaunch.HorizonActivity")
    act.set(a("label"), "Zalith Reborn")
    act.set(a("process"), ":game")
    act.set(a("exported"), "false")
    act.set(a("launchMode"), "singleTask")
    act.set(a("screenOrientation"), "sensorLandscape")
    act.set(a("configChanges"), CONFIG_CHANGES_0XDF0)
    act.set(a("windowSoftInputMode"), "adjustResize")
    act.set(a("theme"), "@style/AppTheme")
    meta = None
    for child in act.findall("meta-data"):
        if child.get(a("name")) == "android.app.lib_name":
            meta = child
    if meta is None:
        meta = ET.SubElement(act, "meta-data")
    meta.set(a("name"), "android.app.lib_name")
    meta.set(a("value"), "minecraft")

    tree.write(path, encoding="utf-8", xml_declaration=True)
    print(f"patch-reborn: manifest package={PACKAGE} label=Zalith Reborn (original) "
          f"versionCode={version_code} versionName={version_name} "
          f"authority/permission renames={renamed}")

    # apktool.yml: keep package/version in sync if present.
    yml = os.path.join(decoded, "apktool.yml")
    if os.path.isfile(yml):
        ytext = open(yml, encoding="utf-8").read()
        ytext = re.sub(r"(versionCode:\s*)'?\d+'?", rf"\g<1>'{version_code}'", ytext)
        ytext = re.sub(r"(versionName:\s*).+", rf"\g<1>{version_name}", ytext)
        open(yml, "w", encoding="utf-8").write(ytext)
        print("patch-reborn: apktool.yml version synced, package original")


# ---------------------------------------------------------------- smali
def find_smali(decoded, relpath):
    hits = []
    for entry in sorted(os.listdir(decoded)):
        if entry.startswith("smali"):
            candidate = os.path.join(decoded, entry, relpath)
            if os.path.isfile(candidate):
                hits.append(candidate)
    if len(hits) != 1:
        fail(f"expected exactly one smali file for {relpath}, found {len(hits)}: {hits}")
    return hits[0]


def glue_smali_root(decoded):
    """Dex root for NEW glue classes: the sparsest one.

    Run #13 Plant failed 'Unsigned short value out of range: 65563':
    the primary dex already holds 65531 method refs (limit 65535),
    so HorizonHelper beside AbstractPlatformHelper overflowed it.
    classes2 is nearly as full (65407); classes3 holds only 2760.
    New classes therefore go to the root with fewest smali files,
    never beside their anchor class.
    """
    roots = []
    for entry in sorted(os.listdir(decoded)):
        path = os.path.join(decoded, entry)
        if entry.startswith("smali") and os.path.isdir(path):
            n = sum(1 for _, _, files in os.walk(path)
                    for f in files if f.endswith(".smali"))
            roots.append((n, entry))
    if not roots:
        fail("no smali root in decoded tree")
    roots.sort()
    print(f"patch-reborn: glue dex root {roots[0][1]} "
          f"({roots[0][0]} classes; all roots {roots})")
    return os.path.join(decoded, roots[0][1])


def write_glue_class(decoded, relpath, content):
    """Write a new glue class into the sparsest dex root, removing
    any stale copy another root may hold from an earlier patch run
    (duplicate class definitions fail the rebuild)."""
    dest = os.path.join(glue_smali_root(decoded), relpath)
    for entry in sorted(os.listdir(decoded)):
        if entry.startswith("smali"):
            stale = os.path.join(decoded, entry, relpath)
            if stale != dest and os.path.isfile(stale):
                os.remove(stale)
                print(f"patch-reborn: removed stale glue copy {stale}")
    os.makedirs(os.path.dirname(dest), exist_ok=True)
    with open(dest, "w", encoding="utf-8") as fh:
        fh.write(content.strip() + "\n")
    return dest


def split_methods(text):
    """Yield (start, end, header_line, body_lines) for each .method block."""
    lines = text.splitlines(keepends=True)
    i = 0
    while i < len(lines):
        if lines[i].startswith(".method "):
            j = i + 1
            while j < len(lines) and not lines[j].startswith(".end method"):
                j += 1
            if j >= len(lines):
                fail("unterminated .method block in smali")
            yield i, j, lines[i].rstrip("\n"), lines[i + 1:j]
            i = j + 1
        else:
            i += 1


def annotation_blocks(body_lines):
    blocks, i = [], 0
    while i < len(body_lines):
        if body_lines[i].lstrip().startswith(".annotation"):
            j = i
            while j < len(body_lines) and ".end annotation" not in body_lines[j]:
                j += 1
            blocks.extend(body_lines[i:j + 1])
            i = j + 1
        else:
            i += 1
    return blocks


def replace_method(path, header_re, markers, new_body, what):
    """Replace one method body; fail hard unless the audited shape matches.

    markers: substrings at least one of which must appear in the original
    body (proof this is the audited method, not a namesake). If the body
    already contains our marker comment, it is an idempotent re-run.
    """
    text = open(path, encoding="utf-8").read()
    lines = text.splitlines(keepends=True)
    matches = []
    for start, end, header, body in split_methods(text):
        if re.match(header_re, header):
            matches.append((start, end, header, body))
    if len(matches) != 1:
        fail(f"{what}: expected exactly one method matching {header_re!r} "
             f"in {path}, found {len(matches)}")
    start, end, header, body = matches[0]
    body_text = "".join(body)
    if "reborn-direct" in body_text:
        print(f"patch-reborn: {what} already patched (idempotent re-run)")
        return header
    if markers and not any(m in body_text for m in markers):
        fail(f"{what}: method {header!r} body contains none of the audited "
             f"markers {markers}; refusing to patch a different build")
    kept = annotation_blocks(body)
    replacement = [header + "\n"] + new_body(kept, body_text) + [".end method\n"]
    lines[start:end + 1] = replacement
    open(path, "w", encoding="utf-8").write("".join(lines))
    print(f"patch-reborn: {what} patched: {header}")
    count(what.replace(" ", "_"))
    return header


def patch_tier1(decoded):
    path = find_smali(decoded, "net/kdt/pojavlaunch/LauncherActivity.smali")

    def body(annotations, _original):
        return [
            "    .locals 2\n",
            *annotations,
            "    # reborn-direct Tier 1: Play -> NativeActivity directly,\n",
            "    # all Java gates (account/version/renderer/download/JRE) cut.\n",
            "    new-instance v0, Landroid/content/Intent;\n",
            "    const-class v1, Lnet/kdt/pojavlaunch/HorizonActivity;\n",
            "    invoke-direct {v0, p0, v1}, "
            "Landroid/content/Intent;-><init>(Landroid/content/Context;Ljava/lang/Class;)V\n",
            "    invoke-virtual {p0, v0}, "
            "Landroid/app/Activity;->startActivity(Landroid/content/Intent;)V\n",
            "    return-void\n",
        ]

    replace_method(
        path,
        r"\.method .* event\(L[^;]*LaunchGameEvent;\)V$",
        # Audited gates inside event(): at least one must be present.
        ["getCurrentVersion", "getAllAccounts", "launchGame",
         "SwapToLoginEvent", "hasProcesses"],
        body,
        "tier1 LauncherActivity.event",
    )


def patch_splash(decoded):
    # Bypass the Agree and Install splash page total: onCreate goes
    # straight to toMain() (the original completion destination,
    # LauncherActivity menu). Audited onCreate markers: initItems,
    # setupViews, handleInitialStoragePermissionCheck. toMain must
    # exist in the same class (private final toMain()V).
    path = find_smali(
        decoded, "com/movtery/zalithlauncher/ui/activity/SplashActivity.smali")
    text = open(path, encoding="utf-8").read()
    if ".method private final toMain()V" not in text:
        fail("splash toMain()V not found; refusing to bypass a different build")

    def body(annotations, _original):
        return [
            "    .locals 0\n", *annotations,
            "    # reborn-direct splash-bypass: no Agree/install page,\n",
            "    # straight to the original Reborn menu.\n",
            "    invoke-super {p0, p1}, "
            "Lcom/movtery/zalithlauncher/ui/activity/BaseActivity;"
            "->onCreate(Landroid/os/Bundle;)V\n",
            "    invoke-direct {p0}, "
            "Lcom/movtery/zalithlauncher/ui/activity/SplashActivity;"
            "->toMain()V\n",
            "    return-void\n",
        ]

    replace_method(
        path,
        r"\.method protected onCreate\(Landroid/os/Bundle;\)V$",
        ["initItems", "setupViews", "handleInitialStoragePermissionCheck"],
        body,
        "splash SplashActivity.onCreate bypass",
    )


# ------------------------------------------------- boot native-load trap
# Classes whose <clinit> loadLibrary()s a stripped Java-runtime lib.
# JREUtils is touched at boot (attachBaseContext -> LocaleHelper ->
# LauncherPreferences.loadPreferences -> parseJavaArguments), so its
# clinit killed ZalithReborn-2 on open. The other two are the same
# trap one menu tap later. Remove only the loadLibrary call pairs;
# the rest of each clinit (buffers/fields) stays byte-identical.
BOOT_LOAD_CLASSES = (
    ("net/kdt/pojavlaunch/utils/JREUtils.smali",
     ("exithook", "pojavexec", "pojavexec_awt")),
    ("net/kdt/pojavlaunch/AWTInputBridge.smali", ("pojavexec_awt",)),
    ("org/lwjgl/glfw/CallbackBridge.smali", ("pojavexec",)),
)


def patch_boot_native_loads(decoded):
    for relpath, libs in BOOT_LOAD_CLASSES:
        path = find_smali(decoded, relpath)
        text = open(path, encoding="utf-8").read()
        if "reborn-direct boot-load" in text:
            print(f"patch-reborn: {relpath} boot loads already removed")
            continue
        for lib in libs:
            pattern = re.compile(
                r"[ \t]*const-string (v\d+), \"" + re.escape(lib) + r"\"\n"
                r"(?:[ \t]*\n|[ \t]*\.line \d+\n)*"
                r"[ \t]*invoke-static \{\1\}, "
                r"Ljava/lang/System;->loadLibrary\(Ljava/lang/String;\)V\n")
            text, n = pattern.subn(
                f"    # reborn-direct boot-load: loadLibrary(\"{lib}\") "
                "removed, lib stripped with the Java runtime\n", text)
            if n != 1:
                fail(f"{relpath}: expected exactly one clinit "
                     f"loadLibrary(\"{lib}\") pair, found {n}")
            count("boot_load_removed")
        open(path, "w", encoding="utf-8").write(text)
        print(f"patch-reborn: {relpath} stripped-lib loads removed: "
              f"{', '.join(libs)}")


# ------------------------------------------------- Horizon version entry
# Ben 2026-12-31: name is just "26.4.1" (no "Horizon"), and the
# version text beside it is the installed nightly. The json id stays
# 26.4.1 so Download MC-version filters keep working; the nightly
# text is patched only at the two display sites below.
HORIZON_VERSION_NAME = "26.4.1"
OLD_HORIZON_VERSION_NAME = "Horizon 26.4.1"  # migration only
NIGHTLY_DISPLAY = "nightly-2026-12-29-fbf1ec3"
HORIZON_VERSION_JSON = (
    '{"id":"26.4.1","type":"release",'
    '"mainClass":"net.minecraft.client.main.Main",'
    '"assetIndex":{"id":"26.4.1"},"libraries":[],'
    '"arguments":{"game":[],"jvm":[]}}'
)


def patch_horizon_version(decoded):
    path = find_smali(
        decoded,
        "com/movtery/zalithlauncher/feature/version/VersionsManager.smali")
    text = open(path, encoding="utf-8").read()
    if "reborn-direct horizon-version" in text:
        print("patch-reborn: Horizon version registration already patched")
        return
    anchor = (
        "    invoke-virtual {v1}, Ljava/util/concurrent/"
        "CopyOnWriteArrayList;->clear()V\n\n    .line 89\n"
        "    sget-object v1, Lcom/movtery/zalithlauncher/feature/"
        "customprofilepath/ProfilePathHome;->Companion:Lcom/movtery/"
        "zalithlauncher/feature/customprofilepath/"
        "ProfilePathHome$Companion;\n\n"
        "    invoke-virtual {v1}, Lcom/movtery/zalithlauncher/feature/"
        "customprofilepath/ProfilePathHome$Companion;->getVersionsHome()"
        "Ljava/lang/String;\n\n    move-result-object v1\n")
    if text.count(anchor) != 1:
        fail(f"VersionsManager: getVersionsHome anchor found "
             f"{text.count(anchor)} times, expected exactly 1 in "
             "handleRefreshOperation")
    # Registers at the anchor: v0=0, v1=versionsHome, p1=force flag.
    # v3..v7 are free here (reused by the listing loop afterwards).
    # Smali const-string needs a double-quoted literal; json.dumps
    # produces exactly that, with the JSON's own quotes backslash-escaped.
    horizon_version_json_literal = json.dumps(HORIZON_VERSION_JSON)
    inject = anchor + f"""
    # reborn-direct horizon-version: register the embedded Horizon
    # nightly as installed version "26.4.1" before the original
    # listing; migrate the old "Horizon 26.4.1" folder if present.
    :reborn_direct_horizon_try_start
    new-instance v3, Ljava/io/File;
    const-string v4, "{HORIZON_VERSION_NAME}"
    invoke-direct {{v3, v1, v4}}, Ljava/io/File;-><init>(Ljava/lang/String;Ljava/lang/String;)V
    new-instance v4, Ljava/io/File;
    const-string v5, "{OLD_HORIZON_VERSION_NAME}"
    invoke-direct {{v4, v1, v5}}, Ljava/io/File;-><init>(Ljava/lang/String;Ljava/lang/String;)V
    invoke-virtual {{v4}}, Ljava/io/File;->exists()Z
    move-result v5
    if-eqz v5, :reborn_direct_horizon_mkdir
    invoke-virtual {{v3}}, Ljava/io/File;->exists()Z
    move-result v5
    if-nez v5, :reborn_direct_horizon_old_marker
    invoke-virtual {{v4, v3}}, Ljava/io/File;->renameTo(Ljava/io/File;)Z
    goto :reborn_direct_horizon_mkdir
    :reborn_direct_horizon_old_marker
    new-instance v5, Ljava/io/File;
    const-string v6, "{OLD_HORIZON_VERSION_NAME}.json"
    invoke-direct {{v5, v4, v6}}, Ljava/io/File;-><init>(Ljava/io/File;Ljava/lang/String;)V
    invoke-virtual {{v5}}, Ljava/io/File;->delete()Z
    :reborn_direct_horizon_mkdir
    invoke-virtual {{v3}}, Ljava/io/File;->mkdirs()Z
    new-instance v5, Ljava/io/File;
    const-string v6, "{OLD_HORIZON_VERSION_NAME}.json"
    invoke-direct {{v5, v3, v6}}, Ljava/io/File;-><init>(Ljava/io/File;Ljava/lang/String;)V
    invoke-virtual {{v5}}, Ljava/io/File;->delete()Z
    new-instance v4, Ljava/io/File;
    const-string v5, "{HORIZON_VERSION_NAME}.json"
    invoke-direct {{v4, v3, v5}}, Ljava/io/File;-><init>(Ljava/io/File;Ljava/lang/String;)V
    invoke-virtual {{v4}}, Ljava/io/File;->exists()Z
    move-result v5
    if-nez v5, :reborn_direct_horizon_done
    new-instance v5, Ljava/io/FileWriter;
    invoke-direct {{v5, v4}}, Ljava/io/FileWriter;-><init>(Ljava/io/File;)V
    const-string v6, {horizon_version_json_literal}
    invoke-virtual {{v5, v6}}, Ljava/io/FileWriter;->write(Ljava/lang/String;)V
    invoke-virtual {{v5}}, Ljava/io/FileWriter;->close()V
    :reborn_direct_horizon_try_end
    .catch Ljava/lang/Exception; {{:reborn_direct_horizon_try_start .. :reborn_direct_horizon_try_end}} :reborn_direct_horizon_catch
    goto :reborn_direct_horizon_done
    :reborn_direct_horizon_catch
    move-exception v3
    :reborn_direct_horizon_done
"""
    open(path, "w", encoding="utf-8").write(text.replace(anchor, inject, 1))
    print(f"patch-reborn: Horizon version registration patched "
          f"({HORIZON_VERSION_NAME}, nightly display {NIGHTLY_DISPLAY})")
    count("horizon_version_registration")

    # Nightly text beside the name: Version Management row
    # (VersionAdapter$ViewHolder, minecraftVersion info chip) and
    # home panel second line (MainMenuFragment, getInfoString).
    # Display only; the stored minecraftVersion stays 26.4.1.
    adapter = find_smali(
        decoded,
        "com/movtery/zalithlauncher/ui/subassembly/version/"
        "VersionAdapter$ViewHolder.smali")
    atext = open(adapter, encoding="utf-8").read()
    if "reborn-direct nightly-display" not in atext:
        a_anchor = (
            "    invoke-virtual {v3}, Lcom/movtery/zalithlauncher/feature/"
            "version/VersionInfo;->getMinecraftVersion()Ljava/lang/String;\n\n"
            "    move-result-object v8\n")
        if atext.count(a_anchor) != 1:
            fail(f"VersionAdapter$ViewHolder: getMinecraftVersion anchor "
                 f"found {atext.count(a_anchor)} times, expected 1")
        a_inject = a_anchor + f"""
    # reborn-direct nightly-display: show the installed nightly
    const-string v9, "26.4.1"
    invoke-virtual {{v9, v8}}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v9
    if-eqz v9, :reborn_direct_nightly_done
    const-string v8, "{NIGHTLY_DISPLAY}"
    :reborn_direct_nightly_done
"""
        open(adapter, "w", encoding="utf-8").write(
            atext.replace(a_anchor, a_inject, 1))
        print("patch-reborn: Version Management nightly display patched")
        count("nightly_display_adapter")

    menu = find_smali(
        decoded, "net/kdt/pojavlaunch/fragments/MainMenuFragment.smali")
    mtext = open(menu, encoding="utf-8").read()
    if "reborn-direct nightly-display" not in mtext:
        m_anchor = (
            "    invoke-virtual {v2}, Lcom/movtery/zalithlauncher/feature/"
            "version/VersionInfo;->getInfoString()Ljava/lang/String;\n\n"
            "    move-result-object v2\n")
        if mtext.count(m_anchor) != 1:
            fail(f"MainMenuFragment: getInfoString anchor found "
                 f"{mtext.count(m_anchor)} times, expected 1")
        m_inject = m_anchor + f"""
    # reborn-direct nightly-display: show the installed nightly
    const-string v3, "26.4.1"
    invoke-virtual {{v3, v2}}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v3
    if-eqz v3, :reborn_direct_nightly_done
    const-string v2, "{NIGHTLY_DISPLAY}"
    :reborn_direct_nightly_done
    const/4 v3, 0x0
"""
        open(menu, "w", encoding="utf-8").write(
            mtext.replace(m_anchor, m_inject, 1))
        print("patch-reborn: home panel nightly display patched")
        count("nightly_display_menu")



# ------------------------------------------------- Horizon download platform
# Ben 2026-12-31: Modrinth stays, CurseForge removed, Horizon (the
# official horizon-mods registry, same catalogue as the official
# Horizon launcher) is the default Search Platform. No menu added
# or changed: each kind lands in its original Download tab.
HORIZON_HELPER_SMALI = r'''
.class public Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;
.super Lcom/movtery/zalithlauncher/feature/download/platform/AbstractPlatformHelper;
.source "HorizonHelper.java"

# Porting glue (Ben 2026-12-31): the official Horizon catalogue
# (horizon-mods registry index, same as the official Horizon
# launcher) behind Reborn's original Download menus. No menu is
# added or changed; kinds land in their original tabs.
# Register note: .locals is sized to the v-registers actually
# used so p-registers stay <= v15 for invoke-* (non-range).

.field private static cachedIndex:Lorg/json/JSONObject;

.method public constructor <init>()V
    .locals 2
    new-instance v0, Lnet/kdt/pojavlaunch/modloaders/modpacks/api/ApiHandler;
    const-string v1, "https://horizon-rust.github.io/horizon-mods/"
    invoke-direct {v0, v1}, Lnet/kdt/pojavlaunch/modloaders/modpacks/api/ApiHandler;-><init>(Ljava/lang/String;)V
    invoke-direct {p0, v0}, Lcom/movtery/zalithlauncher/feature/download/platform/AbstractPlatformHelper;-><init>(Lnet/kdt/pojavlaunch/modloaders/modpacks/api/ApiHandler;)V
    return-void
.end method

.method public copy()Lcom/movtery/zalithlauncher/feature/download/platform/AbstractPlatformHelper;
    .locals 1
    new-instance v0, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;
    invoke-direct {v0}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;-><init>()V
    return-object v0
.end method

.method public getWebUrl(Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;)Ljava/lang/String;
    .locals 2
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v1, "https://playhorizon.dev/mods/"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {p1}, Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;->getSlug()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method private static fetchIndex()Lorg/json/JSONObject;
    .locals 6
    sget-object v0, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->cachedIndex:Lorg/json/JSONObject;
    if-eqz v0, :cond_fetch
    return-object v0
    :cond_fetch
    :try_start
    new-instance v0, Ljava/net/URL;
    const-string v1, "https://horizon-rust.github.io/horizon-mods/index.json"
    invoke-direct {v0, v1}, Ljava/net/URL;-><init>(Ljava/lang/String;)V
    invoke-virtual {v0}, Ljava/net/URL;->openConnection()Ljava/net/URLConnection;
    move-result-object v0
    check-cast v0, Ljava/net/HttpURLConnection;
    const/16 v1, 0x3a98
    invoke-virtual {v0, v1}, Ljava/net/HttpURLConnection;->setConnectTimeout(I)V
    const v1, 0x7530
    invoke-virtual {v0, v1}, Ljava/net/HttpURLConnection;->setReadTimeout(I)V
    invoke-virtual {v0}, Ljava/net/HttpURLConnection;->getInputStream()Ljava/io/InputStream;
    move-result-object v0
    new-instance v1, Ljava/io/ByteArrayOutputStream;
    invoke-direct {v1}, Ljava/io/ByteArrayOutputStream;-><init>()V
    const/16 v2, 0x2000
    new-array v2, v2, [B
    :goto_read
    invoke-virtual {v0, v2}, Ljava/io/InputStream;->read([B)I
    move-result v3
    if-lez v3, :cond_done
    const/4 v4, 0x0
    invoke-virtual {v1, v2, v4, v3}, Ljava/io/ByteArrayOutputStream;->write([BII)V
    goto :goto_read
    :cond_done
    invoke-virtual {v0}, Ljava/io/InputStream;->close()V
    const-string v0, "UTF-8"
    invoke-virtual {v1, v0}, Ljava/io/ByteArrayOutputStream;->toString(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    new-instance v1, Lorg/json/JSONObject;
    invoke-direct {v1, v0}, Lorg/json/JSONObject;-><init>(Ljava/lang/String;)V
    sput-object v1, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->cachedIndex:Lorg/json/JSONObject;
    return-object v1
    :try_end
    .catch Ljava/lang/Exception; {:try_start .. :try_end} :catch_all
    :catch_all
    move-exception v0
    const/4 v0, 0x0
    return-object v0
.end method

.method private static projects()Lorg/json/JSONArray;
    .locals 2
    invoke-static {}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->fetchIndex()Lorg/json/JSONObject;
    move-result-object v0
    if-eqz v0, :cond_empty
    const-string v1, "projects"
    invoke-virtual {v0, v1}, Lorg/json/JSONObject;->optJSONArray(Ljava/lang/String;)Lorg/json/JSONArray;
    move-result-object v0
    if-eqz v0, :cond_empty
    return-object v0
    :cond_empty
    new-instance v0, Lorg/json/JSONArray;
    invoke-direct {v0}, Lorg/json/JSONArray;-><init>()V
    return-object v0
.end method

.method private static findProject(Ljava/lang/String;)Lorg/json/JSONObject;
    .locals 4
    invoke-static {}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->projects()Lorg/json/JSONArray;
    move-result-object v0
    const/4 v1, 0x0
    :goto_loop
    invoke-virtual {v0}, Lorg/json/JSONArray;->length()I
    move-result v2
    if-ge v1, v2, :cond_none
    invoke-virtual {v0, v1}, Lorg/json/JSONArray;->optJSONObject(I)Lorg/json/JSONObject;
    move-result-object v2
    if-eqz v2, :cond_next
    const-string v3, "id"
    invoke-virtual {v2, v3}, Lorg/json/JSONObject;->optString(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v3
    invoke-virtual {v3, p0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v3
    if-eqz v3, :cond_next
    return-object v2
    :cond_next
    add-int/lit8 v1, v1, 0x1
    goto :goto_loop
    :cond_none
    const/4 v0, 0x0
    return-object v0
.end method

.method private static parseDate(Ljava/lang/String;)Ljava/util/Date;
    .locals 3
    if-eqz p0, :cond_zero
    invoke-virtual {p0}, Ljava/lang/String;->isEmpty()Z
    move-result v0
    if-eqz v0, :cond_parse
    :cond_zero
    new-instance v0, Ljava/util/Date;
    const-wide/16 v1, 0x0
    invoke-direct {v0, v1, v2}, Ljava/util/Date;-><init>(J)V
    return-object v0
    :cond_parse
    :try_start
    new-instance v0, Ljava/text/SimpleDateFormat;
    const-string v1, "yyyy-MM-dd"
    invoke-direct {v0, v1}, Ljava/text/SimpleDateFormat;-><init>(Ljava/lang/String;)V
    invoke-virtual {v0, p0}, Ljava/text/SimpleDateFormat;->parse(Ljava/lang/String;)Ljava/util/Date;
    move-result-object v0
    return-object v0
    :try_end
    .catch Ljava/lang/Exception; {:try_start .. :try_end} :catch_all
    :catch_all
    move-exception v0
    new-instance v0, Ljava/util/Date;
    const-wide/16 v1, 0x0
    invoke-direct {v0, v1, v2}, Ljava/util/Date;-><init>(J)V
    return-object v0
.end method

.method private static kindMatches(Ljava/lang/String;Lcom/movtery/zalithlauncher/feature/download/enums/Classify;)Z
    .locals 3
    invoke-virtual {p1}, Lcom/movtery/zalithlauncher/feature/download/enums/Classify;->name()Ljava/lang/String;
    move-result-object v0
    const-string v1, "ALL"
    invoke-virtual {v1, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v1
    if-eqz v1, :cond_mod
    const/4 v0, 0x1
    return v0
    :cond_mod
    const-string v1, "MOD"
    invoke-virtual {v1, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v1
    if-eqz v1, :cond_modpack
    const-string v1, "mod"
    invoke-virtual {v1, p0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v1
    if-nez v1, :cond_yes
    const-string v1, "native-mod"
    invoke-virtual {v1, p0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v1
    return v1
    :cond_modpack
    const-string v1, "MODPACK"
    invoke-virtual {v1, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v1
    if-eqz v1, :cond_resource
    const-string v1, "modpack"
    invoke-virtual {v1, p0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v1
    return v1
    :cond_resource
    const-string v1, "RESOURCE_PACK"
    invoke-virtual {v1, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v1
    if-eqz v1, :cond_shader
    const-string v1, "resourcepack"
    invoke-virtual {v1, p0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v1
    return v1
    :cond_shader
    const-string v1, "SHADER_PACK"
    invoke-virtual {v1, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v1
    if-eqz v1, :cond_world
    const-string v1, "shader"
    invoke-virtual {v1, p0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v1
    if-nez v1, :cond_yes
    const-string v1, "shaderpack"
    invoke-virtual {v1, p0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v1
    return v1
    :cond_world
    const-string v1, "WORLD"
    invoke-virtual {v1, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v1
    if-eqz v1, :cond_no
    const-string v1, "datapack"
    invoke-virtual {v1, p0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v1
    if-nez v1, :cond_yes
    const-string v1, "world"
    invoke-virtual {v1, p0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v1
    return v1
    :cond_yes
    const/4 v0, 0x1
    return v0
    :cond_no
    const/4 v0, 0x0
    return v0
.end method

.method private static buildInfo(Lorg/json/JSONObject;Lcom/movtery/zalithlauncher/feature/download/enums/Classify;)Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;
    .locals 13
    new-instance v0, Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;
    move-object v1, p1
    sget-object v2, Lcom/movtery/zalithlauncher/feature/download/enums/Platform;->CURSEFORGE:Lcom/movtery/zalithlauncher/feature/download/enums/Platform;
    const-string v3, "id"
    invoke-virtual {p0, v3}, Lorg/json/JSONObject;->optString(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v3
    move-object v4, v3
    const-string v5, "authors"
    invoke-virtual {p0, v5}, Lorg/json/JSONObject;->optJSONArray(Ljava/lang/String;)Lorg/json/JSONArray;
    move-result-object v5
    if-nez v5, :cond_authors
    const/4 v5, 0x0
    new-array v5, v5, [Ljava/lang/String;
    goto :goto_authors_done
    :cond_authors
    invoke-virtual {v5}, Lorg/json/JSONArray;->length()I
    move-result v6
    new-array v6, v6, [Ljava/lang/String;
    const/4 v7, 0x0
    :goto_author_loop
    invoke-virtual {v5}, Lorg/json/JSONArray;->length()I
    move-result v8
    if-ge v7, v8, :cond_authors_done
    invoke-virtual {v5, v7}, Lorg/json/JSONArray;->optString(I)Ljava/lang/String;
    move-result-object v8
    aput-object v8, v6, v7
    add-int/lit8 v7, v7, 0x1
    goto :goto_author_loop
    :cond_authors_done
    move-object v5, v6
    :goto_authors_done
    const-string v6, "name"
    invoke-virtual {p0, v6, v3}, Lorg/json/JSONObject;->optString(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    move-result-object v6
    const-string v7, "summary"
    invoke-virtual {p0, v7}, Lorg/json/JSONObject;->optString(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v7
    const-string v8, "downloads"
    invoke-virtual {p0, v8}, Lorg/json/JSONObject;->optLong(Ljava/lang/String;)J
    move-result-wide v8
    const-string v10, "versions"
    invoke-virtual {p0, v10}, Lorg/json/JSONObject;->optJSONArray(Ljava/lang/String;)Lorg/json/JSONArray;
    move-result-object v10
    const-string v11, ""
    if-eqz v10, :cond_date
    invoke-virtual {v10}, Lorg/json/JSONArray;->length()I
    move-result v12
    if-lez v12, :cond_date
    const/4 v12, 0x0
    invoke-virtual {v10, v12}, Lorg/json/JSONArray;->optJSONObject(I)Lorg/json/JSONObject;
    move-result-object v10
    if-eqz v10, :cond_date
    const-string v11, "published"
    invoke-virtual {v10, v11}, Lorg/json/JSONObject;->optString(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v11
    :cond_date
    invoke-static {v11}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->parseDate(Ljava/lang/String;)Ljava/util/Date;
    move-result-object v10
    const-string v11, "icon"
    invoke-virtual {p0, v11}, Lorg/json/JSONObject;->optString(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v11
    new-instance v12, Ljava/util/ArrayList;
    invoke-direct {v12}, Ljava/util/ArrayList;-><init>()V
    invoke-direct/range {v0 .. v12}, Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;-><init>(Lcom/movtery/zalithlauncher/feature/download/enums/Classify;Lcom/movtery/zalithlauncher/feature/download/enums/Platform;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;JLjava/util/Date;Ljava/lang/String;Ljava/util/List;)V
    return-object v0
.end method

.method private searchClassify(Lcom/movtery/zalithlauncher/feature/download/enums/Classify;Lcom/movtery/zalithlauncher/feature/download/Filters;Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;)Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;
    .locals 11
    invoke-static {}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->projects()Lorg/json/JSONArray;
    move-result-object v0
    invoke-virtual {p2}, Lcom/movtery/zalithlauncher/feature/download/Filters;->getName()Ljava/lang/String;
    move-result-object v1
    if-nez v1, :cond_name
    const-string v1, ""
    :cond_name
    invoke-virtual {v1}, Ljava/lang/String;->toLowerCase()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {p2}, Lcom/movtery/zalithlauncher/feature/download/Filters;->getMcVersion()Ljava/lang/String;
    move-result-object v2
    invoke-virtual {p3}, Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;->getInfoItems()Ljava/util/List;
    move-result-object v3
    const/4 v4, 0x0
    :goto_loop
    invoke-virtual {v0}, Lorg/json/JSONArray;->length()I
    move-result v5
    if-ge v4, v5, :cond_sort
    invoke-virtual {v0, v4}, Lorg/json/JSONArray;->optJSONObject(I)Lorg/json/JSONObject;
    move-result-object v5
    if-eqz v5, :cond_next
    const-string v6, "kind"
    invoke-virtual {v5, v6}, Lorg/json/JSONObject;->optString(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v6
    invoke-static {v6, p1}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->kindMatches(Ljava/lang/String;Lcom/movtery/zalithlauncher/feature/download/enums/Classify;)Z
    move-result v6
    if-eqz v6, :cond_next
    invoke-virtual {v1}, Ljava/lang/String;->isEmpty()Z
    move-result v6
    if-nez v6, :cond_mc
    const-string v6, "name"
    invoke-virtual {v5, v6}, Lorg/json/JSONObject;->optString(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v6
    invoke-virtual {v6}, Ljava/lang/String;->toLowerCase()Ljava/lang/String;
    move-result-object v6
    invoke-virtual {v6, v1}, Ljava/lang/String;->contains(Ljava/lang/CharSequence;)Z
    move-result v6
    if-nez v6, :cond_mc
    const-string v6, "id"
    invoke-virtual {v5, v6}, Lorg/json/JSONObject;->optString(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v6
    invoke-virtual {v6}, Ljava/lang/String;->toLowerCase()Ljava/lang/String;
    move-result-object v6
    invoke-virtual {v6, v1}, Ljava/lang/String;->contains(Ljava/lang/CharSequence;)Z
    move-result v6
    if-eqz v6, :cond_next
    :cond_mc
    if-eqz v2, :cond_add
    invoke-virtual {v2}, Ljava/lang/String;->isEmpty()Z
    move-result v6
    if-nez v6, :cond_add
    const-string v6, "versions"
    invoke-virtual {v5, v6}, Lorg/json/JSONObject;->optJSONArray(Ljava/lang/String;)Lorg/json/JSONArray;
    move-result-object v6
    if-eqz v6, :cond_next
    const/4 v7, 0x0
    const/4 v8, 0x0
    :goto_ver_loop
    invoke-virtual {v6}, Lorg/json/JSONArray;->length()I
    move-result v9
    if-ge v7, v9, :cond_ver_done
    invoke-virtual {v6, v7}, Lorg/json/JSONArray;->optJSONObject(I)Lorg/json/JSONObject;
    move-result-object v9
    if-eqz v9, :cond_ver_next
    const-string v10, "game"
    invoke-virtual {v9, v10}, Lorg/json/JSONObject;->optString(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v10
    invoke-virtual {v10, v2}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v10
    if-eqz v10, :cond_ver_next
    const/4 v8, 0x1
    :cond_ver_next
    add-int/lit8 v7, v7, 0x1
    goto :goto_ver_loop
    :cond_ver_done
    if-eqz v8, :cond_next
    :cond_add
    invoke-static {v5, p1}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->buildInfo(Lorg/json/JSONObject;Lcom/movtery/zalithlauncher/feature/download/enums/Classify;)Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;
    move-result-object v5
    invoke-interface {v3, v5}, Ljava/util/List;->add(Ljava/lang/Object;)Z
    :cond_next
    add-int/lit8 v4, v4, 0x1
    goto :goto_loop
    :cond_sort
    invoke-interface {v3}, Ljava/util/List;->size()I
    move-result v0
    const/4 v1, 0x0
    :goto_sort_outer
    if-ge v1, v0, :cond_done
    add-int/lit8 v2, v1, 0x1
    :goto_sort_inner
    if-ge v2, v0, :cond_sort_next
    invoke-interface {v3, v1}, Ljava/util/List;->get(I)Ljava/lang/Object;
    move-result-object v4
    check-cast v4, Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;
    invoke-virtual {v4}, Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;->getDownloadCount()J
    move-result-wide v4
    invoke-interface {v3, v2}, Ljava/util/List;->get(I)Ljava/lang/Object;
    move-result-object v6
    check-cast v6, Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;
    invoke-virtual {v6}, Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;->getDownloadCount()J
    move-result-wide v6
    cmp-long v8, v6, v4
    if-lez v8, :cond_sort_inner_next
    invoke-interface {v3, v1}, Ljava/util/List;->get(I)Ljava/lang/Object;
    move-result-object v4
    invoke-interface {v3, v2}, Ljava/util/List;->get(I)Ljava/lang/Object;
    move-result-object v6
    invoke-interface {v3, v1, v6}, Ljava/util/List;->set(ILjava/lang/Object;)Ljava/lang/Object;
    invoke-interface {v3, v2, v4}, Ljava/util/List;->set(ILjava/lang/Object;)Ljava/lang/Object;
    :cond_sort_inner_next
    add-int/lit8 v2, v2, 0x1
    goto :goto_sort_inner
    :cond_sort_next
    add-int/lit8 v1, v1, 0x1
    goto :goto_sort_outer
    :cond_done
    invoke-virtual {p3, v0}, Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;->setTotalResultCount(I)V
    invoke-virtual {p3, v0}, Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;->setPreviousCount(I)V
    const/4 v0, 0x1
    invoke-virtual {p3, v0}, Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;->setLastPage(Z)V
    return-object p3
.end method

.method public searchMod(Lcom/movtery/zalithlauncher/feature/download/Filters;Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;)Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;
    .locals 1
    sget-object v0, Lcom/movtery/zalithlauncher/feature/download/enums/Classify;->MOD:Lcom/movtery/zalithlauncher/feature/download/enums/Classify;
    invoke-direct {p0, v0, p1, p2}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->searchClassify(Lcom/movtery/zalithlauncher/feature/download/enums/Classify;Lcom/movtery/zalithlauncher/feature/download/Filters;Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;)Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;
    move-result-object v0
    return-object v0
.end method

.method public searchModPack(Lcom/movtery/zalithlauncher/feature/download/Filters;Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;)Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;
    .locals 1
    sget-object v0, Lcom/movtery/zalithlauncher/feature/download/enums/Classify;->MODPACK:Lcom/movtery/zalithlauncher/feature/download/enums/Classify;
    invoke-direct {p0, v0, p1, p2}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->searchClassify(Lcom/movtery/zalithlauncher/feature/download/enums/Classify;Lcom/movtery/zalithlauncher/feature/download/Filters;Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;)Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;
    move-result-object v0
    return-object v0
.end method

.method public searchResourcePack(Lcom/movtery/zalithlauncher/feature/download/Filters;Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;)Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;
    .locals 1
    sget-object v0, Lcom/movtery/zalithlauncher/feature/download/enums/Classify;->RESOURCE_PACK:Lcom/movtery/zalithlauncher/feature/download/enums/Classify;
    invoke-direct {p0, v0, p1, p2}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->searchClassify(Lcom/movtery/zalithlauncher/feature/download/enums/Classify;Lcom/movtery/zalithlauncher/feature/download/Filters;Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;)Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;
    move-result-object v0
    return-object v0
.end method

.method public searchShaderPack(Lcom/movtery/zalithlauncher/feature/download/Filters;Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;)Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;
    .locals 1
    sget-object v0, Lcom/movtery/zalithlauncher/feature/download/enums/Classify;->SHADER_PACK:Lcom/movtery/zalithlauncher/feature/download/enums/Classify;
    invoke-direct {p0, v0, p1, p2}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->searchClassify(Lcom/movtery/zalithlauncher/feature/download/enums/Classify;Lcom/movtery/zalithlauncher/feature/download/Filters;Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;)Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;
    move-result-object v0
    return-object v0
.end method

.method public searchWorld(Lcom/movtery/zalithlauncher/feature/download/Filters;Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;)Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;
    .locals 1
    sget-object v0, Lcom/movtery/zalithlauncher/feature/download/enums/Classify;->WORLD:Lcom/movtery/zalithlauncher/feature/download/enums/Classify;
    invoke-direct {p0, v0, p1, p2}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->searchClassify(Lcom/movtery/zalithlauncher/feature/download/enums/Classify;Lcom/movtery/zalithlauncher/feature/download/Filters;Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;)Lcom/movtery/zalithlauncher/feature/download/item/SearchResult;
    move-result-object v0
    return-object v0
.end method

.method private static buildVersion(Lorg/json/JSONObject;Lorg/json/JSONObject;)Lcom/movtery/zalithlauncher/feature/download/item/VersionItem;
    .locals 12
    new-instance v0, Lcom/movtery/zalithlauncher/feature/download/item/VersionItem;
    const-string v1, "id"
    invoke-virtual {p0, v1}, Lorg/json/JSONObject;->optString(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v1
    const-string v2, "version"
    invoke-virtual {p1, v2}, Lorg/json/JSONObject;->optString(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v2
    const-string v3, "downloads"
    invoke-virtual {p0, v3}, Lorg/json/JSONObject;->optLong(Ljava/lang/String;)J
    move-result-wide v3
    const-string v5, "published"
    invoke-virtual {p1, v5}, Lorg/json/JSONObject;->optString(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v5
    invoke-static {v5}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->parseDate(Ljava/lang/String;)Ljava/util/Date;
    move-result-object v5
    new-instance v6, Ljava/util/ArrayList;
    invoke-direct {v6}, Ljava/util/ArrayList;-><init>()V
    const-string v7, "game"
    invoke-virtual {p1, v7}, Lorg/json/JSONObject;->optString(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v7
    invoke-interface {v6, v7}, Ljava/util/List;->add(Ljava/lang/Object;)Z
    sget-object v7, Lcom/movtery/zalithlauncher/feature/download/enums/VersionType;->RELEASE:Lcom/movtery/zalithlauncher/feature/download/enums/VersionType;
    const-string v8, "file"
    invoke-virtual {p1, v8}, Lorg/json/JSONObject;->optJSONObject(Ljava/lang/String;)Lorg/json/JSONObject;
    move-result-object v8
    const-string v9, ""
    const-string v10, ""
    const-string v11, ""
    if-eqz v8, :cond_file_done
    const-string v9, "name"
    invoke-virtual {v8, v9}, Lorg/json/JSONObject;->optString(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v9
    const-string v10, "sha256"
    invoke-virtual {v8, v10}, Lorg/json/JSONObject;->optString(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v10
    const-string v11, "url"
    invoke-virtual {v8, v11}, Lorg/json/JSONObject;->optString(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v11
    :cond_file_done
    move-object v8, v9
    move-object v9, v10
    move-object v10, v11
    invoke-direct/range {v0 .. v10}, Lcom/movtery/zalithlauncher/feature/download/item/VersionItem;-><init>(Ljava/lang/String;Ljava/lang/String;JLjava/util/Date;Ljava/util/List;Lcom/movtery/zalithlauncher/feature/download/enums/VersionType;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V
    return-object v0
.end method

.method private versionsFor(Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;)Ljava/util/List;
    .locals 5
    new-instance v0, Ljava/util/ArrayList;
    invoke-direct {v0}, Ljava/util/ArrayList;-><init>()V
    invoke-virtual {p1}, Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;->getProjectId()Ljava/lang/String;
    move-result-object v1
    invoke-static {v1}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->findProject(Ljava/lang/String;)Lorg/json/JSONObject;
    move-result-object v1
    if-eqz v1, :cond_done
    const-string v2, "versions"
    invoke-virtual {v1, v2}, Lorg/json/JSONObject;->optJSONArray(Ljava/lang/String;)Lorg/json/JSONArray;
    move-result-object v2
    if-eqz v2, :cond_done
    const/4 v3, 0x0
    :goto_loop
    invoke-virtual {v2}, Lorg/json/JSONArray;->length()I
    move-result v4
    if-ge v3, v4, :cond_done
    invoke-virtual {v2, v3}, Lorg/json/JSONArray;->optJSONObject(I)Lorg/json/JSONObject;
    move-result-object v4
    if-eqz v4, :cond_next
    invoke-static {v1, v4}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->buildVersion(Lorg/json/JSONObject;Lorg/json/JSONObject;)Lcom/movtery/zalithlauncher/feature/download/item/VersionItem;
    move-result-object v4
    invoke-interface {v0, v4}, Ljava/util/List;->add(Ljava/lang/Object;)Z
    :cond_next
    add-int/lit8 v3, v3, 0x1
    goto :goto_loop
    :cond_done
    return-object v0
.end method

.method public getModVersions(Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;Z)Ljava/util/List;
    .locals 1
    invoke-direct {p0, p1}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->versionsFor(Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;)Ljava/util/List;
    move-result-object v0
    return-object v0
.end method

.method public getModPackVersions(Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;Z)Ljava/util/List;
    .locals 1
    invoke-direct {p0, p1}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->versionsFor(Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;)Ljava/util/List;
    move-result-object v0
    return-object v0
.end method

.method public getResourcePackVersions(Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;Z)Ljava/util/List;
    .locals 1
    invoke-direct {p0, p1}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->versionsFor(Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;)Ljava/util/List;
    move-result-object v0
    return-object v0
.end method

.method public getShaderPackVersions(Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;Z)Ljava/util/List;
    .locals 1
    invoke-direct {p0, p1}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->versionsFor(Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;)Ljava/util/List;
    move-result-object v0
    return-object v0
.end method

.method public getWorldVersions(Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;Z)Ljava/util/List;
    .locals 1
    invoke-direct {p0, p1}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->versionsFor(Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;)Ljava/util/List;
    move-result-object v0
    return-object v0
.end method

.method public getScreenshots(Ljava/lang/String;)Ljava/util/List;
    .locals 6
    new-instance v0, Ljava/util/ArrayList;
    invoke-direct {v0}, Ljava/util/ArrayList;-><init>()V
    invoke-static {p1}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->findProject(Ljava/lang/String;)Lorg/json/JSONObject;
    move-result-object v1
    if-eqz v1, :cond_done
    const-string v2, "screenshots"
    invoke-virtual {v1, v2}, Lorg/json/JSONObject;->optJSONArray(Ljava/lang/String;)Lorg/json/JSONArray;
    move-result-object v2
    if-eqz v2, :cond_done
    const/4 v3, 0x0
    :goto_loop
    invoke-virtual {v2}, Lorg/json/JSONArray;->length()I
    move-result v4
    if-ge v3, v4, :cond_done
    invoke-virtual {v2, v3}, Lorg/json/JSONArray;->optString(I)Ljava/lang/String;
    move-result-object v4
    new-instance v5, Lcom/movtery/zalithlauncher/feature/download/item/ScreenshotItem;
    const-string v1, ""
    invoke-direct {v5, v4, v1, v1}, Lcom/movtery/zalithlauncher/feature/download/item/ScreenshotItem;-><init>(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V
    invoke-interface {v0, v5}, Ljava/util/List;->add(Ljava/lang/Object;)Z
    add-int/lit8 v3, v3, 0x1
    goto :goto_loop
    :cond_done
    return-object v0
.end method

.method private static engineDir(Ljava/lang/String;Ljava/io/File;)Ljava/io/File;
    .locals 3
    new-instance v0, Ljava/io/File;
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V
    const-string v2, "/storage/emulated/0/games/com.movtery.zalithlauncher/"
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v1
    invoke-direct {v0, v1}, Ljava/io/File;-><init>(Ljava/lang/String;)V
    invoke-virtual {v0}, Ljava/io/File;->mkdirs()Z
    invoke-virtual {v0}, Ljava/io/File;->canWrite()Z
    move-result v1
    if-nez v1, :cond_ok
    if-eqz p1, :cond_ok
    invoke-virtual {p1}, Ljava/io/File;->mkdirs()Z
    return-object p1
    :cond_ok
    return-object v0
.end method

.method private static downloadTo(Lcom/movtery/zalithlauncher/feature/download/item/VersionItem;Ljava/lang/String;Ljava/io/File;Ljava/lang/String;)V
    .locals 5
    invoke-static {p1, p2}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->engineDir(Ljava/lang/String;Ljava/io/File;)Ljava/io/File;
    move-result-object v0
    if-nez p3, :cond_name
    invoke-virtual {p0}, Lcom/movtery/zalithlauncher/feature/download/item/VersionItem;->getFileName()Ljava/lang/String;
    move-result-object p3
    :cond_name
    new-instance v1, Ljava/io/File;
    invoke-direct {v1, v0, p3}, Ljava/io/File;-><init>(Ljava/io/File;Ljava/lang/String;)V
    new-instance v2, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper$DownloadRunnable;
    invoke-virtual {p0}, Lcom/movtery/zalithlauncher/feature/download/item/VersionItem;->getFileUrl()Ljava/lang/String;
    move-result-object v3
    invoke-virtual {p0}, Lcom/movtery/zalithlauncher/feature/download/item/VersionItem;->getFileHash()Ljava/lang/String;
    move-result-object v4
    invoke-direct {v2, v3, v1, v4}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper$DownloadRunnable;-><init>(Ljava/lang/String;Ljava/io/File;Ljava/lang/String;)V
    new-instance v0, Ljava/lang/Thread;
    invoke-direct {v0, v2}, Ljava/lang/Thread;-><init>(Ljava/lang/Runnable;)V
    invoke-virtual {v0}, Ljava/lang/Thread;->start()V
    return-void
.end method

.method public installMod(Landroid/content/Context;Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;Lcom/movtery/zalithlauncher/feature/download/item/VersionItem;Ljava/io/File;Ljava/lang/String;)V
    .locals 1
    const-string v0, "hmods"
    invoke-static {p3, v0, p4, p5}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->downloadTo(Lcom/movtery/zalithlauncher/feature/download/item/VersionItem;Ljava/lang/String;Ljava/io/File;Ljava/lang/String;)V
    return-void
.end method

.method public installResourcePack(Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;Lcom/movtery/zalithlauncher/feature/download/item/VersionItem;Ljava/io/File;Ljava/lang/String;)V
    .locals 1
    const-string v0, "resourcepacks"
    invoke-static {p2, v0, p3, p4}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->downloadTo(Lcom/movtery/zalithlauncher/feature/download/item/VersionItem;Ljava/lang/String;Ljava/io/File;Ljava/lang/String;)V
    return-void
.end method

.method public installShaderPack(Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;Lcom/movtery/zalithlauncher/feature/download/item/VersionItem;Ljava/io/File;Ljava/lang/String;)V
    .locals 1
    const-string v0, "shaderpacks"
    invoke-static {p2, v0, p3, p4}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->downloadTo(Lcom/movtery/zalithlauncher/feature/download/item/VersionItem;Ljava/lang/String;Ljava/io/File;Ljava/lang/String;)V
    return-void
.end method

.method public installWorld(Lcom/movtery/zalithlauncher/feature/download/item/InfoItem;Lcom/movtery/zalithlauncher/feature/download/item/VersionItem;Ljava/io/File;Ljava/lang/String;)V
    .locals 1
    const-string v0, "world-downloads"
    invoke-static {p2, v0, p3, p4}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->downloadTo(Lcom/movtery/zalithlauncher/feature/download/item/VersionItem;Ljava/lang/String;Ljava/io/File;Ljava/lang/String;)V
    return-void
.end method

.method public installModPack(Lcom/movtery/zalithlauncher/feature/download/item/VersionItem;Ljava/lang/String;)Lcom/movtery/zalithlauncher/feature/download/item/ModLoaderWrapper;
    .locals 2
    const-string v0, "hmods"
    const/4 v1, 0x0
    invoke-static {p1, v0, v1, v1}, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper;->downloadTo(Lcom/movtery/zalithlauncher/feature/download/item/VersionItem;Ljava/lang/String;Ljava/io/File;Ljava/lang/String;)V
    const/4 v0, 0x0
    return-object v0
.end method
'''

HORIZON_DOWNLOAD_RUNNABLE_SMALI = r'''
.class public Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper$DownloadRunnable;
.super Ljava/lang/Object;
.implements Ljava/lang/Runnable;
.source "HorizonHelper.java"

.field private final url:Ljava/lang/String;
.field private final file:Ljava/io/File;
.field private final sha256:Ljava/lang/String;

.method public constructor <init>(Ljava/lang/String;Ljava/io/File;Ljava/lang/String;)V
    .locals 0
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper$DownloadRunnable;->url:Ljava/lang/String;
    iput-object p2, p0, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper$DownloadRunnable;->file:Ljava/io/File;
    iput-object p3, p0, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper$DownloadRunnable;->sha256:Ljava/lang/String;
    return-void
.end method

.method public run()V
    .locals 10
    :try_start
    new-instance v0, Ljava/net/URL;
    iget-object v1, p0, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper$DownloadRunnable;->url:Ljava/lang/String;
    invoke-direct {v0, v1}, Ljava/net/URL;-><init>(Ljava/lang/String;)V
    invoke-virtual {v0}, Ljava/net/URL;->openConnection()Ljava/net/URLConnection;
    move-result-object v0
    check-cast v0, Ljava/net/HttpURLConnection;
    const v1, 0x7530
    invoke-virtual {v0, v1}, Ljava/net/HttpURLConnection;->setConnectTimeout(I)V
    invoke-virtual {v0, v1}, Ljava/net/HttpURLConnection;->setReadTimeout(I)V
    invoke-virtual {v0}, Ljava/net/HttpURLConnection;->getInputStream()Ljava/io/InputStream;
    move-result-object v0
    iget-object v1, p0, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper$DownloadRunnable;->file:Ljava/io/File;
    invoke-virtual {v1}, Ljava/io/File;->getParentFile()Ljava/io/File;
    move-result-object v2
    if-eqz v2, :cond_parent_done
    invoke-virtual {v2}, Ljava/io/File;->mkdirs()Z
    :cond_parent_done
    new-instance v2, Ljava/io/FileOutputStream;
    invoke-direct {v2, v1}, Ljava/io/FileOutputStream;-><init>(Ljava/io/File;)V
    const-string v3, "SHA-256"
    invoke-static {v3}, Ljava/security/MessageDigest;->getInstance(Ljava/lang/String;)Ljava/security/MessageDigest;
    move-result-object v3
    const/16 v4, 0x2000
    new-array v4, v4, [B
    :goto_read
    invoke-virtual {v0, v4}, Ljava/io/InputStream;->read([B)I
    move-result v5
    if-lez v5, :cond_done
    const/4 v6, 0x0
    invoke-virtual {v2, v4, v6, v5}, Ljava/io/FileOutputStream;->write([BII)V
    invoke-virtual {v3, v4, v6, v5}, Ljava/security/MessageDigest;->update([BII)V
    goto :goto_read
    :cond_done
    invoke-virtual {v2}, Ljava/io/FileOutputStream;->close()V
    invoke-virtual {v0}, Ljava/io/InputStream;->close()V
    iget-object v0, p0, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper$DownloadRunnable;->sha256:Ljava/lang/String;
    if-eqz v0, :cond_ok
    invoke-virtual {v0}, Ljava/lang/String;->isEmpty()Z
    move-result v1
    if-nez v1, :cond_ok
    invoke-virtual {v3}, Ljava/security/MessageDigest;->digest()[B
    move-result-object v3
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V
    const-string v2, "0123456789abcdef"
    const/4 v4, 0x0
    :goto_hex
    array-length v5, v3
    if-ge v4, v5, :cond_hex_done
    aget-byte v5, v3, v4
    ushr-int/lit8 v6, v5, 0x4
    and-int/lit8 v6, v6, 0xf
    invoke-virtual {v2, v6}, Ljava/lang/String;->charAt(I)C
    move-result v6
    invoke-virtual {v1, v6}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;
    and-int/lit8 v5, v5, 0xf
    invoke-virtual {v2, v5}, Ljava/lang/String;->charAt(I)C
    move-result v5
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;
    add-int/lit8 v4, v4, 0x1
    goto :goto_hex
    :cond_hex_done
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v1, v0}, Ljava/lang/String;->equalsIgnoreCase(Ljava/lang/String;)Z
    move-result v0
    if-nez v0, :cond_ok
    iget-object v0, p0, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper$DownloadRunnable;->file:Ljava/io/File;
    invoke-virtual {v0}, Ljava/io/File;->delete()Z
    :cond_ok
    return-void
    :try_end
    .catch Ljava/lang/Exception; {:try_start .. :try_end} :catch_all
    :catch_all
    move-exception v0
    iget-object v0, p0, Lcom/movtery/zalithlauncher/feature/download/platform/horizon/HorizonHelper$DownloadRunnable;->file:Ljava/io/File;
    invoke-virtual {v0}, Ljava/io/File;->delete()Z
    return-void
.end method
'''


def patch_horizon_platform(decoded):
    # 1. Platform enum: second entry becomes Horizon (display name +
    # helper). Internal constant name stays CURSEFORGE so every dex
    # reference/WhenMapping stays valid; users never see it.
    platform = find_smali(
        decoded,
        "com/movtery/zalithlauncher/feature/download/enums/Platform.smali")
    text = open(platform, encoding="utf-8").read()
    if "reborn-direct horizon-platform" not in text:
        anchor = (
            "    new-instance v2, Lcom/movtery/zalithlauncher/feature/"
            "download/platform/curseforge/CurseForgeHelper;\n\n"
            "    invoke-direct {v2}, Lcom/movtery/zalithlauncher/feature/"
            "download/platform/curseforge/CurseForgeHelper;-><init>()V\n")
        if text.count(anchor) != 1:
            fail(f"Platform: CurseForgeHelper anchor found "
                 f"{text.count(anchor)} times, expected 1")
        replacement = (
            "    # reborn-direct horizon-platform: CurseForge removed,\n"
            "    # Horizon registry helper + display name instead\n"
            "    const-string v1, \"Horizon\"\n\n"
            "    new-instance v2, Lcom/movtery/zalithlauncher/feature/"
            "download/platform/horizon/HorizonHelper;\n\n"
            "    invoke-direct {v2}, Lcom/movtery/zalithlauncher/feature/"
            "download/platform/horizon/HorizonHelper;-><init>()V\n")
        open(platform, "w", encoding="utf-8").write(
            text.replace(anchor, replacement, 1))
        print("patch-reborn: Platform CurseForge -> Horizon")
        count("horizon_platform_enum")

    # 2. Default platform = Horizon in every Download tab (original
    # constructor defaulted to Modrinth / recommendedPlatform).
    frag = find_smali(
        decoded,
        "com/movtery/zalithlauncher/ui/fragment/download/resource/"
        "AbstractResourceDownloadFragment.smali")
    ftext = open(frag, encoding="utf-8").read()
    if "reborn-direct horizon-default" not in ftext:
        anchor = (
            "    iput-object p5, p0, Lcom/movtery/zalithlauncher/ui/"
            "fragment/download/resource/AbstractResourceDownloadFragment;"
            "->recommendedPlatform:Lcom/movtery/zalithlauncher/feature/"
            "download/enums/Platform;\n\n    .line 62\n"
            "    sget-object p2, Lcom/movtery/zalithlauncher/feature/"
            "download/enums/Platform;->MODRINTH:Lcom/movtery/"
            "zalithlauncher/feature/download/enums/Platform;\n")
        if ftext.count(anchor) != 1:
            fail(f"AbstractResourceDownloadFragment: default platform "
                 f"anchor found {ftext.count(anchor)} times, expected 1")
        replacement = (
            "    # reborn-direct horizon-default: Horizon is default,\n"
            "    # Modrinth stays selectable in the same spinner\n"
            "    sget-object p5, Lcom/movtery/zalithlauncher/feature/"
            "download/enums/Platform;->CURSEFORGE:Lcom/movtery/"
            "zalithlauncher/feature/download/enums/Platform;\n\n"
            "    iput-object p5, p0, Lcom/movtery/zalithlauncher/ui/"
            "fragment/download/resource/AbstractResourceDownloadFragment;"
            "->recommendedPlatform:Lcom/movtery/zalithlauncher/feature/"
            "download/enums/Platform;\n\n    .line 62\n"
            "    sget-object p2, Lcom/movtery/zalithlauncher/feature/"
            "download/enums/Platform;->CURSEFORGE:Lcom/movtery/"
            "zalithlauncher/feature/download/enums/Platform;\n")
        open(frag, "w", encoding="utf-8").write(
            ftext.replace(anchor, replacement, 1))
        print("patch-reborn: Download default platform = Horizon")
        count("horizon_platform_default")

    # 3. Platform badge icon: CurseForge icon -> Minecraft icon for
    # Horizon items (badge text already comes from pName="Horizon").
    adapter = find_smali(
        decoded,
        "com/movtery/zalithlauncher/feature/download/"
        "InfoAdapter$ViewHolder.smali")
    atext = open(adapter, encoding="utf-8").read()
    if "reborn-direct horizon-icon" not in atext:
        if atext.count("const v0, 0x7f0800bb") != 1:
            fail("InfoAdapter$ViewHolder: CurseForge icon const found "
                 f"{atext.count('const v0, 0x7f0800bb')} times, expected 1")
        atext = atext.replace(
            "const v0, 0x7f0800bb",
            "# reborn-direct horizon-icon\n    const v0, 0x7f0800d5", 1)
        open(adapter, "w", encoding="utf-8").write(atext)
        print("patch-reborn: Horizon badge icon patched")
        count("horizon_platform_icon")

    # 4. Glue classes in the sparsest dex root (primary dex is at
    #    65531/65535 method refs; beside the anchor overflowed it).
    base = ("com/movtery/zalithlauncher/feature/download/platform/"
            "horizon/")
    write_glue_class(decoded, base + "HorizonHelper.smali",
                     HORIZON_HELPER_SMALI)
    write_glue_class(decoded, base + "HorizonHelper$DownloadRunnable.smali",
                     HORIZON_DOWNLOAD_RUNNABLE_SMALI)
    print("patch-reborn: HorizonHelper glue written")
    count("horizon_helper_glue")


def patch_java_remnants_gone(decoded):
    # Ben 2026-12-31: Java version list (Install new version ->
    # RELEASE/SNAPSHOT/BETA/ALPHA) and Execute .jar file are gone.
    # visibility=gone in the original layouts: items no longer
    # appear, ViewBinding fields stay valid (no crash), no menu
    # structure is added or rearranged.
    for layout, view_id, what in (
        ("fragment_versions_list.xml", "@id/install_new",
         "Install new version entry"),
        ("fragment_launcher.xml", "@id/install_jar_button",
         "Execute .jar file menu item"),
    ):
        path = os.path.join(decoded, "res", "layout", layout)
        if not os.path.isfile(path):
            fail(f"layout missing: {path}")
        text = open(path, encoding="utf-8").read()
        marker = f'android:id="{view_id}"'
        if text.count(marker) != 1:
            fail(f"{layout}: {marker} found {text.count(marker)} times, "
                 "expected 1")
        start = text.index(marker)
        tag_start = text.rfind("<", 0, start)
        tag_end = text.index(">", start)
        tag = text[tag_start:tag_end]
        if 'android:visibility="gone"' in tag:
            print(f"patch-reborn: {what} already gone")
            continue
        if "android:visibility=" in tag:
            fail(f"{layout}: {view_id} already has a visibility; "
                 "refusing to guess")
        text = (text[:tag_end] + ' android:visibility="gone"'
                + text[tag_end:])
        open(path, "w", encoding="utf-8").write(text)
        print(f"patch-reborn: {what} removed (visibility=gone)")
        count("java_remnant_gone")



# Ben's own version grass-block image. Planted byte-for-byte until
# 2026-12-31 14:02, when Ben complained the white background was
# still there ("itu knp masih ada putihnya grassblock"). The white
# background is now transparent: only the near-white background
# connected to the edges became alpha, grass pixels unchanged.
# version-icon.png beside this script, hash pinned.
BEN_VERSION_ICON_SHA256 = (
    "74f2af825a49bb1cbe4c1d80795f20ca69857f351347bcc6f72cfcee00a964fc"
)


def _sha256_file(path):
    digest = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def patch_version_icon(decoded):
    src = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                       "version-icon.png")
    if not os.path.isfile(src):
        fail(f"Ben version icon missing beside patch script: {src}")
    src_hash = _sha256_file(src)
    if src_hash != BEN_VERSION_ICON_SHA256:
        fail(f"Ben version icon hash {src_hash} != pinned "
             f"{BEN_VERSION_ICON_SHA256}; refusing to plant a "
             "modified image")
    drawable = os.path.join(decoded, "res", "drawable")
    dest = os.path.join(drawable, "ic_minecraft.png")
    old_jpg = os.path.join(drawable, "ic_minecraft.jpg")
    if not os.path.isfile(dest) and not os.path.isfile(old_jpg):
        fail("res/drawable/ic_minecraft.png missing; audited version "
             "icon not found, refusing to guess")
    shutil.copyfile(src, dest)
    if os.path.isfile(old_jpg):
        os.remove(old_jpg)
    dest_hash = _sha256_file(dest)
    if dest_hash != BEN_VERSION_ICON_SHA256:
        fail(f"planted version icon hash {dest_hash} != Ben's "
             f"{BEN_VERSION_ICON_SHA256}")
    print("patch-reborn: version icon replaced with Ben's image, "
          f"white background transparent (sha256 {dest_hash})")
    count("version_icon_ben_exact")


# ---------------------------------------------------------------- strip/plant
def strip_and_plant(decoded, lib_path, facts_path):
    removed_bytes = 0

    def remove(path):
        nonlocal removed_bytes
        if os.path.isdir(path):
            for dirpath, _d, files in os.walk(path):
                for name in files:
                    removed_bytes += os.path.getsize(os.path.join(dirpath, name))
            shutil.rmtree(path)
        elif os.path.isfile(path):
            removed_bytes += os.path.getsize(path)
            os.remove(path)

    assets = os.path.join(decoded, "assets")
    components = os.path.join(assets, "components")
    if not os.path.isdir(components):
        # Idempotent re-run: already stripped is fine, but a first run on
        # the audited APK must have it. The planted facts asset proves a
        # previous run; without it, this is the wrong input.
        if not os.path.isfile(os.path.join(assets, "horizon-facts-26.4.1.zip")):
            fail("assets/components/ missing and no planted facts asset: "
                 "not the audited Reborn tree (or already half-stripped)")
        print("patch-reborn: assets/components already stripped (re-run)")
    remove(components)
    for name in ("mod_data.txt", "modpack_data.txt"):
        remove(os.path.join(assets, name))

    lib_dir = os.path.join(decoded, "lib")
    kept, dropped = [], []
    if os.path.isdir(lib_dir):
        for abi in sorted(os.listdir(lib_dir)):
            abi_dir = os.path.join(lib_dir, abi)
            if not os.path.isdir(abi_dir):
                continue
            if abi != "arm64-v8a":
                dropped.append(f"{abi}/ (whole ABI)")
                remove(abi_dir)
                continue
            for name in sorted(os.listdir(abi_dir)):
                if name == "libminecraft.so":
                    continue  # ours, planted below
                if name in KEEP_LIBS or name.startswith(KEEP_LIB_PREFIXES):
                    kept.append(name)
                else:
                    dropped.append(name)
                    remove(os.path.join(abi_dir, name))
    print(f"patch-reborn: lib keep-list kept={kept}")
    print(f"patch-reborn: lib dropped ({len(dropped)}): {', '.join(dropped)}")
    count("lib_dropped", len(dropped))

    if not os.path.isfile(lib_path):
        fail(f"libminecraft.so missing: {lib_path}")
    with open(lib_path, "rb") as fh:
        header = fh.read(20)
    if len(header) < 20 or header[:4] != b"\x7fELF" or header[4] != 2 or header[5] != 1:
        fail("libminecraft.so is not ELF64 little-endian")
    machine = header[18] | (header[19] << 8)
    if machine != 183:
        fail(f"libminecraft.so e_machine={machine}, expected 183 (AArch64)")
    dest_lib = os.path.join(lib_dir, "arm64-v8a", "libminecraft.so")
    os.makedirs(os.path.dirname(dest_lib), exist_ok=True)
    shutil.copyfile(lib_path, dest_lib)
    print(f"patch-reborn: planted lib/arm64-v8a/libminecraft.so "
          f"({os.path.getsize(dest_lib)} bytes, AArch64)")

    if not os.path.isfile(facts_path):
        fail(f"facts archive missing: {facts_path}")
    os.makedirs(assets, exist_ok=True)
    dest_facts = os.path.join(assets, "horizon-facts-26.4.1.zip")
    shutil.copyfile(facts_path, dest_facts)
    print(f"patch-reborn: planted assets/horizon-facts-26.4.1.zip "
          f"({os.path.getsize(dest_facts)} bytes)")
    print(f"patch-reborn: stripped {removed_bytes} uncompressed bytes "
          "of Java runtime assets/libs")
    report["stripped_uncompressed_bytes"] = removed_bytes


HORIZON_CONTROL_LAYOUT_SMALI = r"""
.class public Lnet/kdt/pojavlaunch/HorizonControlLayout;
.super Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;
.source "HorizonControlLayout.java"

.method public constructor <init>(Landroid/content/Context;)V
    .locals 0
    invoke-direct {p0, p1}, Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;-><init>(Landroid/content/Context;)V
    return-void
.end method

# Original ControlLayout.onTouchEvent consumes every touch. Same
# activity/window as the engine, like ZaRust and original
# MainActivity (ControlLayout over the game surface): buttons are
# children and consume their own touches first; a touch hitting no
# button must not be consumed here, so it falls through to the
# engine SurfaceView sibling below and reaches the game as
# touch-as-mouse in the native input queue.
.method public onTouchEvent(Landroid/view/MotionEvent;)Z
    .locals 1
    const/4 v0, 0x0
    return v0
.end method
"""


HORIZON_ACTIVITY_SMALI = r"""
.class public Lnet/kdt/pojavlaunch/HorizonActivity;
.super Landroid/app/NativeActivity;
.implements Ljava/lang/Runnable;
.implements Lnet/kdt/pojavlaunch/customcontrols/ControlButtonMenuListener;
.source "HorizonActivity.java"

.field private handler:Landroid/os/Handler;
.field private progressBox:Landroid/widget/LinearLayout;
.field private progressText:Landroid/widget/TextView;
.field private progressBar:Landroid/widget/ProgressBar;
.field private controlLayout:Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;
.field private overlayRoot:Landroid/widget/FrameLayout;
.field private progressDone:Z
.field private tickCount:I
.field private loadError:Ljava/lang/String;

.method public constructor <init>()V
    .locals 0
    invoke-direct {p0}, Landroid/app/NativeActivity;-><init>()V
    return-void
.end method

.method private applyNotch()V
    .locals 3
    invoke-static {}, Lcom/movtery/zalithlauncher/setting/AllSettings;->getIgnoreNotch()Lcom/movtery/zalithlauncher/setting/unit/BooleanSettingUnit;
    move-result-object v0
    invoke-virtual {v0}, Lcom/movtery/zalithlauncher/setting/unit/BooleanSettingUnit;->getValue()Ljava/lang/Boolean;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/Boolean;->booleanValue()Z
    move-result v0
    invoke-virtual {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->getWindow()Landroid/view/Window;
    move-result-object v1
    invoke-virtual {v1}, Landroid/view/Window;->getAttributes()Landroid/view/WindowManager$LayoutParams;
    move-result-object v2
    if-eqz v0, :cond_0
    const/4 v0, 0x1
    goto :goto_0
    :cond_0
    const/4 v0, 0x2
    :goto_0
    iput v0, v2, Landroid/view/WindowManager$LayoutParams;->layoutInDisplayCutoutMode:I
    invoke-virtual {v1, v2}, Landroid/view/Window;->setAttributes(Landroid/view/WindowManager$LayoutParams;)V
    const/16 v0, 0x100
    invoke-virtual {v1, v0, v0}, Landroid/view/Window;->setFlags(II)V
    return-void
.end method

# Mirror of original Tools.getDisplayMetrics(BaseActivity) +
# Tools.updateWindowSize, which BaseActivity.onCreate/
# onConfigurationChanged run in the original game activity.
# HorizonActivity is a NativeActivity in process :game, so that
# init never runs here and Tools.currentDisplayMetrics stays null;
# ControlLayout.loadLayout -> Gson -> ControlData.<clinit> ->
# Tools.dpToPx then NPEs (Ben crash 2026-12-31, ZalithReborn-14).
# Must run before any control class is touched.
.method private initDisplayMetrics()V
    .locals 4
    new-instance v0, Landroid/util/DisplayMetrics;
    invoke-direct {v0}, Landroid/util/DisplayMetrics;-><init>()V
    invoke-virtual {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->isInMultiWindowMode()Z
    move-result v1
    if-nez v1, :cond_res
    invoke-virtual {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->isInPictureInPictureMode()Z
    move-result v1
    if-nez v1, :cond_res
    sget v1, Landroid/os/Build$VERSION;->SDK_INT:I
    const/16 v2, 0x1e
    if-lt v1, v2, :cond_old
    invoke-virtual {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->getDisplay()Landroid/view/Display;
    move-result-object v1
    if-eqz v1, :cond_res
    invoke-virtual {v1, v0}, Landroid/view/Display;->getRealMetrics(Landroid/util/DisplayMetrics;)V
    goto :goto_notch
    :cond_old
    invoke-virtual {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->getWindowManager()Landroid/view/WindowManager;
    move-result-object v1
    invoke-interface {v1}, Landroid/view/WindowManager;->getDefaultDisplay()Landroid/view/Display;
    move-result-object v1
    invoke-virtual {v1, v0}, Landroid/view/Display;->getRealMetrics(Landroid/util/DisplayMetrics;)V
    :goto_notch
    invoke-static {}, Lcom/movtery/zalithlauncher/setting/AllSettings;->getIgnoreNotchLauncher()Lcom/movtery/zalithlauncher/setting/unit/BooleanSettingUnit;
    move-result-object v1
    invoke-virtual {v1}, Lcom/movtery/zalithlauncher/setting/unit/BooleanSettingUnit;->getValue()Ljava/lang/Boolean;
    move-result-object v1
    invoke-virtual {v1}, Ljava/lang/Boolean;->booleanValue()Z
    move-result v1
    if-nez v1, :cond_store
    invoke-virtual {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->getResources()Landroid/content/res/Resources;
    move-result-object v1
    invoke-virtual {v1}, Landroid/content/res/Resources;->getConfiguration()Landroid/content/res/Configuration;
    move-result-object v1
    iget v1, v1, Landroid/content/res/Configuration;->orientation:I
    const/4 v2, 0x1
    if-ne v1, v2, :cond_width
    iget v1, v0, Landroid/util/DisplayMetrics;->heightPixels:I
    sget v2, Lcom/movtery/zalithlauncher/setting/AllStaticSettings;->notchSize:I
    sub-int/2addr v1, v2
    iput v1, v0, Landroid/util/DisplayMetrics;->heightPixels:I
    goto :cond_store
    :cond_width
    iget v1, v0, Landroid/util/DisplayMetrics;->widthPixels:I
    sget v2, Lcom/movtery/zalithlauncher/setting/AllStaticSettings;->notchSize:I
    sub-int/2addr v1, v2
    iput v1, v0, Landroid/util/DisplayMetrics;->widthPixels:I
    goto :cond_store
    :cond_res
    invoke-virtual {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->getResources()Landroid/content/res/Resources;
    move-result-object v0
    invoke-virtual {v0}, Landroid/content/res/Resources;->getDisplayMetrics()Landroid/util/DisplayMetrics;
    move-result-object v0
    :cond_store
    sput-object v0, Lnet/kdt/pojavlaunch/Tools;->currentDisplayMetrics:Landroid/util/DisplayMetrics;
    iget v1, v0, Landroid/util/DisplayMetrics;->widthPixels:I
    sput v1, Lorg/lwjgl/glfw/CallbackBridge;->physicalWidth:I
    iget v1, v0, Landroid/util/DisplayMetrics;->heightPixels:I
    sput v1, Lorg/lwjgl/glfw/CallbackBridge;->physicalHeight:I
    return-void
.end method

.method public onConfigurationChanged(Landroid/content/res/Configuration;)V
    .locals 0
    invoke-super {p0, p1}, Landroid/app/NativeActivity;->onConfigurationChanged(Landroid/content/res/Configuration;)V
    invoke-direct {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->initDisplayMetrics()V
    return-void
.end method

# Overlay and engine in ONE activity/window, like ZaRust (and like
# original MainActivity: ControlLayout over the game surface).
# ZalithReborn-16..18 put the overlay in its own attached
# WindowManager window: addView ran in onResume before the decor
# view had a window token, threw, the catch fallback addContentView
# parented overlayRoot into the activity window, and every later
# retry then threw already-has-parent and did nothing -- overlay
# stuck, buttons never drawn over the game (Ben -18: black screen,
# no buttons), and a full-screen separate window captures every
# touch anyway (FLAG_NOT_TOUCH_MODAL only passes touches OUTSIDE
# the window bounds), so non-button touches could never reach the
# game. Same window fixes both: addContentView puts overlayRoot
# above the NativeActivity SurfaceView sibling, buttons draw over
# the game and consume their touches, non-button touches fall
# through (HorizonControlLayout.onTouchEvent=false) to the
# SurfaceView/native input queue. Transparent backgrounds so the
# game stays visible behind the buttons; never removed on pause
# (detach drops the buttons' grab listeners for good).
.method private attachOverlay()V
    .locals 3
    iget-object v0, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->overlayRoot:Landroid/widget/FrameLayout;
    if-eqz v0, :cond_done
    const/4 v1, 0x0
    invoke-virtual {v0, v1}, Landroid/widget/FrameLayout;->setBackgroundColor(I)V
    invoke-virtual {v0, v1}, Landroid/widget/FrameLayout;->setVisibility(I)V
    iget-object v1, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->controlLayout:Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;
    if-eqz v1, :cond_parent
    const/4 v2, 0x0
    invoke-virtual {v1, v2}, Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;->setBackgroundColor(I)V
    invoke-virtual {v1, v2}, Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;->setVisibility(I)V
    :cond_parent
    invoke-virtual {v0}, Landroid/widget/FrameLayout;->getParent()Landroid/view/ViewParent;
    move-result-object v1
    if-nez v1, :cond_front
    # Original MainActivity structure exactly (activity_game.xml):
    # setContentView(root), ControlLayout CONTAINS game surface as
    # first child, buttons after it. -14..-21 floated overlayRoot
    # on decor/content beside NativeActivity SurfaceView; buttons
    # never drew (Ben video 2026-12-31 21:12, -21 zero buttons).
    invoke-virtual {p0, v0}, Lnet/kdt/pojavlaunch/HorizonActivity;->setContentView(Landroid/view/View;)V
    :cond_front
    invoke-virtual {v0}, Landroid/widget/FrameLayout;->bringToFront()V
    invoke-virtual {v0}, Landroid/widget/FrameLayout;->requestLayout()V
    invoke-virtual {v0}, Landroid/widget/FrameLayout;->invalidate()V
    :cond_done
    return-void
.end method

# Move NativeActivity SurfaceView into ControlLayout child 0, where
# MinecraftGLSurface sits in original activity_game.xml. Runs in
# onCreate before first attach/layout; holder callbacks still fire.
.method private adoptSurface()V
    .locals 5
    :try_start_0
    invoke-virtual {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->getWindow()Landroid/view/Window;
    move-result-object v0
    invoke-virtual {v0}, Landroid/view/Window;->getDecorView()Landroid/view/View;
    move-result-object v0
    const v1, 0x1020002
    invoke-virtual {v0, v1}, Landroid/view/View;->findViewById(I)Landroid/view/View;
    move-result-object v0
    check-cast v0, Landroid/view/ViewGroup;
    if-eqz v0, :cond_done
    invoke-virtual {v0}, Landroid/view/ViewGroup;->getChildCount()I
    move-result v1
    if-eqz v1, :cond_done
    const/4 v1, 0x0
    invoke-virtual {v0, v1}, Landroid/view/ViewGroup;->getChildAt(I)Landroid/view/View;
    move-result-object v1
    instance-of v2, v1, Landroid/view/SurfaceView;
    if-eqz v2, :cond_done
    check-cast v1, Landroid/view/SurfaceView;
    invoke-virtual {v0, v1}, Landroid/view/ViewGroup;->removeView(Landroid/view/View;)V
    invoke-virtual {v1}, Landroid/view/SurfaceView;->getHolder()Landroid/view/SurfaceHolder;
    move-result-object v2
    const/4 v3, 0x0
    invoke-interface {v2, v3}, Landroid/view/SurfaceHolder;->setZOrderOnTop(Z)V
    iget-object v2, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->controlLayout:Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;
    if-eqz v2, :cond_done
    const/4 v3, -0x1
    new-instance v4, Landroid/view/ViewGroup$LayoutParams;
    invoke-direct {v4, v3, v3}, Landroid/view/ViewGroup$LayoutParams;-><init>(II)V
    const/4 v3, 0x0
    invoke-virtual {v2, v1, v3, v4}, Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;->addView(Landroid/view/View;ILandroid/view/ViewGroup$LayoutParams;)V
    :try_end_0
    .catch Ljava/lang/Throwable; {:try_start_0 .. :try_end_0} :catch_0
    goto :cond_done
    :catch_0
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/Throwable;->toString()Ljava/lang/String;
    move-result-object v0
    iput-object v0, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->loadError:Ljava/lang/String;
    :cond_done
    return-void
.end method

.method private logOverlay()V
    .locals 6
    :try_start_0
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v1, "loadError="
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    iget-object v1, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->loadError:Ljava/lang/String;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    iget-object v1, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->controlLayout:Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;
    if-eqz v1, :cond_write
    const-string v2, " controlChildren="
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;->getChildCount()I
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v2, " buttons="
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;->getButtonChildren()Ljava/util/List;
    move-result-object v2
    invoke-interface {v2}, Ljava/util/List;->size()I
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v2, " controlWH="
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;->getWidth()I
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v2, "x"
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;->getHeight()I
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v2, " vis="
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;->getVisibility()I
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    :cond_write
    const-string v1, "\n"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->getFilesDir()Ljava/io/File;
    move-result-object v1
    new-instance v2, Ljava/io/File;
    const-string v3, "overlay.log"
    invoke-direct {v2, v1, v3}, Ljava/io/File;-><init>(Ljava/io/File;Ljava/lang/String;)V
    new-instance v1, Ljava/io/FileWriter;
    invoke-direct {v1, v2}, Ljava/io/FileWriter;-><init>(Ljava/io/File;)V
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    invoke-virtual {v1, v0}, Ljava/io/FileWriter;->write(Ljava/lang/String;)V
    invoke-virtual {v1}, Ljava/io/FileWriter;->close()V
    :try_end_0
    .catch Ljava/lang/Throwable; {:try_start_0 .. :try_end_0} :catch_0
    return-void
    :catch_0
    move-exception v0
    return-void
.end method

.method private showControls()V
    .locals 2
    invoke-direct {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->attachOverlay()V
    const/4 v0, 0x1
    invoke-static {v0}, Lorg/lwjgl/glfw/CallbackBridge;->onGrabStateChanged(Z)V
    iget-object v0, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->controlLayout:Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;
    if-eqz v0, :cond_done
    const/4 v1, 0x0
    invoke-virtual {v0, v1}, Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;->setModifiable(Z)V
    const/4 v1, 0x1
    invoke-virtual {v0, v1}, Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;->setControlVisible(Z)V
    invoke-virtual {v0}, Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;->refreshControlButtonPositions()V
    invoke-virtual {v0}, Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;->invalidate()V
    :cond_done
    return-void
.end method

.method protected onCreate(Landroid/os/Bundle;)V
    .locals 8
    invoke-super {p0, p1}, Landroid/app/NativeActivity;->onCreate(Landroid/os/Bundle;)V
    # FIRST, before any original control/Tools class is touched:
    # latestcrash_33 (2026-12-31 11:56, -14) is ControlData.<clinit>
    # -> Tools.dpToPx NPE on null Tools.currentDisplayMetrics.
    invoke-direct {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->initDisplayMetrics()V
    invoke-static {p0}, Lnet/kdt/pojavlaunch/Tools;->setFullscreen(Landroid/app/Activity;)V
    invoke-direct {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->applyNotch()V
    invoke-virtual {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->getWindow()Landroid/view/Window;
    move-result-object v0
    const/16 v1, 0x80
    invoke-virtual {v0, v1}, Landroid/view/Window;->addFlags(I)V
    const/4 v3, -0x1
    new-instance v4, Landroid/view/ViewGroup$LayoutParams;
    invoke-direct {v4, v3, v3}, Landroid/view/ViewGroup$LayoutParams;-><init>(II)V
    # Original Zalith controls, exactly as MainActivity loads them:
    # ControlLayout + loadLayout(null) = the player's default control
    # file (or bundled default.json), toggleControlVisible once.
    # Any failure loading the player's file falls back to the
    # bundled original default.json so buttons always appear.
    new-instance v0, Lnet/kdt/pojavlaunch/HorizonControlLayout;
    invoke-direct {v0, p0}, Lnet/kdt/pojavlaunch/HorizonControlLayout;-><init>(Landroid/content/Context;)V
    iput-object v0, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->controlLayout:Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;
    invoke-direct {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->adoptSurface()V
    :try_start_0
    const/4 v1, 0x0
    invoke-virtual {v0, v1}, Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;->loadLayout(Ljava/lang/String;)V
    :try_end_0
    .catch Ljava/lang/Throwable; {:try_start_0 .. :try_end_0} :catch_0
    goto :goto_0
    :catch_0
    move-exception v1
    invoke-virtual {v1}, Ljava/lang/Throwable;->toString()Ljava/lang/String;
    move-result-object v1
    iput-object v1, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->loadError:Ljava/lang/String;
    :try_start_1
    const-string v1, "default.json"
    invoke-static {p0, v1}, Lnet/kdt/pojavlaunch/customcontrols/LayoutConverter;->loadFromAssets(Landroid/content/Context;Ljava/lang/String;)Lnet/kdt/pojavlaunch/customcontrols/CustomControls;
    move-result-object v1
    invoke-virtual {v0, v1}, Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;->loadLayout(Lnet/kdt/pojavlaunch/customcontrols/CustomControls;)V
    :try_end_1
    .catch Ljava/lang/Throwable; {:try_start_1 .. :try_end_1} :catch_1
    goto :goto_0
    :catch_1
    move-exception v1
    invoke-virtual {v1}, Ljava/lang/Throwable;->toString()Ljava/lang/String;
    move-result-object v1
    iput-object v1, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->loadError:Ljava/lang/String;
    :goto_0
    invoke-virtual {v0}, Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;->toggleControlVisible()V
    invoke-virtual {v0, p0}, Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;->setMenuListener(Lnet/kdt/pojavlaunch/customcontrols/ControlButtonMenuListener;)V
    # Original Touchpad (menu mouse), hidden until switched on.
    new-instance v1, Lnet/kdt/pojavlaunch/customcontrols/mouse/Touchpad;
    invoke-direct {v1, p0}, Lnet/kdt/pojavlaunch/customcontrols/mouse/Touchpad;-><init>(Landroid/content/Context;)V
    const/16 v2, 0x8
    invoke-virtual {v1, v2}, Lnet/kdt/pojavlaunch/customcontrols/mouse/Touchpad;->setVisibility(I)V
    invoke-static {v1}, Lorg/lwjgl/glfw/CallbackBridge;->addGrabListener(Lnet/kdt/pojavlaunch/GrabListener;)V
    invoke-virtual {v0, v1, v4}, Lnet/kdt/pojavlaunch/customcontrols/ControlLayout;->addView(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V
    # Overlay root in this same activity window (see attachOverlay),
    # above the engine SurfaceView, like ZaRust.
    new-instance v5, Landroid/widget/FrameLayout;
    invoke-direct {v5, p0}, Landroid/widget/FrameLayout;-><init>(Landroid/content/Context;)V
    iput-object v5, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->overlayRoot:Landroid/widget/FrameLayout;
    invoke-virtual {v5, v0, v4}, Landroid/widget/FrameLayout;->addView(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V
    # Visible download progress (glue): polls files/progress.txt that
    # lib.rs writes; DONE hides it before the game starts. Starts
    # GONE so it can never cover the game or the buttons when the
    # resources are already downloaded.
    new-instance v0, Landroid/widget/LinearLayout;
    invoke-direct {v0, p0}, Landroid/widget/LinearLayout;-><init>(Landroid/content/Context;)V
    iput-object v0, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->progressBox:Landroid/widget/LinearLayout;
    const/16 v1, 0x8
    invoke-virtual {v0, v1}, Landroid/widget/LinearLayout;->setVisibility(I)V
    const/4 v1, 0x1
    invoke-virtual {v0, v1}, Landroid/widget/LinearLayout;->setOrientation(I)V
    const/16 v1, 0x11
    invoke-virtual {v0, v1}, Landroid/widget/LinearLayout;->setGravity(I)V
    const v1, -0xf0e1dc
    invoke-virtual {v0, v1}, Landroid/widget/LinearLayout;->setBackgroundColor(I)V
    const/16 v1, 0x30
    invoke-virtual {v0, v1, v1, v1, v1}, Landroid/widget/LinearLayout;->setPadding(IIII)V
    new-instance v1, Landroid/widget/TextView;
    invoke-direct {v1, p0}, Landroid/widget/TextView;-><init>(Landroid/content/Context;)V
    iput-object v1, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->progressText:Landroid/widget/TextView;
    const-string v2, "DOWNLOADING 26.4.1"
    invoke-virtual {v1, v2}, Landroid/widget/TextView;->setText(Ljava/lang/CharSequence;)V
    const v2, -0x1
    invoke-virtual {v1, v2}, Landroid/widget/TextView;->setTextColor(I)V
    const/high16 v2, 0x41900000
    invoke-virtual {v1, v2}, Landroid/widget/TextView;->setTextSize(F)V
    const/16 v2, 0x11
    invoke-virtual {v1, v2}, Landroid/widget/TextView;->setGravity(I)V
    invoke-virtual {v0, v1, v4}, Landroid/widget/LinearLayout;->addView(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V
    new-instance v1, Landroid/widget/ProgressBar;
    const/4 v2, 0x0
    const v6, 0x1010078
    invoke-direct {v1, p0, v2, v6}, Landroid/widget/ProgressBar;-><init>(Landroid/content/Context;Landroid/util/AttributeSet;I)V
    iput-object v1, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->progressBar:Landroid/widget/ProgressBar;
    const/16 v2, 0x64
    invoke-virtual {v1, v2}, Landroid/widget/ProgressBar;->setMax(I)V
    invoke-virtual {v0, v1, v4}, Landroid/widget/LinearLayout;->addView(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V
    invoke-virtual {v5, v0, v4}, Landroid/widget/FrameLayout;->addView(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V
    invoke-direct {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->attachOverlay()V
    invoke-direct {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->showControls()V
    new-instance v0, Landroid/os/Handler;
    invoke-static {}, Landroid/os/Looper;->getMainLooper()Landroid/os/Looper;
    move-result-object v1
    invoke-direct {v0, v1}, Landroid/os/Handler;-><init>(Landroid/os/Looper;)V
    iput-object v0, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->handler:Landroid/os/Handler;
    const-wide/16 v1, 0xc8
    invoke-virtual {v0, p0, v1, v2}, Landroid/os/Handler;->postDelayed(Ljava/lang/Runnable;J)Z
    return-void
.end method

.method protected onResume()V
    .locals 0
    invoke-super {p0}, Landroid/app/NativeActivity;->onResume()V
    invoke-direct {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->initDisplayMetrics()V
    invoke-direct {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->showControls()V
    return-void
.end method

# No onPause/onDestroy overlay removal: same-window overlay stays
# attached for the activity's life, like ZaRust; detaching drops
# every button's grab listener permanently (attach-state listener
# unregisters itself on detach).

.method public onWindowFocusChanged(Z)V
    .locals 0
    invoke-super {p0, p1}, Landroid/app/NativeActivity;->onWindowFocusChanged(Z)V
    if-eqz p1, :cond_0
    invoke-static {p0}, Lnet/kdt/pojavlaunch/Tools;->setFullscreen(Landroid/app/Activity;)V
    invoke-direct {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->applyNotch()V
    invoke-direct {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->initDisplayMetrics()V
    invoke-direct {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->showControls()V
    :cond_0
    return-void
.end method

.method public onClickedMenu()V
    .locals 0
    return-void
.end method

.method public dispatchKeyEvent(Landroid/view/KeyEvent;)Z
    .locals 2
    invoke-virtual {p1}, Landroid/view/KeyEvent;->getKeyCode()I
    move-result v0
    const/4 v1, 0x4
    if-ne v0, v1, :cond_0
    invoke-virtual {p1}, Landroid/view/KeyEvent;->getAction()I
    move-result v0
    const/4 v1, 0x1
    if-ne v0, v1, :cond_1
    const/16 v0, 0x100
    invoke-static {v0}, Lorg/lwjgl/glfw/CallbackBridge;->sendKeyPress(I)V
    :cond_1
    const/4 v0, 0x1
    return v0
    :cond_0
    invoke-super {p0, p1}, Landroid/app/NativeActivity;->dispatchKeyEvent(Landroid/view/KeyEvent;)Z
    move-result v0
    return v0
.end method

.method public run()V
    .locals 6
    :try_start_0
    invoke-virtual {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->getFilesDir()Ljava/io/File;
    move-result-object v0
    new-instance v1, Ljava/io/File;
    const-string v2, "progress.txt"
    invoke-direct {v1, v0, v2}, Ljava/io/File;-><init>(Ljava/io/File;Ljava/lang/String;)V
    invoke-virtual {v1}, Ljava/io/File;->exists()Z
    move-result v0
    if-eqz v0, :cond_2
    new-instance v0, Ljava/io/BufferedReader;
    new-instance v2, Ljava/io/FileReader;
    invoke-direct {v2, v1}, Ljava/io/FileReader;-><init>(Ljava/io/File;)V
    invoke-direct {v0, v2}, Ljava/io/BufferedReader;-><init>(Ljava/io/Reader;)V
    invoke-virtual {v0}, Ljava/io/BufferedReader;->readLine()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0}, Ljava/io/BufferedReader;->readLine()Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0}, Ljava/io/BufferedReader;->close()V
    if-eqz v1, :cond_2
    const-string v0, "DONE"
    invoke-virtual {v0, v1}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v0
    if-eqz v0, :cond_0
    const/4 v0, 0x1
    iput-boolean v0, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->progressDone:Z
    iget-object v0, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->progressBox:Landroid/widget/LinearLayout;
    const/16 v1, 0x8
    invoke-virtual {v0, v1}, Landroid/widget/LinearLayout;->setVisibility(I)V
    invoke-direct {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->showControls()V
    goto :goto_0
    :cond_0
    iget-object v0, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->progressBox:Landroid/widget/LinearLayout;
    const/4 v3, 0x0
    invoke-virtual {v0, v3}, Landroid/widget/LinearLayout;->setVisibility(I)V
    iget-object v0, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->progressText:Landroid/widget/TextView;
    invoke-virtual {v0, v1}, Landroid/widget/TextView;->setText(Ljava/lang/CharSequence;)V
    if-eqz v2, :cond_2
    invoke-virtual {v2}, Ljava/lang/String;->trim()Ljava/lang/String;
    move-result-object v2
    invoke-static {v2}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I
    move-result v2
    iget-object v0, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->progressBar:Landroid/widget/ProgressBar;
    invoke-virtual {v0, v2}, Landroid/widget/ProgressBar;->setProgress(I)V
    :try_end_0
    .catch Ljava/lang/Exception; {:try_start_0 .. :try_end_0} :catch_0
    goto :goto_0
    :catch_0
    move-exception v0
    :goto_0
    :cond_2
    invoke-direct {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->showControls()V
    iget v0, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->tickCount:I
    add-int/lit8 v0, v0, 0x1
    iput v0, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->tickCount:I
    const/16 v1, 0x19
    rem-int/2addr v0, v1
    if-nez v0, :cond_nolog
    invoke-direct {p0}, Lnet/kdt/pojavlaunch/HorizonActivity;->logOverlay()V
    :cond_nolog
    iget-object v0, p0, Lnet/kdt/pojavlaunch/HorizonActivity;->handler:Landroid/os/Handler;
    const-wide/16 v1, 0xc8
    invoke-virtual {v0, p0, v1, v2}, Landroid/os/Handler;->postDelayed(Ljava/lang/Runnable;J)Z
    return-void
.end method
"""


def patch_grab_visibility(decoded):
    path = find_smali(decoded, "org/lwjgl/glfw/CallbackBridge.smali")
    text = open(path, encoding="utf-8").read()
    old = ".method private static onGrabStateChanged(Z)V"
    new = ".method public static onGrabStateChanged(Z)V"
    if new in text:
        print("patch-reborn: onGrabStateChanged already public")
        return
    if text.count(old) != 1:
        fail(f"CallbackBridge onGrabStateChanged found {text.count(old)} times")
    open(path, "w", encoding="utf-8").write(text.replace(old, new, 1))
    print("patch-reborn: CallbackBridge.onGrabStateChanged public (glue)")
    count("grab_visibility")


def write_horizon_activity(decoded):
    # Sparsest dex root, not beside MainActivity (classes2 is at
    # 65407/65535 method refs; the activity glue would risk it).
    dest = write_glue_class(decoded,
                            "net/kdt/pojavlaunch/HorizonActivity.smali",
                            HORIZON_ACTIVITY_SMALI)
    print(f"patch-reborn: HorizonActivity glue written: {dest}")
    dest = write_glue_class(decoded,
                            "net/kdt/pojavlaunch/HorizonControlLayout.smali",
                            HORIZON_CONTROL_LAYOUT_SMALI)
    print(f"patch-reborn: HorizonControlLayout glue written: {dest}")
    count("horizon_activity_glue")


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--decoded", required=True, help="apktool-decoded Reborn tree")
    ap.add_argument("--lib", required=True, help="libminecraft.so from build-apk")
    ap.add_argument("--facts", required=True, help="horizon-facts-26.4.1.zip")
    ap.add_argument("--version-code", required=True, type=int)
    ap.add_argument("--version-name", required=True)
    ap.add_argument("--report", help="write a JSON patch report here")
    args = ap.parse_args()

    if not os.path.isdir(args.decoded):
        fail(f"decoded tree missing: {args.decoded}")
    patch_manifest(args.decoded, args.version_code, args.version_name)
    patch_tier1(args.decoded)
    patch_splash(args.decoded)
    patch_boot_native_loads(args.decoded)
    patch_horizon_version(args.decoded)
    patch_horizon_platform(args.decoded)
    patch_java_remnants_gone(args.decoded)
    patch_version_icon(args.decoded)
    write_horizon_activity(args.decoded)
    patch_grab_visibility(args.decoded)
    strip_and_plant(args.decoded, args.lib, args.facts)

    if report["warnings"]:
        print("patch-reborn: remaining gaps (not claimed fixed):")
        for w in report["warnings"]:
            print(f"  - {w}")
    if args.report:
        with open(args.report, "w", encoding="utf-8") as fh:
            json.dump(report, fh, indent=2)
    print("patch-reborn: OK")


if __name__ == "__main__":
    main()
