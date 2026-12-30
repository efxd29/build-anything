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
   untouched. A new android.app.NativeActivity is added in process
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
   startActivity(new Intent(this, NativeActivity.class)). This cuts
   every Java gate in one method (empty account -> login, unselected
   version, renderer plugin, Java Minecraft download, mod check, JRE)
   while the Play button and menu stay byte-identical. Original method
   annotations (EventBus @Subscribe) are preserved. No finish(): the
   menu process (:launcher) stays alive behind the :game process, and
   the shell exits its own process when the game ends, so Play can be
   pressed again into a fresh :game process.
   Known consequence (audit): menu Microsoft login no longer gates
   Play, and there is no token hand-off from menu login to the engine
   in this APK; the shell inside libminecraft.so does its own
   login -> Mojang download -> game flow.

4. Splash unpack gate (audit section 4, the main stripping trap):
   SplashActivity.initItems() built the install list from
   Components.entries + Jre.entries; with assets/components/** gone
   that list must be empty or the splash can stick before toMain().
   The body is replaced with assigning an empty list to the same
   field(s) the original assigned (discovered from its iput-object
   instructions; ArrayList fields get a new ArrayList, List fields
   Collections.emptyList()). Whether a 0-item adapter then advances
   to the menu is UNPROVEN until Ben's phone test.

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
   versionsHome/"Horizon 26.4.1"/"Horizon 26.4.1.json" exists
   (minimal vanilla-shaped version json, id 26.4.1). The original
   list then shows Horizon 26.4.1 as an installed, selectable
   version, and Play (Tier 1) runs the embedded engine. Written
   only when missing; failures are swallowed so refresh never dies.

6. Plant the engine: lib/arm64-v8a/libminecraft.so (verified ELF64
   little-endian AArch64) and assets/horizon-facts-26.4.1.zip (the
   shell reads its facts archive from the host APK's assets).

Folder note: the engine's user folder is hardcoded in the shell to
/storage/emulated/0/games/com.movtery.zalithlauncher (MANAGE_EXTERNAL_STORAGE is
already declared by Reborn; the grant is manual in Android Settings).
The Reborn menu's own home folder (ZalithReborn under app storage) is
NOT moved by this patch; menu and engine do not share a folder yet.
"""
import argparse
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

    native = activities.get("android.app.NativeActivity", [])
    if len(native) > 1:
        fail(f"{len(native)} NativeActivity declarations; expected at most one")
    if native:
        act = native[0]
        print("patch-reborn: NativeActivity already declared (idempotent re-run)")
    else:
        act = ET.SubElement(app, "activity")
        count("native_activity_added")
    act.set(a("name"), "android.app.NativeActivity")
    act.set(a("label"), "Zalith Reborn")
    act.set(a("process"), ":game")
    act.set(a("exported"), "false")
    act.set(a("launchMode"), "singleTask")
    act.set(a("screenOrientation"), "sensorLandscape")
    act.set(a("configChanges"), CONFIG_CHANGES_0XDF0)
    act.set(a("windowSoftInputMode"), "adjustResize")
    act.set(a("theme"), "@android:style/Theme.Black.NoTitleBar.Fullscreen")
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
            "    const-class v1, Landroid/app/NativeActivity;\n",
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
    # Audited shape (run 52659146375 failure): items is a final List
    # field filled via List.add in initItems (never iput-assigned), and
    # initItems ends by constructing InstallableAdapter(items, lambda)
    # into the installableAdapter field. onCreate then requires that
    # adapter, and the Agree button calls adapter.startAllTasks(),
    # whose empty-list path never fires onAllTasksCompleted -- so an
    # empty list alone would stick on the splash. Keep the adapter
    # construction, drop only the Components/Jre filling loops, and
    # make startAllTasks complete immediately when empty.
    path = find_smali(
        decoded, "com/movtery/zalithlauncher/ui/activity/SplashActivity.smali")

    def body(annotations, original):
        items = re.search(
            r"iget-object\s+\w+,\s*p0,\s*"
            r"(Lcom/movtery/zalithlauncher/ui/activity/SplashActivity;"
            r"->[\w$]+:Ljava/util/List;)", original)
        adapter = re.search(
            r"iput-object\s+\w+,\s*p0,\s*"
            r"(Lcom/movtery/zalithlauncher/ui/activity/SplashActivity;"
            r"->[\w$]+:Lcom/movtery/zalithlauncher/ui/activity/"
            r"InstallableAdapter;)", original)
        lam = re.search(
            r"new-instance\s+\w+,\s*"
            r"(Lcom/movtery/zalithlauncher/ui/activity/"
            r"SplashActivity\$\$ExternalSyntheticLambda\d+;)", original)
        if not (items and adapter and lam):
            fail("splash initItems: audited items/adapter/lambda shape "
                 f"not found (items={bool(items)} adapter={bool(adapter)} "
                 f"lambda={bool(lam)}); refusing to patch a different build")
        print(f"patch-reborn: splash items={items.group(1)} "
              f"adapter={adapter.group(1)} lambda={lam.group(1)}")
        return [
            "    .locals 3\n", *annotations,
            "    # reborn-direct: empty install list (no JRE/LWJGL assets),\n",
            "    # adapter still constructed exactly as the original tail.\n",
            f"    iget-object v0, p0, {items.group(1)}\n",
            "    invoke-interface {v0}, Ljava/util/List;->clear()V\n",
            "    new-instance v0, Lcom/movtery/zalithlauncher/ui/activity/"
            "InstallableAdapter;\n",
            f"    iget-object v1, p0, {items.group(1)}\n",
            f"    new-instance v2, {lam.group(1)}\n",
            f"    invoke-direct {{v2, p0}}, {lam.group(1)}"
            "-><init>(Lcom/movtery/zalithlauncher/ui/activity/"
            "SplashActivity;)V\n",
            "    invoke-direct {v0, v1, v2}, "
            "Lcom/movtery/zalithlauncher/ui/activity/InstallableAdapter;"
            "-><init>(Ljava/util/List;Lcom/movtery/zalithlauncher/ui/"
            "activity/InstallableAdapter$TaskCompletionListener;)V\n",
            f"    iput-object v0, p0, {adapter.group(1)}\n",
            "    return-void\n",
        ]

    replace_method(
        path,
        r"\.method .* initItems\(\)V$",
        ["Components;", "Jre;", "UnpackComponentsTask", "UnpackJreTask"],
        body,
        "splash SplashActivity.initItems",
    )

    # Empty adapter must complete: prepend an isEmpty check to
    # startAllTasks that fires the listener (toMain) and returns.
    apath = find_smali(
        decoded,
        "com/movtery/zalithlauncher/ui/activity/InstallableAdapter.smali")
    text = open(apath, encoding="utf-8").read()
    if "reborn-direct empty-complete" in text:
        print("patch-reborn: adapter startAllTasks already patched")
        return
    lines = text.splitlines(keepends=True)
    for start, end, header, mbody in split_methods(text):
        if re.match(r"\.method .* startAllTasks\(\)V$", header):
            body_text = "".join(mbody)
            if "InstallableItem;->isFinished" not in body_text:
                fail("adapter startAllTasks: audited marker missing")
            insert_at = start + 1
            while insert_at < end and ".locals" not in lines[insert_at]:
                insert_at += 1
            guard = [
                "    # reborn-direct empty-complete: no install tasks,\n",
                "    # fire completion so splash advances to the menu.\n",
                "    iget-object v0, p0, Lcom/movtery/zalithlauncher/ui/"
                "activity/InstallableAdapter;->items:Ljava/util/List;\n",
                "    invoke-interface {v0}, Ljava/util/List;->isEmpty()Z\n",
                "    move-result v0\n",
                "    if-eqz v0, :reborn_direct_not_empty\n",
                "    iget-object v0, p0, Lcom/movtery/zalithlauncher/ui/"
                "activity/InstallableAdapter;->listener:Lcom/movtery/"
                "zalithlauncher/ui/activity/"
                "InstallableAdapter$TaskCompletionListener;\n",
                "    invoke-interface {v0}, Lcom/movtery/zalithlauncher/"
                "ui/activity/InstallableAdapter$TaskCompletionListener;"
                "->onAllTasksCompleted()V\n",
                "    return-void\n",
                "    :reborn_direct_not_empty\n",
            ]
            lines[insert_at + 1:insert_at + 1] = guard
            open(apath, "w", encoding="utf-8").write("".join(lines))
            print("patch-reborn: adapter startAllTasks empty-complete patched")
            count("adapter_startAllTasks")
            return
    fail("adapter startAllTasks: method not found")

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
HORIZON_VERSION_NAME = "Horizon 26.4.1"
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
    # v3..v6 are free here (reused by the listing loop afterwards).
    # Smali const-string needs a double-quoted literal; json.dumps
    # produces exactly that, with the JSON's own quotes backslash-escaped.
    horizon_version_json_literal = json.dumps(HORIZON_VERSION_JSON)
    inject = anchor + f"""
    # reborn-direct horizon-version: register the embedded Horizon
    # nightly as an installed version before the original listing.
    :reborn_direct_horizon_try_start
    new-instance v3, Ljava/io/File;
    const-string v4, "{HORIZON_VERSION_NAME}"
    invoke-direct {{v3, v1, v4}}, Ljava/io/File;-><init>(Ljava/lang/String;Ljava/lang/String;)V
    invoke-virtual {{v3}}, Ljava/io/File;->mkdirs()Z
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
          f"({HORIZON_VERSION_NAME})")
    count("horizon_version_registration")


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
