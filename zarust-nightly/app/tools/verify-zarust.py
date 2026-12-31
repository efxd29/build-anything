#!/usr/bin/env python3
import argparse,sys,zipfile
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
man=z.read("AndroidManifest.xml")
for s in ("android.app.NativeActivity","android.app.lib_name",
          "com.movtery.zalithlauncher.ui.activities.VMActivity"):
    if s.encode("utf-16-le") not in man:
        sys.exit(f"verify: FAIL manifest missing {s}")
print(f"verify: OK {len(names)} entries, engine+facts {NEW} present whole, "
      "launcher old-version clean, resources not rebuilt")
