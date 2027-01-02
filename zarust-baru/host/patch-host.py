#!/usr/bin/env python3
"""Patch a clean Zalith Launcher 2 checkout (2.9.3, pin
a82ffd63b77cac3803132b953c574f49bc32d793) into the ZaRust-baru host.

Pattern-based and idempotent: every required pattern must be found
(or its already-patched form present on a re-run), otherwise this
script fails hard instead of guessing. It never edits the engine
crate; CI places libminecraft.so + facts via --lib/--facts here or
beforehand.

What it does, and nothing else:
  * applicationId com.zarust.launcher (+ original ".debug" build-type
    suffix = com.zarust.launcher.debug, installs over the old ZaRust
    with the same signing key), versionCode 202000+<run>,
    versionName 2.9.3-zarust-baru.<run>, app name ZaRust.
  * debug signing rewired to zarust.jks (original ZaRust key, placed
    by CI next to the module build file, alias "zarust", password
    from env ZARUST_KEYSTORE_PASSWORD; gradle fails hard if absent).
  * Java game runtime removed: assets/components, assets/runtimes
    (JRE + JNA), assets/app_runtime/lwjgl, LWJGL native AARs in
    libs/, the ndkBuild externalNativeBuild block (pojavexec /
    renderer) and any pojavexec/renderer .so already in the tree.
    The mergeAssets component-manifest writer is neutralised because
    the components it inventories no longer exist.
  * HorizonGameActivity.kt added (NativeActivity, lib_name
    "minecraft", process ":game", manifest attributes copied from
    the original VMActivity entry, fullscreen immersive + cutout).
    Overlay: the original GameScreen call-site is extracted from the
    host source; it is only attached verbatim if every argument is
    self-contained (literal / this / applicationContext). In
    practice its arguments are VMActivity/GameHandler state that
    does not exist in a NativeActivity, so the fallback attaches
    the original ControlBoxLayout with the original
    assets/default_layout.json. That gap is printed, never hidden:
    overlay buttons render original, their input is NOT wired to
    the engine yet, and none of it is phone-proven.
  * Play seam: in Zalith 2.9.3 the Play path is
    GameLaunchFlow -> runGame() and runGame() itself lives at the
    bottom of VMActivity.kt, building
    Intent(context, VMActivity::class.java). That exact intent
    inside runGame() is redirected to HorizonGameActivity, as is
    any VMActivity launch reference elsewhere. runGame() missing
    or not redirected = fail. runJar() is left original (Java
    runtime is removed, so it cannot run; it is not Play).
"""
import argparse
import json
import os
import re
import shutil
import sys

ZL2_PIN = "a82ffd63b77cac3803132b953c574f49bc32d793"
APP_ID = "com.zarust.launcher"
MARKER = ".zarust-baru-host.json"
log_lines = []


def log(msg):
    log_lines.append(msg)
    print(f"patch-host: {msg}")


def fail(msg):
    sys.exit(f"patch-host: FAIL {msg}")


def read(path):
    with open(path, encoding="utf-8", errors="strict") as f:
        return f.read()


def write(path, text):
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)


def replace_required(path, text, old, new, what):
    """Replace old->new; ok if new already present (idempotent)."""
    if old in text:
        log(f"{what}: patched in {os.path.basename(path)}")
        return text.replace(old, new)
    if new in text:
        log(f"{what}: already patched in {os.path.basename(path)}")
        return text
    fail(f"pattern not found for {what} in {path}: {old[:120]!r}")


def replace_regex_required(path, text, pattern, repl, what, flags=0):
    if re.search(pattern, text, flags):
        log(f"{what}: patched in {os.path.basename(path)}")
        return re.sub(pattern, repl, text, flags=flags)
    fail(f"pattern not found for {what} in {path}: /{pattern[:120]}/")


# ---------------------------------------------------------------- gradle
def patch_gradle_properties(module, run):
    path = os.path.join(module, "gradle.properties")
    if not os.path.isfile(path):
        fail(f"missing {path}")
    text = read(path)
    wanted = {
        "launcher_name": "ZaRust",
        "launcher_app_name": "ZaRust",
        "launcher_short_name": "ZaRust",
        "launcher_version_code": str(202000 + run),
        "launcher_version_name": f"2.9.3-zarust-baru.{run}",
    }
    for key, value in wanted.items():
        pattern = rf"(?m)^{re.escape(key)}=.*$"
        if not re.search(pattern, text):
            fail(f"gradle.properties key {key} not found in {path}")
        text = re.sub(pattern, f"{key}={value}", text)
        log(f"gradle.properties {key}={value}")
    write(path, text)


def patch_build_gradle(module):
    path = os.path.join(module, "build.gradle.kts")
    if not os.path.isfile(path):
        fail(f"missing {path}")
    text = read(path)

    # applicationId: original is `applicationId = zalithPackageName`
    # plus `applicationIdSuffix = ".v2"`; debug adds ".debug".
    text = replace_required(
        path, text,
        "applicationId = zalithPackageName",
        f'applicationId = "{APP_ID}"',
        "applicationId")
    if 'applicationIdSuffix = ".v2"' in text:
        text = text.replace(
            '        applicationIdSuffix = ".v2"\n', "", 1)
        log('removed applicationIdSuffix ".v2" (debug ".debug" kept: '
            f"final {APP_ID}.debug)")
    elif f'applicationId = "{APP_ID}"' in text:
        log('applicationIdSuffix ".v2" already removed')
    else:
        fail('applicationIdSuffix ".v2" pattern not found')
    if 'applicationIdSuffix = ".debug"' not in text:
        fail('debug applicationIdSuffix ".debug" not found; final '
             f"package would not be {APP_ID}.debug")

    # versionName must be exactly 2.9.3-zarust-baru.<run>: drop the
    # debug "-debug" suffix.
    if 'versionNameSuffix = "-debug"' in text:
        text = text.replace('            versionNameSuffix = "-debug"\n',
                            "", 1)
        log('removed debug versionNameSuffix "-debug"')
    else:
        log('debug versionNameSuffix already removed')

    # Signing: debugBuild -> original ZaRust key placed by CI.
    text = replace_required(
        path, text,
        'storeFile = file("zalith_launcher_debug.jks")',
        'storeFile = file("zarust.jks")',
        "debug signing keystore")
    text = replace_required(
        path, text,
        'keyAlias = "movtery_zalith_debug"',
        'keyAlias = "zarust"',
        "debug signing alias")
    pw = ('System.getenv("ZARUST_KEYSTORE_PASSWORD") '
          '?: error("ZARUST_KEYSTORE_PASSWORD not set; refusing to '
          'sign ZaRust-baru without the original ZaRust key")')
    text = replace_required(
        path, text, "storePassword = defaultStorePassword",
        f"storePassword = {pw}", "debug store password from env")
    text = replace_required(
        path, text, "keyPassword = defaultKeyPassword",
        f"keyPassword = {pw}", "debug key password from env")

    # Java native runtime (pojavexec / renderer) is built through
    # ndkBuild; remove the whole externalNativeBuild block.
    block = re.compile(
        r"\n    externalNativeBuild \{\n"
        r"        ndkBuild \{\n"
        r"            path = file\(\"src/main/jni/Android\.mk\"\)\n"
        r"        \}\n"
        r"    \}\n")
    if block.search(text):
        text = block.sub(
            "\n    // zarust-baru: externalNativeBuild (Java "
            "pojavexec/renderer) removed;\n"
            "    // the engine is libminecraft.so in jniLibs.\n", text)
        log("externalNativeBuild ndkBuild block removed")
    elif "zarust-baru: externalNativeBuild" in text:
        log("externalNativeBuild already removed")
    else:
        fail("externalNativeBuild ndkBuild block pattern not found")

    # JNA (libjnidispatch.so) rides in through a dependency AAR,
    # not the tree, so deleting files cannot remove it. Exclude
    # every Java-runtime native from packaging; JNA classes stay
    # (host code may reference them at compile time, menu intact),
    # only the natives never enter the APK. Run #4 failed verify
    # on exactly lib/arm64-v8a/libjnidispatch.so.
    if "zarust-baru: Java runtime natives excluded" in text:
        log("packaging jniLibs excludes already present")
    else:
        anchor = ("    // zarust-baru: externalNativeBuild (Java "
                  "pojavexec/renderer) removed;\n"
                  "    // the engine is libminecraft.so in jniLibs.\n")
        if anchor not in text:
            fail("packaging excludes anchor not found")
        excludes = "".join(
            f'                "**/{n}",\n' for n in (
                "libjnidispatch.so", "libpojavexec.so",
                "librenderer.so", "libexithook.so", "liblwjgl*.so",
                "libjvm.so", "libjli.so"))
        text = text.replace(anchor, anchor + (
            "    // zarust-baru: Java runtime natives excluded "
            "(JNA/pojavexec/\n"
            "    // renderer/exithook/LWJGL/JVM never enter the APK)\n"
            "    packaging {\n"
            "        jniLibs {\n"
            "            excludes += listOf(\n"
            + excludes +
            "            )\n"
            "        }\n"
            "    }\n"), 1)
        log("packaging jniLibs excludes added "
            "(libjnidispatch/pojavexec/renderer/exithook/lwjgl/jvm)")

    # mergeAssets inventories assets/components + LWJGL + JNA, all
    # deleted below; neutralise that one call, keep the rest.
    text = replace_required(
        path, text, "writeComponentAssetManifests(assetsDir)",
        "// zarust-baru: Java components removed, no component "
        "asset manifests",
        "component asset manifest writer")
    write(path, text)


# ------------------------------------------------------------- deletions
def remove_tree(path, what):
    if os.path.isdir(path):
        shutil.rmtree(path)
        log(f"removed {what}: {path}")
    elif os.path.exists(path):
        os.remove(path)
        log(f"removed {what}: {path}")
    else:
        log(f"{what} already absent: {path}")


def remove_java_runtime(host, module):
    assets = os.path.join(module, "src/main/assets")
    for rel, what in [
        ("components", "assets/components (Java launcher/auth libs)"),
        ("runtimes", "assets/runtimes (JRE + JNA)"),
        ("app_runtime", "assets/app_runtime (LWJGL natives)"),
    ]:
        remove_tree(os.path.join(assets, rel), what)
    remove_tree(os.path.join(module, "src/main/jni"),
                "src/main/jni (pojavexec/renderer sources)")
    libs = os.path.join(module, "libs")
    if os.path.isdir(libs):
        for name in sorted(os.listdir(libs)):
            if re.match(r"lwjgl-.*\.aar$", name):
                os.remove(os.path.join(libs, name))
                log(f"removed LWJGL native AAR: libs/{name}")
    # Any pojavexec/renderer .so anywhere in the host tree.
    for root, _dirs, files in os.walk(host):
        if "/.git" in root:
            continue
        for name in files:
            if name in ("libpojavexec.so", "librenderer.so",
                        "libjnidispatch.so", "libexithook.so",
                        "libjvm.so", "libjli.so") or \
                    any(s in name for s in (
                        "pojavexec", "jnidispatch", "exithook",
                        "lwjgl")) and name.endswith(".so"):
                p = os.path.join(root, name)
                os.remove(p)
                log(f"removed Java runtime lib: {p}")


def patch_app_name_strings(module):
    res = os.path.join(module, "src/main/res")
    hits = 0
    if os.path.isdir(res):
        for root, _dirs, files in os.walk(res):
            for name in files:
                if name != "strings.xml":
                    continue
                path = os.path.join(root, name)
                text = read(path)
                new = re.sub(
                    r'(<string name="app_name"[^>]*>)[^<]*(</string>)',
                    r"\g<1>ZaRust\g<2>", text)
                if new != text:
                    write(path, new)
                    hits += 1
    log(f"app_name string set to ZaRust in {hits} strings.xml "
        "(0 is fine: manifest label comes from the "
        "launcher_name placeholder = ZaRust)")


# --------------------------------------------------------------- overlay
def extract_callsite(host, func):
    """First `func(` call outside its own definition file, with the
    balanced-parenthesis argument text. Returns (path, args) or
    (None, None)."""
    for root, _dirs, files in os.walk(host):
        if "/.git" in root:
            continue
        for name in sorted(files):
            if not name.endswith(".kt"):
                continue
            path = os.path.join(root, name)
            text = read(path)
            for m in re.finditer(rf"(?<![\w.]){func}\s*\(", text):
                # Skip the composable definition itself.
                before = text[max(0, m.start() - 40):m.start()]
                if re.search(r"fun\s+$", before):
                    continue
                start = m.end() - 1
                depth, i, in_str = 0, start, False
                while i < len(text):
                    c = text[i]
                    if in_str:
                        if c == '"' and text[i - 1] != "\\":
                            in_str = False
                    elif c == '"':
                        in_str = True
                    elif c == "(":
                        depth += 1
                    elif c == ")":
                        depth -= 1
                        if depth == 0:
                            return path, text[start + 1:i]
                    i += 1
                fail(f"unbalanced {func}( call in {path}")
    return None, None


def callsite_self_contained(args):
    """True only if every argument is a literal / this /
    applicationContext, i.e. attachable verbatim inside a
    NativeActivity. VMActivity state (viewModel, handler, surface,
    lambdas capturing them) is not."""
    if args is None:
        return False
    stripped = re.sub(r'"(?:[^"\\]|\\.)*"', '""', args)
    idents = set(re.findall(r"[A-Za-z_][A-Za-z0-9_]*", stripped))
    allowed = {"true", "false", "null", "this", "applicationContext",
               "Modifier", "fillMaxSize"}
    # Named-argument labels are not values; drop `label =`.
    labels = set(re.findall(r"([A-Za-z_][A-Za-z0-9_]*)\s*=(?!=)",
                            stripped))
    return idents - allowed - labels == set()


ACTIVITY_TEMPLATE = '''package com.movtery.zalithlauncher.ui.activities

// ZaRust-baru host seam, generated by zarust-baru/host/patch-host.py.
// Original Zalith Launcher 2 host; the game is the Horizon engine
// (libminecraft.so) in a NativeActivity instead of the Java VM.
// Overlay gap (honest): __OVERLAY_NOTE__

import android.app.NativeActivity
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.ViewModelStoreOwner
import androidx.lifecycle.setViewTreeLifecycleOwner
import androidx.lifecycle.setViewTreeViewModelStoreOwner
import androidx.savedstate.SavedStateRegistry
import androidx.savedstate.SavedStateRegistryController
import androidx.savedstate.SavedStateRegistryOwner
import androidx.savedstate.setViewTreeSavedStateRegistryOwner
__OVERLAY_IMPORTS__

class HorizonGameActivity : NativeActivity(), LifecycleOwner,
    ViewModelStoreOwner, SavedStateRegistryOwner {

    private val lifecycleRegistry = LifecycleRegistry(this)
    override val lifecycle: Lifecycle get() = lifecycleRegistry

    private val store = ViewModelStore()
    override val viewModelStore: ViewModelStore get() = store

    private val savedStateController =
        SavedStateRegistryController.create(this)
    override val savedStateRegistry: SavedStateRegistry
        get() = savedStateController.savedStateRegistry

    override fun onCreate(savedInstanceState: Bundle?) {
        savedStateController.performRestore(savedInstanceState)
        super.onCreate(savedInstanceState)
        lifecycleRegistry.currentState = Lifecycle.State.CREATED
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            window.attributes.layoutInDisplayCutoutMode =
                WindowManager.LayoutParams
                    .LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
        }
        hideSystemBars()
        val overlay = ComposeView(this).apply {
            setViewCompositionStrategy(
                ViewCompositionStrategy.DisposeOnViewTreeLifecycleDestroyed)
            setViewTreeLifecycleOwner(this@HorizonGameActivity)
            setViewTreeViewModelStoreOwner(this@HorizonGameActivity)
            setViewTreeSavedStateRegistryOwner(this@HorizonGameActivity)
            setContent {
__OVERLAY_BODY__
            }
        }
        addContentView(
            overlay,
            android.widget.FrameLayout.LayoutParams(
                android.widget.FrameLayout.LayoutParams.MATCH_PARENT,
                android.widget.FrameLayout.LayoutParams.MATCH_PARENT
            )
        )
    }

    private fun hideSystemBars() {
        WindowCompat.setDecorFitsSystemWindows(window, false)
        WindowInsetsControllerCompat(window, window.decorView).apply {
            hide(WindowInsetsCompat.Type.systemBars())
            systemBarsBehavior =
                WindowInsetsControllerCompat
                    .BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        }
    }

    override fun onStart() {
        super.onStart()
        lifecycleRegistry.currentState = Lifecycle.State.STARTED
    }

    override fun onResume() {
        super.onResume()
        lifecycleRegistry.currentState = Lifecycle.State.RESUMED
        hideSystemBars()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) hideSystemBars()
    }

    override fun onPause() {
        lifecycleRegistry.currentState = Lifecycle.State.STARTED
        super.onPause()
    }

    override fun onStop() {
        lifecycleRegistry.currentState = Lifecycle.State.CREATED
        super.onStop()
    }

    override fun onDestroy() {
        lifecycleRegistry.currentState = Lifecycle.State.DESTROYED
        store.clear()
        super.onDestroy()
    }
}
'''

CONTROLBOX_IMPORTS = """import androidx.compose.runtime.remember
import com.movtery.layer_controller.ControlBoxLayout
import com.movtery.layer_controller.observable.ObservableControlLayout
import kotlinx.serialization.json.Json"""

CONTROLBOX_BODY = """                // Original ControlBoxLayout + original
                // default_layout.json. EventHandler is the
                // original default (no-op): buttons render
                // original, input is not wired to the engine yet.
                val observedLayout = remember {
                    runCatching {
                        val text = assets.open("default_layout.json")
                            .bufferedReader().use { it.readText() }
                        val layout = Json { ignoreUnknownKeys = true }
                            .decodeFromString(
                                com.movtery.layer_controller.layout
                                    .ControlLayout.serializer(), text)
                        ObservableControlLayout(layout)
                    }.getOrNull()
                }
                ControlBoxLayout(
                    modifier = Modifier.fillMaxSize(),
                    observedLayout = observedLayout,
                    isCursorGrabbing = true,
                    checkOccupiedPointers = { false }
                ) {}"""


def write_activity(host, module):
    path, args = extract_callsite(host, "GameScreen")
    if path is None:
        fail("original GameScreen call-site not found in host source; "
             "refusing to invent an overlay")
    rel = os.path.relpath(path, host)
    if callsite_self_contained(args):
        note = (f"original GameScreen attached verbatim from its "
                f"call-site in {rel}; not phone-proven.")
        imports = ("import com.movtery.zalithlauncher.ui.screens.game"
                   ".GameScreen")
        body = "                GameScreen(" + args.strip() + ")"
        log(f"overlay: GameScreen call-site in {rel} is "
            "self-contained, attached verbatim")
    else:
        note = ("the original GameScreen call-site in " + rel +
                " takes VMActivity/GameHandler state that does not "
                "exist in a NativeActivity, so it cannot be "
                "attached verbatim; the original ControlBoxLayout "
                "with the original default_layout.json is attached "
                "instead. Overlay input is not wired to the engine "
                "and nothing here is phone-proven.")
        imports = CONTROLBOX_IMPORTS
        body = CONTROLBOX_BODY
        log(f"overlay GAP: GameScreen call-site in {rel} is not "
            "self-contained (VMActivity state); attaching original "
            "ControlBoxLayout + default_layout.json instead, input "
            "not wired to engine, not phone-proven")
    text = (ACTIVITY_TEMPLATE
            .replace("__OVERLAY_NOTE__", note)
            .replace("__OVERLAY_IMPORTS__", imports)
            .replace("__OVERLAY_BODY__", body))
    dest_dir = os.path.join(
        module, "src/main/java/com/movtery/zalithlauncher/ui/activities")
    if not os.path.isdir(dest_dir):
        fail(f"activities dir not found: {dest_dir}")
    dest = os.path.join(dest_dir, "HorizonGameActivity.kt")
    write(dest, text)
    log(f"wrote {dest}")
    return note


# -------------------------------------------------------------- manifest
def patch_manifest(module):
    path = os.path.join(module, "src/main/AndroidManifest.xml")
    if not os.path.isfile(path):
        fail(f"missing {path}")
    text = read(path)
    if "HorizonGameActivity" in text:
        log("manifest HorizonGameActivity entry already present")
        return
    vm = None
    for cand in re.finditer(
            r"(?P<indent>[ ]*)<activity\b(?P<body>.*?)\s*/>",
            text, re.DOTALL):
        if "VMActivity" in cand.group("body"):
            vm = cand
            break
    if vm is None:
        fail("VMActivity <activity> entry not found in manifest; "
             "cannot copy theme/orientation/configChanges from it")
    found_attrs = re.findall(
        r'android:[A-Za-z]+="[^"]*"', vm.group("body"))
    if not found_attrs:
        fail("VMActivity entry has no android: attributes to copy")
    attrs = "".join(
        f"            {a}\n" for a in found_attrs)
    # Copy original attrs, override name + process, force exported.
    attrs = re.sub(r'android:name="[^"]*"',
                   'android:name=".ui.activities.HorizonGameActivity"',
                   attrs)
    if 'android:process=' in attrs:
        attrs = re.sub(r'android:process="[^"]*"',
                       'android:process=":game"', attrs)
    else:
        attrs += '            android:process=":game"\n'
    if 'android:exported=' in attrs:
        attrs = re.sub(r'android:exported="[^"]*"',
                       'android:exported="false"', attrs)
    else:
        attrs += '            android:exported="false"\n'
    entry = (
        f"{vm.group('indent')}<activity\n{attrs}"
        f"{vm.group('indent')}    >\n"
        f"{vm.group('indent')}    <meta-data\n"
        f"{vm.group('indent')}        android:name=\"android.app.lib_name\"\n"
        f"{vm.group('indent')}        android:value=\"minecraft\" />\n"
        f"{vm.group('indent')}</activity>\n")
    text = text[:vm.end()] + "\n" + entry + text[vm.end():]
    write(path, text)
    log("manifest: HorizonGameActivity entry added (attrs copied "
        "from VMActivity, process :game, lib_name minecraft)")


# ------------------------------------------------------------- play seam
def patch_play_seam(host, module):
    # Real 2.9.3 Play path: GameLaunchFlow's final phase calls
    # runGame(context, version, account), and runGame() is defined
    # at the bottom of VMActivity.kt itself:
    #   val intent = Intent(context, VMActivity::class.java).apply {
    #       putExtra(INTENT_RUN_GAME, true) ... }
    #   context.startActivity(intent)
    # Redirect that intent, inside runGame() only. runJar() below
    # it keeps its original VMActivity intent (not Play; the Java
    # runtime is removed so it cannot execute anyway).
    vm_path = os.path.join(
        module, "src/main/java/com/movtery/zalithlauncher/ui"
                "/activities/VMActivity.kt")
    if not os.path.isfile(vm_path):
        fail(f"VMActivity.kt not found: {vm_path}")
    text = read(vm_path)
    m = re.search(r"(?m)^fun runGame\(", text)
    if not m:
        fail("play seam not found: fun runGame( missing in "
             "VMActivity.kt; refusing to ship a host whose Play "
             "still opens the Java VM")
    # runGame body ends where runJar begins (or EOF).
    end_m = re.search(r"(?m)^fun runJar\(", text[m.start():])
    end = m.start() + end_m.start() if end_m else len(text)
    body = text[m.start():end]
    if "Intent(context, HorizonGameActivity::class.java)" in body:
        log("play seam: runGame() already redirected to "
            "HorizonGameActivity")
    elif "Intent(context, VMActivity::class.java)" in body:
        body = body.replace(
            "Intent(context, VMActivity::class.java)",
            "Intent(context, HorizonGameActivity::class.java)", 1)
        write(vm_path, text[:m.start()] + body + text[end:])
        log("play seam: runGame() in VMActivity.kt -> "
            "HorizonGameActivity (Play no longer opens the Java VM)")
    else:
        fail("play seam not found: runGame() in VMActivity.kt has "
             "no Intent(context, VMActivity::class.java); refusing "
             "to guess the Play path")
    # Any other VMActivity launch reference outside VMActivity.kt
    # (none in 2.9.3) is redirected too; bare mentions stay.
    for root, _dirs, files in os.walk(host):
        if "/.git" in root:
            continue
        for name in sorted(files):
            if not name.endswith((".kt", ".java")):
                continue
            if name in ("VMActivity.kt", "HorizonGameActivity.kt"):
                continue
            path = os.path.join(root, name)
            text = read(path)
            new, n = re.subn(
                r"\bVMActivity(::class(?:\.java)?)",
                r"HorizonGameActivity\1", text)
            if n:
                write(path, new)
                log(f"play seam: {n} VMActivity launch reference(s) "
                    f"-> HorizonGameActivity in "
                    f"{os.path.relpath(path, host)}")


# ----------------------------------------------------------------- place
def place_engine(module, lib, facts):
    jni = os.path.join(module, "src/main/jniLibs/arm64-v8a")
    assets = os.path.join(module, "src/main/assets")
    if lib:
        if not os.path.isfile(lib) or os.path.getsize(lib) == 0:
            fail(f"--lib missing or empty: {lib}")
        os.makedirs(jni, exist_ok=True)
        shutil.copyfile(lib, os.path.join(jni, "libminecraft.so"))
        log(f"placed libminecraft.so in jniLibs/arm64-v8a "
            f"({os.path.getsize(lib)} bytes)")
    if facts:
        if not os.path.isfile(facts) or os.path.getsize(facts) == 0:
            fail(f"--facts missing or empty: {facts}")
        os.makedirs(assets, exist_ok=True)
        dest = os.path.join(assets, "horizon-facts-26.4.1.zip")
        shutil.copyfile(facts, dest)
        log(f"placed assets/horizon-facts-26.4.1.zip "
            f"({os.path.getsize(facts)} bytes)")


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--host", required=True,
                    help="clean Zalith Launcher 2 checkout root")
    ap.add_argument("--run-number", required=True, type=int)
    ap.add_argument("--lib", help="libminecraft.so to place")
    ap.add_argument("--facts", help="horizon-facts-26.4.1.zip to place")
    a = ap.parse_args()
    if a.run_number < 1:
        fail("--run-number must be >= 1")
    host = os.path.abspath(a.host)
    module = os.path.join(host, "ZalithLauncher")
    if not os.path.isdir(module):
        fail(f"ZalithLauncher module not found under {host}")
    log(f"host {host} (expected upstream pin {ZL2_PIN}, "
        f"run {a.run_number})")
    patch_gradle_properties(module, a.run_number)
    patch_build_gradle(module)
    remove_java_runtime(host, module)
    patch_app_name_strings(module)
    note = write_activity(host, module)
    patch_manifest(module)
    patch_play_seam(host, module)
    place_engine(module, a.lib, a.facts)
    marker = {
        "zl2_pin": ZL2_PIN,
        "application_id": f"{APP_ID}.debug",
        "version_code": 202000 + a.run_number,
        "version_name": f"2.9.3-zarust-baru.{a.run_number}",
        "overlay_note": note,
        "actions": log_lines,
    }
    write(os.path.join(host, MARKER),
          json.dumps(marker, indent=2) + "\n")
    print("patch-host: OK ZaRust-baru host patched "
          f"({APP_ID}.debug, versionCode {202000 + a.run_number}, "
          f"versionName 2.9.3-zarust-baru.{a.run_number})")


if __name__ == "__main__":
    main()
