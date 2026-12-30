#!/usr/bin/env python3
"""Plant libminecraft.so (our Horizon desktop port) into the Reborn APK.

Input is an apktool-decoded Zalith Reborn 1.4.4.0-TOWO tree (the exact
file audited 2026-12-30, sha256 29d9a74e...48f8e; fetch-reborn.py pins
it). Every pattern below comes from that audit; if a pattern is not
found exactly as audited, this script fails HARD instead of guessing.
It is idempotent: running it on an already-patched tree verifies and
succeeds without duplicating anything.

What it does, in order:

1. Manifest: package com.movtery.zalithlauncher -> com.mojang, with the
   custom DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION and every provider
   authority renamed to match (audit section 6 list). Application label
   "Zalith Reborn" (literal) -> "Minecraft"; icon/roundIcon ->
   @drawable/ic_launcher_minecraft (our own vector icon from
   app/res/drawable/ic_launcher.xml; Ben's personal icon image is NOT
   committed to the public repo). SplashActivity stays the
   MAIN/LAUNCHER entry, the Reborn menu is untouched. A new
   android.app.NativeActivity is added in process :game (same process
   the Java game used, so the shell's process-exit on game end cannot
   kill the :launcher menu process), launchMode singleTask,
   sensorLandscape, configChanges keyboard|keyboardHidden|navigation|
   orientation|screenLayout|screenSize|smallestScreenSize (= 0xdf0,
   copied from the original MainActivity), framework fullscreen theme
   (not AppCompat), meta-data android.app.lib_name=minecraft.
   hasCode must stay absent/true: the menu dex stays, so the old
   hasCode="false" shell manifest rule does NOT apply here.
   versionCode/versionName are set from --version-code/--version-name.

2. Resources branding (what apktool resources allow): in res/**/*.xml
   text, "Zalith Reborn"/"ZalithReborn"/"Zalith"/"PojavLauncher" ->
   "Minecraft" and the old authority prefix -> com.mojang (covers the
   storageProviderAuthorities string). Resource key names and file
   names are internal and left alone.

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

5. Plain-string branding in smali: const-string "Zalith Reborn" /
   "ZalithReborn" -> "Minecraft" (classes2 plain strings, audit
   section 6), and const-string authorities with the old package
   prefix -> com.mojang. StringFog-encrypted strings in classes.dex
   (splash title, InfoCenter.replaceName %s, getLauncherHome folder)
   cannot be rewritten as plain text; one strict best-effort is made
   for InfoCenter.replaceName (exactly one StringFog decrypt call in
   that method -> const-string "Minecraft"), anything else is counted
   and reported as a remaining branding gap, never silently claimed.
   Internal class/package names (com.movtery.*, net.kdt.*) are not
   user-visible and are NOT renamed.

6. Strip the Java runtime (audit section 5): assets/components/**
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

7. Plant the engine: lib/arm64-v8a/libminecraft.so (verified ELF64
   little-endian AArch64) and assets/horizon-facts-26.4.1.zip (the
   shell reads its facts archive from the host APK's assets).

Folder note: the engine's user folder is hardcoded in the shell to
/storage/emulated/0/games/com.mojang (MANAGE_EXTERNAL_STORAGE is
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

OLD_PACKAGE = "com.movtery.zalithlauncher"
NEW_PACKAGE = "com.mojang"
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
    if package not in (OLD_PACKAGE, NEW_PACKAGE):
        fail(f"manifest package is {package!r}, expected {OLD_PACKAGE!r} (audited file)")
    root.set("package", NEW_PACKAGE)
    root.set(a("versionCode"), str(version_code))
    root.set(a("versionName"), version_name)
    count("manifest_package_renamed", 1 if package == OLD_PACKAGE else 0)

    # Custom permission + uses-permission + provider authorities ONLY.
    # Component class names (activity/service/receiver/application
    # android:name = com.movtery.../net.kdt...) must NOT be renamed:
    # the dex classes keep their names, renaming the manifest entry
    # would point at a class that does not exist.
    renamed = 0
    for elem in root.iter():
        attrs = []
        if elem.tag in ("permission", "uses-permission", "uses-permission-sdk-23"):
            attrs.append("name")
        if elem.tag == "provider":
            attrs.append("authorities")
        for attr in attrs:
            value = elem.get(a(attr))
            if value and value.startswith(OLD_PACKAGE + "."):
                elem.set(a(attr), NEW_PACKAGE + value[len(OLD_PACKAGE):])
                renamed += 1
    count("manifest_authority_permission_renames", renamed)

    app = root.find("application")
    if app is None:
        fail("manifest has no <application>")
    label = app.get(a("label"))
    if label not in ("Zalith Reborn", "Minecraft"):
        fail(f"application label is {label!r}, expected 'Zalith Reborn' (audited literal)")
    app.set(a("label"), "Minecraft")
    app.set(a("icon"), "@drawable/ic_launcher_minecraft")
    app.set(a("roundIcon"), "@drawable/ic_launcher_minecraft")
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
    act.set(a("label"), "Minecraft")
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
    print(f"patch-reborn: manifest package={NEW_PACKAGE} label=Minecraft "
          f"versionCode={version_code} versionName={version_name} "
          f"authority/permission renames={renamed}")

    # apktool.yml: keep package/version in sync if present.
    yml = os.path.join(decoded, "apktool.yml")
    if os.path.isfile(yml):
        ytext = open(yml, encoding="utf-8").read()
        ytext = ytext.replace(OLD_PACKAGE, NEW_PACKAGE)
        ytext = re.sub(r"(versionCode:\s*)'?\d+'?", rf"\g<1>'{version_code}'", ytext)
        ytext = re.sub(r"(versionName:\s*).+", rf"\g<1>{version_name}", ytext)
        open(yml, "w", encoding="utf-8").write(ytext)
        print("patch-reborn: apktool.yml package/version synced")


# ---------------------------------------------------------------- resources
def patch_resources(decoded, icon_xml):
    res_dir = os.path.join(decoded, "res")
    if not os.path.isdir(res_dir):
        fail(f"decoded res/ missing: {res_dir}")
    if not os.path.isfile(icon_xml):
        fail(f"icon source missing: {icon_xml}")
    drawable = os.path.join(res_dir, "drawable")
    os.makedirs(drawable, exist_ok=True)
    shutil.copyfile(icon_xml, os.path.join(drawable, "ic_launcher_minecraft.xml"))
    print("patch-reborn: icon res/drawable/ic_launcher_minecraft.xml "
          "(project vector icon; Ben's personal icon not committed)")

    rules = [
        (OLD_PACKAGE + ".", NEW_PACKAGE + "."),
        ("Zalith Reborn", "Minecraft"),
        ("ZalithReborn", "Minecraft"),
        ("PojavLauncher", "Minecraft"),
        ("Zalith", "Minecraft"),
    ]
    total = 0
    for dirpath, _dirs, files in os.walk(res_dir):
        # Branding text lives in values*/ strings. Layout/drawable XML
        # can carry custom-view class names; only the authority prefix
        # rule is safe there, the Zalith/Pojav text rules are not.
        in_values = os.path.basename(dirpath).startswith("values")
        for name in files:
            if not name.endswith(".xml"):
                continue
            path = os.path.join(dirpath, name)
            text = open(path, encoding="utf-8", errors="replace").read()
            new = text
            for old, repl in (rules if in_values else rules[:1]):
                hits = new.count(old)
                if hits:
                    # Never rewrite resource key/file names: only text
                    # content and attribute values carry these strings in
                    # values/*.xml; layout ids use @+id/ names without
                    # spaces or the old package prefix.
                    new = new.replace(old, repl)
                    total += hits
            if new != text:
                open(path, "w", encoding="utf-8").write(new)
    count("resource_branding_replacements", total)
    print(f"patch-reborn: resource branding replacements={total}")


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

def patch_smali_strings(decoded):
    branding = authority = 0
    for entry in sorted(os.listdir(decoded)):
        if not entry.startswith("smali"):
            continue
        for dirpath, _dirs, files in os.walk(os.path.join(decoded, entry)):
            for name in files:
                if not name.endswith(".smali"):
                    continue
                path = os.path.join(dirpath, name)
                text = open(path, encoding="utf-8", errors="replace").read()
                new_lines = []
                changed = False
                for line in text.splitlines(keepends=True):
                    if "const-string" in line:
                        new = line.replace('"Zalith Reborn"', '"Minecraft"')
                        new = new.replace("ZalithReborn", "Minecraft")
                        for suffix in AUTHORITY_SUFFIXES:
                            new = new.replace(
                                f'"{OLD_PACKAGE}{suffix}"',
                                f'"{NEW_PACKAGE}{suffix}"')
                        if new != line:
                            branding += line.count("Zalith")
                            authority += line.count(OLD_PACKAGE)
                            line = new
                            changed = True
                    new_lines.append(line)
                if changed:
                    open(path, "w", encoding="utf-8").write("".join(new_lines))
    count("smali_branding_const_strings", branding)
    count("smali_authority_const_strings", authority)
    print(f"patch-reborn: smali const-string branding hits={branding} "
          f"authority hits={authority}")


def patch_infoncenter_best_effort(decoded):
    """InfoCenter.replaceName: %s -> StringFog 'Zalith Reborn'.

    Strict best-effort only: exactly one InfoCenter.smali, exactly one
    replaceName method, exactly one StringFog decrypt invoke in it.
    Anything else is a reported gap (StringFog strings stay), never a
    guessed rewrite and never a hard failure of the whole build.
    """
    hits = []
    for entry in sorted(os.listdir(decoded)):
        if entry.startswith("smali"):
            for dirpath, _dirs, files in os.walk(os.path.join(decoded, entry)):
                if "InfoCenter.smali" in files:
                    hits.append(os.path.join(dirpath, "InfoCenter.smali"))
    if len(hits) != 1:
        warn(f"InfoCenter.smali found {len(hits)} times; StringFog %s branding "
             "left as-is (splash/about may still say Zalith Reborn)")
        return
    path = hits[0]
    text = open(path, encoding="utf-8").read()
    lines = text.splitlines(keepends=True)
    for start, end, header, body in split_methods(text):
        if not re.match(r"\.method .* replaceName\(.*\)Ljava/lang/String;$", header):
            continue
        body_text = "".join(body)
        if "reborn-direct" in body_text:
            print("patch-reborn: InfoCenter.replaceName already patched")
            return
        decrypts = [i for i, l in enumerate(body) if "StringFog;->decrypt" in l]
        if len(decrypts) != 1:
            warn(f"InfoCenter.replaceName has {len(decrypts)} StringFog decrypt "
                 "calls; %s branding left as-is")
            return
        i = decrypts[0]
        # The decrypt result register is taken by the following
        # move-result-object; replace the pair with a const-string into
        # the same register.
        if i + 1 >= len(body) or "move-result-object" not in body[i + 1]:
            warn("InfoCenter.replaceName decrypt not followed by "
                 "move-result-object; %s branding left as-is")
            return
        reg = body[i + 1].strip().split()[-1]
        body[i:i + 2] = [
            "    # reborn-direct: %s branding is Minecraft, not StringFog text\n",
            f'    const-string {reg}, "Minecraft"\n',
        ]
        lines[start + 1:end] = body
        open(path, "w", encoding="utf-8").write("".join(lines))
        count("infocenter_replacename")
        print("patch-reborn: InfoCenter.replaceName StringFog -> \"Minecraft\"")
        return
    warn("InfoCenter.replaceName method not found; %s branding left as-is")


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
    ap.add_argument("--icon", required=True, help="app/res/drawable/ic_launcher.xml")
    ap.add_argument("--version-code", required=True, type=int)
    ap.add_argument("--version-name", required=True)
    ap.add_argument("--report", help="write a JSON patch report here")
    args = ap.parse_args()

    if not os.path.isdir(args.decoded):
        fail(f"decoded tree missing: {args.decoded}")
    patch_manifest(args.decoded, args.version_code, args.version_name)
    patch_resources(args.decoded, args.icon)
    patch_tier1(args.decoded)
    patch_splash(args.decoded)
    patch_smali_strings(args.decoded)
    patch_infoncenter_best_effort(args.decoded)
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
