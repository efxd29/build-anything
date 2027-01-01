#!/usr/bin/env python3
"""Verify a built Zalith Reborn + Horizon nightly APK (zip-level).

    python3 verify-reborn.py --apk FILE [--baseline-apk HOST.apk]

Checks, failing hard on the first violation:
  * package string com.movtery.zalithlauncher present in the binary
    manifest, plus HorizonGameActivity + android.app.lib_name;
  * lib/arm64-v8a/libminecraft.so and assets/horizon-facts-26.4.1.zip
    present and non-empty;
  * assets/components/ (the Java runtime) absent, no non-arm64 lib
    dirs, no libhorizon_android.so (the ZaRust engine);
  * anti-mixing guard over EVERY entry including .so files: ZaRust /
    zarust (case-insensitive), LogosForge, "DOWNLOADING " (trailing
    space anchor: invented UI text, not original wording),
    progress.txt / shell.log (boundary-anchored so original Horizon
    "world-progress.txt" is not flagged), Diamond compound
    identifiers -- never allowed, pristine host included.
  * baseline-diffed strings: "Agree and Install" (present in the
    pristine host's own strings.xml, so host-original) and bare
    "Diamond"/"Starling" (may be host item/theme names). With
    --baseline-apk (the pristine host APK) their total counts in the
    final APK must not exceed the host's; any increase fails hard.
    Bare Diamond/Starling exclude the planted engine/facts entries
    (original engine strings are not mixing); "Agree and Install"
    counts every entry, UTF-8 and UTF-16LE, so an added copy
    anywhere fails. Without --baseline-apk, "Agree and Install"
    cannot be proven host-original and fails hard; bare
    Diamond/Starling are counted and reported (plant-reborn.py
    baseline-diffs all of these per file at plant time).
  * dex structural checks mirroring ART's verifier (magic, file_size,
    SHA-1, adler32, string_data packed contiguous in id order, strings
    sorted+unique, map string_data entry) -- the class of breakage
    that crashed a previous nightly on open.
  * versionCode cannot be read from the zip alone (binary AXML attr);
    it is skipped here and must be checked with aapt2/apkanalyzer in
    CI if wanted. Planting already enforced > 142420.
"""
import argparse
import hashlib
import re
import struct
import sys
import zipfile
import zlib

PACKAGE = "com.movtery.zalithlauncher"
FACTS = "assets/horizon-facts-26.4.1.zip"
LIB = "lib/arm64-v8a/libminecraft.so"

HARD_GUARD = [
    (rb"(?i)zarust", "ZaRust/zarust"),
    (rb"LogosForge", "LogosForge"),
    (rb"DOWNLOADING ", "DOWNLOADING<space> (invented download UI)"),
    (rb"(?<![\w-])progress\.txt", "progress.txt"),
    (rb"(?<![\w-])shell\.log", "shell.log"),
    (rb"Diamond(?:Launcher|Horizon|Forge)|(?:Horizon|Launcher)Diamond",
     "Diamond compound identifier"),
]
# (pattern, label, skip planted engine/facts, also count UTF-16LE)
BASELINE_GUARD = [
    (rb"Agree and Install", "Agree and Install", False, True),
    (rb"(?<![A-Za-z])Diamond(?![A-Za-z])", "bare Diamond", True, False),
    (rb"(?<![A-Za-z])Starling(?![A-Za-z])", "bare Starling", True, False),
]
PLANTED_ENTRIES = {LIB, FACTS}


def fail(msg):
    sys.exit(f"verify-reborn: FAIL {msg}")


def mutf8_units(raw):
    units, i = [], 0
    while i < len(raw):
        b = raw[i]
        if b < 0x80:
            units.append(b); i += 1
        elif b & 0xe0 == 0xc0:
            units.append(((b & 0x1f) << 6) | (raw[i + 1] & 0x3f)); i += 2
        elif b & 0xf0 == 0xe0:
            units.append(((b & 0x0f) << 12) | ((raw[i + 1] & 0x3f) << 6)
                         | (raw[i + 2] & 0x3f)); i += 3
        else:
            fail("dex: invalid MUTF-8 in string_data")
    return units


def check_dex(name, d):
    if d[:4] != b"dex\n":
        fail(f"{name}: bad magic")
    if struct.unpack_from("<I", d, 32)[0] != len(d):
        fail(f"{name}: file_size mismatch")
    if hashlib.sha1(d[32:]).digest() != d[12:32]:
        fail(f"{name}: SHA-1 signature mismatch")
    if zlib.adler32(d[12:]) & 0xffffffff != struct.unpack_from("<I", d, 8)[0]:
        fail(f"{name}: adler32 checksum mismatch")

    def uleb(pos):
        v = shift = 0
        while True:
            b = d[pos]; pos += 1
            v |= (b & 0x7f) << shift; shift += 7
            if not b & 0x80:
                return v, pos

    sids_size, sids_off = struct.unpack_from("<II", d, 56)
    if sids_size == 0:
        fail(f"{name}: no string_ids")
    cursor = None
    prev_key = None
    for i in range(sids_size):
        off = struct.unpack_from("<I", d, sids_off + 4 * i)[0]
        if cursor is not None and off != cursor:
            fail(f"{name}: string_data not packed contiguous at id {i} "
                 "(ART verifier rejects this)")
        ln, pos = uleb(off)
        end = d.index(0, pos)
        key = mutf8_units(d[pos:end])
        if len(key) != ln:
            fail(f"{name}: string {i} utf16 length mismatch")
        if prev_key is not None and prev_key >= key:
            fail(f"{name}: strings not sorted/unique at {i}")
        prev_key = key
        cursor = end + 1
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
                fail(f"{name}: map string_data entry mismatch")
    if not found:
        fail(f"{name}: no string_data map entry")


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--apk", required=True)
    ap.add_argument("--baseline-apk",
                    help="pristine host APK; baseline-diffed strings "
                         "must not exceed its counts")
    a = ap.parse_args()

    z = zipfile.ZipFile(a.apk)
    names = z.namelist()
    for need in (LIB, FACTS, "AndroidManifest.xml"):
        if need not in names:
            fail(f"missing {need}")
        if not z.read(need):
            fail(f"empty {need}")
    if any(n.startswith("assets/components/") for n in names):
        fail("assets/components/ remains; Java runtime not removed")
    bad_abi = sorted({n.split("/")[1] for n in names
                      if n.startswith("lib/") and len(n.split("/")) > 2
                      and n.split("/")[1] != "arm64-v8a"})
    if bad_abi:
        fail(f"non-arm64 lib dirs remain: {bad_abi}")
    if any(n.endswith("libhorizon_android.so") for n in names):
        fail("libhorizon_android.so present; that is the ZaRust engine, "
             "mixed-project contamination")

    man = z.read("AndroidManifest.xml")
    for s in (PACKAGE, "HorizonGameActivity", "android.app.lib_name",
              "minecraft"):
        if s.encode("utf-16-le") not in man and s.encode() not in man:
            fail(f"manifest missing {s!r} (package/host or planted "
                 "activity not as expected)")

    def baseline_counts(zf):
        counts = {}
        for n in zf.namelist():
            data = zf.read(n)
            for pat, label, skip_planted, utf16 in BASELINE_GUARD:
                if skip_planted and n in PLANTED_ENTRIES:
                    continue
                c = len(re.findall(pat, data)) \
                    + len(re.findall(pat, n.encode()))
                if utf16:
                    c += data.count(pat.decode().encode("utf-16-le"))
                if c:
                    counts[label] = counts.get(label, 0) + c
        return counts

    for n in names:
        data = z.read(n)
        for pat, label in HARD_GUARD:
            if re.search(pat, data) or re.search(pat, n.encode()):
                fail(f"mixed-project string {label} in {n}")
    counts = baseline_counts(z)
    if a.baseline_apk:
        base_counts = baseline_counts(zipfile.ZipFile(a.baseline_apk))
        for _pat, label, _skip, _u in BASELINE_GUARD:
            c, b = counts.get(label, 0), base_counts.get(label, 0)
            if c > b:
                fail(f"mixed-project string {label!r} x{c} in APK "
                     f"exceeds pristine host baseline x{b}; planting "
                     "added a mixed-project string")
            if c:
                print(f"verify-reborn: baseline {label!r} x{c} <= "
                      f"pristine host x{b} (host-original, allowed)")
    else:
        if counts.get("Agree and Install"):
            fail("mixed-project string 'Agree and Install' in APK "
                 "without --baseline-apk; cannot prove it is "
                 "host-original, refusing to allow it")
        for label in ("bare Diamond", "bare Starling"):
            if counts.get(label):
                print(f"verify-reborn: note {label} x{counts[label]} "
                      "in APK (may be host-original; plant-time "
                      "baseline diff is the hard check for these)")

    dex_names = [n for n in names if n.endswith(".dex") and "/" not in n]
    if not dex_names:
        fail("no dex in APK")
    for n in dex_names:
        check_dex(n, z.read(n))

    print(f"verify-reborn: OK {len(names)} entries, package {PACKAGE}, "
          f"engine+facts present, assets/components absent, guard "
          f"clean, dex {dex_names} verifier-structural OK; versionCode "
          "not readable from zip alone, skipped (plant enforced "
          ">142420; check with aapt2 in CI if wanted)")


if __name__ == "__main__":
    main()
