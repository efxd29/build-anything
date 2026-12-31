#!/usr/bin/env python3
import argparse,sys,zipfile
OLD=b"26"+b".3"; NEW=b"26.4.1"
ap=argparse.ArgumentParser(); ap.add_argument("--apk",required=True); a=ap.parse_args()
z=zipfile.ZipFile(a.apk); names=z.namelist()
bad=[n for n in names if OLD.decode() in n]
if bad: sys.exit(f"verify: FAIL old version in entry names {bad}")
if not any(n.endswith("libminecraft.so") for n in names): sys.exit("verify: FAIL nightly engine libminecraft.so missing")
if any("libhorizon_android.so" in n for n in names): sys.exit("verify: FAIL old engine libhorizon_android.so remains")
if not any("horizon-facts-26.4.1.zip" in n for n in names): sys.exit("verify: FAIL facts 26.4.1 missing")
dexbad=[]
for n in names:
    if n.endswith(".dex"):
        if OLD in z.read(n): dexbad.append(n)
if dexbad: sys.exit(f"verify: FAIL old version string in dex {dexbad}")
print(f"verify: OK {len(names)} entries, engine+facts 26.4.1 present, old version clean in names+dex")
