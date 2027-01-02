#!/usr/bin/env python3
"""Verify a ZaRust-baru APK. Fails hard on any of:
  * mixed-project / invented-UI strings anywhere in the APK
  * missing or empty lib/arm64-v8a/libminecraft.so or
    assets/horizon-facts-26.4.1.zip (facts must be a real zip)
  * Java game runtime leftovers: assets/components, assets/runtimes
    (JRE/JNA), assets/app_runtime, pojavexec, renderer, LWJGL libs
  * manifest without HorizonGameActivity / android.app.lib_name /
    minecraft, or without the expected package
  * package / versionCode / versionName / label mismatch when
    --aapt2 is given (CI passes it; without it, package is checked
    as a manifest string and version checks are reported skipped)
  * structurally invalid dex (header, SHA-1/adler, string_data
    packed/sorted/unique, map entry) -- the class of breakage ART
    rejects at install/open time.
"""
import argparse
import hashlib
import io
import re
import struct
import subprocess
import sys
import zipfile
import zlib

MC = "26.4.1"
FACTS = f"assets/horizon-facts-{MC}.zip"
LIB = "lib/arm64-v8a/libminecraft.so"

# Anti-mixing guard: strings from deleted mixed projects / invented
# download UI. Boundary-anchored where an original upstream part
# legitimately contains the substring (upstream horizon-client
# compiles in "world-progress.txt"; the invented UI text was a
# word + space). Our own source is grepped whole in CI, where the
# bare identifiers still fail hard.
FORBIDDEN = [rb"Zalith Reborn", rb"ZALITH_REBORN", rb"DOWNLOADING ",
             rb"(?<![\w-])progress\.txt", rb"Agree and Install",
             rb"shell\.log", rb"Minecraft shell", rb"horizon\.log",
             rb"ASSEMBLING", rb"games/com\.movtery",
             rb"world-downloads"]

JAVA_LEFTOVERS = [
    "assets/components/", "assets/runtimes/", "assets/app_runtime/",
    "pojavexec", "librenderer", "liblwjgl", "libjnidispatch",
    "exithook", "libjvm.so", "libjli.so",
    "jre-8", "jre-17", "jre-21", "jre-25",
]


def fail(msg):
    sys.exit(f"verify-baru: FAIL {msg}")


def check_dex(name, d):
    if d[:4] != b"dex\n":
        fail(f"{name} bad magic")
    if struct.unpack_from("<I", d, 32)[0] != len(d):
        fail(f"{name} file_size mismatch")
    if hashlib.sha1(d[32:]).digest() != d[12:32]:
        fail(f"{name} SHA-1 signature mismatch")
    if zlib.adler32(d[12:]) & 0xFFFFFFFF != \
            struct.unpack_from("<I", d, 8)[0]:
        fail(f"{name} adler32 checksum mismatch")

    def mutf8_units(raw):
        units, i = [], 0
        while i < len(raw):
            b = raw[i]
            if b < 0x80:
                units.append(b)
                i += 1
            elif b & 0xE0 == 0xC0:
                units.append(((b & 0x1F) << 6) | (raw[i + 1] & 0x3F))
                i += 2
            elif b & 0xF0 == 0xE0:
                units.append(((b & 0x0F) << 12)
                             | ((raw[i + 1] & 0x3F) << 6)
                             | (raw[i + 2] & 0x3F))
                i += 3
            else:
                fail(f"{name} invalid MUTF-8 in string_data")
        return units

    def uleb(pos):
        v = shift = 0
        while True:
            b = d[pos]
            pos += 1
            v |= (b & 0x7F) << shift
            shift += 7
            if not b & 0x80:
                return v, pos

    sids_size, sids_off = struct.unpack_from("<II", d, 56)
    cursor = prev_key = None
    for i in range(sids_size):
        off = struct.unpack_from("<I", d, sids_off + 4 * i)[0]
        if cursor is not None and off != cursor:
            fail(f"{name} string_data not packed contiguous at id {i}")
        ln, pos = uleb(off)
        end = d.index(0, pos)
        key = mutf8_units(d[pos:end])
        if len(key) != ln:
            fail(f"{name} string {i} utf16 length mismatch")
        if prev_key is not None and prev_key >= key:
            fail(f"{name} strings not sorted/unique at {i}")
        prev_key, cursor = key, end + 1
    map_off = struct.unpack_from("<I", d, 52)[0]
    map_size = struct.unpack_from("<I", d, map_off)[0]
    found = False
    for i in range(map_size):
        typ, _u, count, off = struct.unpack_from(
            "<HHII", d, map_off + 4 + 12 * i)
        if typ == 0x2002:
            found = True
            first = struct.unpack_from("<I", d, sids_off)[0]
            if count != sids_size or off != first:
                fail(f"{name} map string_data entry mismatch")
    if not found:
        fail(f"{name} no string_data map entry")


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--apk", required=True)
    ap.add_argument("--expect-package", default="com.zarust.launcher.debug")
    ap.add_argument("--expect-version-code", type=int)
    ap.add_argument("--expect-version-name")
    ap.add_argument("--expect-label", default="ZaRust")
    ap.add_argument("--aapt2", help="path to aapt2 for badging checks")
    a = ap.parse_args()

    try:
        z = zipfile.ZipFile(a.apk)
    except (OSError, zipfile.BadZipFile) as e:
        fail(f"cannot open APK: {e}")
    names = z.namelist()
    if not names:
        fail("APK is empty")

    for need in (LIB, FACTS, "AndroidManifest.xml", "resources.arsc"):
        if need not in names:
            fail(f"missing {need}")
        if not z.read(need):
            fail(f"empty {need}")
    try:
        facts = zipfile.ZipFile(io.BytesIO(z.read(FACTS)))
        if not facts.namelist():
            fail(f"{FACTS} is an empty zip")
    except zipfile.BadZipFile:
        fail(f"{FACTS} is not a zip")

    for n in names:
        low = n.lower()
        for bad in JAVA_LEFTOVERS:
            if bad in low:
                fail(f"Java runtime leftover in APK: {n}")
        data = z.read(n)
        for pat in FORBIDDEN:
            if re.search(pat, data) or re.search(pat, n.encode()):
                fail(f"mixed-project string {pat!r} in {n}")

    man = z.read("AndroidManifest.xml")
    for s in ("HorizonGameActivity", "android.app.lib_name",
              "minecraft", a.expect_package):
        if s.encode("utf-16-le") not in man and s.encode() not in man:
            fail(f"manifest missing {s}")

    dex_names = [n for n in names
                 if n.endswith(".dex") and "/" not in n]
    if not dex_names:
        fail("no dex in APK")
    for n in dex_names:
        check_dex(n, z.read(n))

    badging_note = "aapt2 not given, version/label not checked"
    if a.aapt2:
        out = subprocess.run(
            [a.aapt2, "dump", "badging", a.apk],
            capture_output=True, text=True)
        if out.returncode != 0:
            fail(f"aapt2 dump badging failed: {out.stderr.strip()}")
        m = re.search(
            r"package: name='([^']*)' versionCode='([^']*)' "
            r"versionName='([^']*)'", out.stdout)
        if not m:
            fail("aapt2 badging has no package line")
        pkg, code, vname = m.groups()
        if pkg != a.expect_package:
            fail(f"package {pkg} != {a.expect_package}")
        if a.expect_version_code is not None and \
                int(code) != a.expect_version_code:
            fail(f"versionCode {code} != {a.expect_version_code}")
        if a.expect_version_name and vname != a.expect_version_name:
            fail(f"versionName {vname} != {a.expect_version_name}")
        label = re.search(r"application-label:'([^']*)'", out.stdout)
        if not label or label.group(1) != a.expect_label:
            fail(f"label {label.group(1) if label else None!r} "
                 f"!= {a.expect_label!r}")
        badging_note = (f"package {pkg} versionCode {code} "
                        f"versionName {vname} label {a.expect_label}")

    print(f"verify-baru: OK {len(names)} entries, {LIB} + {FACTS} "
          f"present, no Java runtime leftovers, no mixed strings, "
          f"dex {dex_names} structural OK, {badging_note}")


if __name__ == "__main__":
    main()
