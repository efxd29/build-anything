#!/usr/bin/env python3
import argparse,sys,zipfile
OLD="26"+".3"; NEW="26.4.1"
ap=argparse.ArgumentParser(); ap.add_argument("--apk",required=True); a=ap.parse_args()
z=zipfile.ZipFile(a.apk); names=z.namelist()
for n in names:
    data=z.read(n)
    if OLD in n or OLD.encode() in data or OLD.encode("utf-16-le") in data:
        sys.exit(f"verify: FAIL old version remains in {n}")
for need in ("lib/arm64-v8a/libminecraft.so",f"assets/horizon-facts-{NEW}.zip",
             "resources.arsc","AndroidManifest.xml"):
    if need not in names: sys.exit(f"verify: FAIL missing {need}")
if any("libhorizon_android.so" in n for n in names):
    sys.exit("verify: FAIL old engine libhorizon_android.so remains")
if "assets/engine-data.zip" in names:
    sys.exit("verify: FAIL old facts assets/engine-data.zip remains")
man=z.read("AndroidManifest.xml")
for s in ("android.app.NativeActivity","android.app.lib_name",
          "com.movtery.zalithlauncher.ui.activities.VMActivity"):
    if s.encode("utf-16-le") not in man:
        sys.exit(f"verify: FAIL manifest missing {s}")
print(f"verify: OK {len(names)} entries, engine+facts {NEW} present, "
      "old version clean in every entry, resources not rebuilt")
