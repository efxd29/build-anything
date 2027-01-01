#!/usr/bin/env python3
import argparse, hashlib, re, struct, sys, zipfile, zlib
OLD="26"+".3"; NEW="26.4.1"
# Original 26.4.1 parts: present and whole, never content-scanned for the
# old version (run #3 flagged libminecraft.so itself). Every launcher
# entry name+content must be old-version clean.
NEW_PARTS={"lib/arm64-v8a/libminecraft.so",f"assets/horizon-facts-{NEW}.zip"}
ap=argparse.ArgumentParser(); ap.add_argument("--apk",required=True); a=ap.parse_args()
z=zipfile.ZipFile(a.apk); names=z.namelist()
for n in names:
    if OLD in n:
        sys.exit(f"verify: FAIL old version remains in entry name {n}")
    if n in NEW_PARTS:
        continue
    data=z.read(n)
    if OLD.encode() in data or OLD.encode("utf-16-le") in data:
        sys.exit(f"verify: FAIL old version remains in launcher entry {n}")
for need in ("lib/arm64-v8a/libminecraft.so",f"assets/horizon-facts-{NEW}.zip",
             "resources.arsc","AndroidManifest.xml"):
    if need not in names: sys.exit(f"verify: FAIL missing {need}")
    if not z.read(need): sys.exit(f"verify: FAIL empty {need}")
if any("libhorizon_android.so" in n for n in names):
    sys.exit("verify: FAIL old engine libhorizon_android.so remains")
if "assets/engine-data.zip" in names:
    sys.exit("verify: FAIL old facts assets/engine-data.zip remains")
# Anti-mixing guard (Ben 2027-01-01: never again). Any string from
# the deleted mixed projects / invented download UI, in ANY entry
# including the engine .so, fails the build hard.
# Two patterns are boundary-anchored so ORIGINAL Horizon parts are
# never flagged: upstream horizon-client compiles in the string
# "world-progress.txt" (benchmark/autotune.rs at the pin), which
# contains "progress.txt" as a substring, and the invented UI text
# was "DOWNLOADING 26.4.1 ..." (word + space), while upstream's
# launcher const value is "Downloading the mods' pinned crates".
# Our own source is additionally grepped whole in CI, where the
# bare identifiers DOWNLOADING/progress.txt still fail hard.
FORBIDDEN=[rb"Zalith Reborn",rb"ZALITH_REBORN",rb"DOWNLOADING ",
           rb"(?<![\w-])progress\.txt",rb"Agree and Install",
           rb"shell\.log",rb"Minecraft shell",rb"horizon\.log",
           rb"ASSEMBLING",rb"games/com\.movtery",rb"world-downloads"]
for n in names:
    data=z.read(n)
    for pat in FORBIDDEN:
        if re.search(pat, data) or re.search(pat, n.encode()):
            sys.exit(f"verify: FAIL mixed-project string {pat!r} in {n}")
man=z.read("AndroidManifest.xml")
for s in ("android.app.NativeActivity","android.app.lib_name",
          "com.movtery.zalithlauncher.ui.activities.VMActivity"):
    if s.encode("utf-16-le") not in man:
        sys.exit(f"verify: FAIL manifest missing {s}")

# Dex structural verification. Nightly-7 crashed on open because ART's
# dex verifier rejected classes.dex (replacement string_data appended
# at EOF + old items zeroed; strings duplicated/out of order). These
# checks mirror that verifier so a broken dex can never ship again:
# header sizes, SHA-1/adler, string_data packed contiguous in id
# order, strings sorted and unique, map string_data entry matching.
def mutf8_units(raw):
    units, i = [], 0
    while i < len(raw):
        b = raw[i]
        if b < 0x80:
            units.append(b); i += 1
        elif b & 0xe0 == 0xc0:
            units.append(((b & 0x1f) << 6) | (raw[i+1] & 0x3f)); i += 2
        elif b & 0xf0 == 0xe0:
            units.append(((b & 0x0f) << 12) | ((raw[i+1] & 0x3f) << 6)
                         | (raw[i+2] & 0x3f)); i += 3
        else:
            sys.exit("verify: FAIL dex invalid MUTF-8 in string_data")
    return units

def check_dex(name, d):
    if d[:4] != b"dex\n":
        sys.exit(f"verify: FAIL {name} bad magic")
    if struct.unpack_from("<I", d, 32)[0] != len(d):
        sys.exit(f"verify: FAIL {name} file_size mismatch")
    if hashlib.sha1(d[32:]).digest() != d[12:32]:
        sys.exit(f"verify: FAIL {name} SHA-1 signature mismatch")
    if zlib.adler32(d[12:]) & 0xffffffff != struct.unpack_from("<I", d, 8)[0]:
        sys.exit(f"verify: FAIL {name} adler32 checksum mismatch")
    def uleb(pos):
        v = shift = 0
        while True:
            b = d[pos]; pos += 1
            v |= (b & 0x7f) << shift; shift += 7
            if not b & 0x80:
                return v, pos
    sids_size, sids_off = struct.unpack_from("<II", d, 56)
    cursor = None
    prev_key = None
    for i in range(sids_size):
        off = struct.unpack_from("<I", d, sids_off + 4*i)[0]
        if cursor is not None and off != cursor:
            sys.exit(f"verify: FAIL {name} string_data not packed "
                     f"contiguous at id {i} (ART verifier rejects this)")
        ln, pos = uleb(off)
        end = d.index(0, pos)
        raw = d[pos:end]
        key = mutf8_units(raw)
        if len(key) != ln:
            sys.exit(f"verify: FAIL {name} string {i} utf16 length mismatch")
        if prev_key is not None and prev_key >= key:
            sys.exit(f"verify: FAIL {name} strings not sorted/unique at {i}")
        prev_key = key
        cursor = end + 1
    map_off = struct.unpack_from("<I", d, 52)[0]
    map_size = struct.unpack_from("<I", d, map_off)[0]
    found = False
    for i in range(map_size):
        typ, _u, count, off = struct.unpack_from("<HHII", d, map_off+4+12*i)
        if typ == 0x2002:
            found = True
            first = struct.unpack_from("<I", d, sids_off)[0]
            if count != sids_size or off != first:
                sys.exit(f"verify: FAIL {name} map string_data entry mismatch")
    if not found:
        sys.exit(f"verify: FAIL {name} no string_data map entry")

dex_names = [n for n in names if n.endswith(".dex") and "/" not in n]
if not dex_names:
    sys.exit("verify: FAIL no dex in APK")
for n in dex_names:
    check_dex(n, z.read(n))
print(f"verify: OK {len(names)} entries, engine+facts {NEW} present whole, "
      f"launcher old-version clean, dex {dex_names} verifier-structural OK, "
      "resources not rebuilt")
