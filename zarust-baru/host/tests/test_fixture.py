#!/usr/bin/env python3
"""Minimal fixture test for patch-host.py + verify-baru.py.

Builds a tiny fake ZL2 host tree with only the patterns patch-host
requires, runs it twice (idempotent), asserts the seam, then
crafts a minimal APK (valid structural dex) for verify-baru.py.
Run: python3 host/tests/test_fixture.py
"""
import hashlib
import os
import struct
import subprocess
import sys
import tempfile
import zipfile
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
HOST_TOOLS = os.path.dirname(HERE)


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


def build_fixture(root):
    mod = os.path.join(root, "ZalithLauncher")
    write(os.path.join(mod, "gradle.properties"), """launcher_name=ZalithLauncher
launcher_app_name=Zalith Launcher
launcher_short_name=ZL2
launcher_version_code=200053
launcher_version_name=2.9.3
""")
    write(os.path.join(mod, "build.gradle.kts"), """android {
    signingConfigs {
        create("debugBuild") {
            storeFile = file("zalith_launcher_debug.jks")
            storePassword = defaultStorePassword
            keyAlias = "movtery_zalith_debug"
            keyPassword = defaultKeyPassword
        }
    }
    defaultConfig {
        applicationId = zalithPackageName
        applicationIdSuffix = ".v2"
    }
    buildTypes {
        debug {
            applicationIdSuffix = ".debug"
            versionNameSuffix = "-debug"
        }
    }
    externalNativeBuild {
        ndkBuild {
            path = file("src/main/jni/Android.mk")
        }
    }
}
task("merge") { doLast { writeComponentAssetManifests(assetsDir) } }
""")
    write(os.path.join(mod, "src/main/AndroidManifest.xml"), """<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <application android:label="${launcher_name}">
        <activity
            android:name=".ui.activities.VMActivity"
            android:configChanges="keyboardHidden|orientation|screenSize"
            android:process=":game"
            android:launchMode="standard"
            android:screenOrientation="sensorLandscape" />
    </application>
</manifest>
""")
    act = os.path.join(
        mod, "src/main/java/com/movtery/zalithlauncher/ui/activities")
    # Real 2.9.3 shape: runGame()/runJar() live in VMActivity.kt.
    write(os.path.join(act, "VMActivity.kt"), """package com.movtery.zalithlauncher.ui.activities
import android.content.Context
import android.content.Intent
class VMActivity {
    fun content() { GameScreen(viewModel = vm, handler = handler) }
}
fun runGame(context: Context, version: Version, account: Account) {
    val intent = Intent(context, VMActivity::class.java).apply {
        putExtra(INTENT_RUN_GAME, true)
    }
    context.startActivity(intent)
}
fun runJar(context: Context, jarFile: java.io.File) {
    val intent = Intent(context, VMActivity::class.java).apply {
        putExtra(INTENT_RUN_JAR, true)
    }
    context.startActivity(intent)
}
""")
    assets = os.path.join(mod, "src/main/assets")
    write(os.path.join(assets, "components/launcher/x.jar"), "x")
    write(os.path.join(assets, "runtimes/jre-21/bin-arm64.tar.xz"), "x")
    write(os.path.join(assets, "app_runtime/lwjgl/3.4.1/x"), "x")
    write(os.path.join(assets, "default_layout.json"), "{}")
    write(os.path.join(mod, "src/main/jni/Android.mk"), "x")
    write(os.path.join(mod, "src/main/jniLibs/arm64-v8a"
                       "/libpojavexec.so"), "x")
    write(os.path.join(mod, "src/main/jniLibs/arm64-v8a"
                       "/libjnidispatch.so"), "x")
    write(os.path.join(mod, "src/main/jniLibs/arm64-v8a"
                       "/libexithook.so"), "x")
    write(os.path.join(mod, "libs/lwjgl-3.4.1-natives-release.aar"),
          "x")
    write(os.path.join(mod, "src/main/res/values/strings.xml"),
          '<resources><string name="app_name">Zalith</string>'
          "</resources>\n")
    lib = os.path.join(root, "libminecraft.so")
    write(lib, "fake-so")
    facts = os.path.join(root, "facts.zip")
    with zipfile.ZipFile(facts, "w") as z:
        z.writestr("tables.bin", b"x")
    return mod, lib, facts


def minimal_dex():
    # One string "a": header + string_ids + string_data + map.
    string_data = bytes([1]) + b"a\x00"
    header_size = 112
    sids_off = header_size
    data_off = sids_off + 4
    map_off = data_off + len(string_data)
    if map_off % 4:
        pad = 4 - map_off % 4
        string_data += b"\x00" * pad
        map_off += pad
    total = map_off + 4 + 12
    d = bytearray(total)
    d[0:4] = b"dex\n"
    struct.pack_into("<I", d, 32, total)          # file_size
    struct.pack_into("<I", d, 36, header_size)    # header_size
    struct.pack_into("<I", d, 52, map_off)        # map_off
    struct.pack_into("<II", d, 56, 1, sids_off)   # string_ids
    struct.pack_into("<I", d, sids_off, data_off)
    d[data_off:data_off + len(string_data)] = string_data
    struct.pack_into("<I", d, map_off, 1)         # map size
    struct.pack_into("<HHII", d, map_off + 4, 0x2002, 0, 1, data_off)
    d[12:32] = hashlib.sha1(bytes(d[32:])).digest()
    struct.pack_into("<I", d, 8, zlib.adler32(bytes(d[12:])) & 0xFFFFFFFF)
    return bytes(d)


def main():
    with tempfile.TemporaryDirectory() as tmp:
        host = os.path.join(tmp, "host-src")
        mod, lib, facts = build_fixture(host)
        cmd = [sys.executable, os.path.join(HOST_TOOLS, "patch-host.py"),
               "--host", host, "--run-number", "7",
               "--lib", lib, "--facts", facts]
        for run in (1, 2):  # second run proves idempotence
            out = subprocess.run(cmd, capture_output=True, text=True)
            assert out.returncode == 0, f"run {run}:\n{out.stdout}{out.stderr}"
        props = open(os.path.join(mod, "gradle.properties")).read()
        assert "launcher_version_code=202007" in props
        assert "launcher_version_name=2.9.3-zarust-baru.7" in props
        assert "launcher_app_name=ZaRust" in props
        gradle = open(os.path.join(mod, "build.gradle.kts")).read()
        assert 'applicationId = "com.zarust.launcher"' in gradle
        assert 'applicationIdSuffix = ".v2"' not in gradle
        assert 'applicationIdSuffix = ".debug"' in gradle
        assert 'storeFile = file("zarust.jks")' in gradle
        assert "externalNativeBuild {" not in gradle
        assert gradle.count("libjnidispatch.so") == 1
        assert '"**/libexithook.so"' in gradle
        assert "packaging {" in gradle
        man = open(os.path.join(
            mod, "src/main/AndroidManifest.xml")).read()
        assert man.count("HorizonGameActivity") == 1
        assert 'android:process=":game"' in man
        assert 'android:value="minecraft"' in man
        vm = open(os.path.join(
            mod, "src/main/java/com/movtery/zalithlauncher/ui"
                 "/activities/VMActivity.kt")).read()
        run_game = vm.split("fun runGame(")[1].split("fun runJar(")[0]
        assert "Intent(context, HorizonGameActivity::class.java)" \
            in run_game, "Play still opens the Java VM"
        assert "VMActivity::class.java" not in run_game
        run_jar = vm.split("fun runJar(")[1]
        assert "Intent(context, VMActivity::class.java)" in run_jar
        act = open(os.path.join(
            mod, "src/main/java/com/movtery/zalithlauncher/ui"
                 "/activities/HorizonGameActivity.kt")).read()
        assert "NativeActivity" in act and "ControlBoxLayout" in act
        for gone in ("src/main/assets/components",
                     "src/main/assets/runtimes",
                     "src/main/assets/app_runtime",
                     "src/main/jni",
                     "src/main/jniLibs/arm64-v8a/libpojavexec.so",
                     "src/main/jniLibs/arm64-v8a/libjnidispatch.so",
                     "src/main/jniLibs/arm64-v8a/libexithook.so",
                     "libs/lwjgl-3.4.1-natives-release.aar"):
            assert not os.path.exists(os.path.join(mod, gone)), gone
        assert os.path.isfile(os.path.join(
            mod, "src/main/jniLibs/arm64-v8a/libminecraft.so"))
        assert os.path.isfile(os.path.join(
            mod, "src/main/assets/horizon-facts-26.4.1.zip"))

        apk = os.path.join(tmp, "ZaRust-baru-7.apk")
        manifest = ("com.zarust.launcher.debug HorizonGameActivity "
                    "android.app.lib_name minecraft")
        with zipfile.ZipFile(apk, "w") as z:
            z.writestr("AndroidManifest.xml",
                       manifest.encode("utf-16-le"))
            z.writestr("resources.arsc", b"x")
            z.writestr("classes.dex", minimal_dex())
            z.writestr("lib/arm64-v8a/libminecraft.so", b"fake-so")
            z.write(facts, "assets/horizon-facts-26.4.1.zip")
        out = subprocess.run(
            [sys.executable, os.path.join(HOST_TOOLS, "verify-baru.py"),
             "--apk", apk], capture_output=True, text=True)
        assert out.returncode == 0, out.stdout + out.stderr
        # Negative: Java leftover must fail hard.
        bad = os.path.join(tmp, "bad.apk")
        with zipfile.ZipFile(apk) as zin, \
                zipfile.ZipFile(bad, "w") as zout:
            for item in zin.namelist():
                zout.writestr(item, zin.read(item))
            zout.writestr("assets/runtimes/jre-21/x", b"x")
        out = subprocess.run(
            [sys.executable, os.path.join(HOST_TOOLS, "verify-baru.py"),
             "--apk", bad], capture_output=True, text=True)
        assert out.returncode != 0, "verify accepted JRE leftover"
    print("fixture OK: patch-host idempotent x2, seam + deletions + "
          "overlay fallback asserted, verify-baru accept/reject OK")


if __name__ == "__main__":
    main()
