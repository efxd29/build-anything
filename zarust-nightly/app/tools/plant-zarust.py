#!/usr/bin/env python3
"""Plant nightly engine into ZaRust launcher APK tree (apktool decoded).
Launcher UI/menu/controls stay ZaRust original; only engine .so swapped,
old-version assets/strings removed total, facts 26.4.1 planted."""
import argparse, pathlib, re, shutil, sys
OLD="26"+".3"; NEW="26.4.1"
ap=argparse.ArgumentParser(); ap.add_argument("--decoded",required=True); ap.add_argument("--lib",required=True); ap.add_argument("--facts",required=True); ap.add_argument("--version-code",type=int,required=True)
a=ap.parse_args(); d=pathlib.Path(a.decoded)
man=(d/"AndroidManifest.xml").read_text(errors="ignore")
m=re.findall(r'android:value="([A-Za-z0-9_]+)"[^>]*android:name="android\.app\.lib_name"|android:name="android\.app\.lib_name"[^>]*android:value="([A-Za-z0-9_]+)"',man)
names=[x or y for x,y in m]
if not names: sys.exit("plant: FAIL lib_name not found in manifest")
libname=names[0]; print("plant: lib_name",libname)
libdst=d/"lib/arm64-v8a"/f"lib{libname}.so"; libdst.parent.mkdir(parents=True,exist_ok=True)
shutil.copy(a.lib,libdst)
# remove old engine libs / old facts / old version assets
removed=[]
for p in list(d.rglob("*")):
    if p.is_file() and (OLD in p.name or "horizon-facts-" in p.name and NEW not in p.name):
        p.unlink(); removed.append(str(p.relative_to(d)))
assets=d/"assets"; assets.mkdir(exist_ok=True)
shutil.copy(a.facts, assets/f"horizon-facts-{NEW}.zip")
# rewrite old version strings in decoded text (smali/res xml/yml/json)
changed=0
for p in d.rglob("*"):
    if p.is_file() and p.suffix in {".smali",".xml",".yml",".yaml",".json",".txt",".properties"}:
        t=p.read_text(errors="ignore")
        if OLD in t:
            p.write_text(t.replace(OLD,NEW).replace(OLD+"-rust",NEW).replace(NEW+"-rust",NEW)); changed+=1
# versionCode bump in apktool.yml
y=d/"apktool.yml"
if y.exists():
    t=y.read_text(); t=re.sub(r"versionCode:.*",f"versionCode: '{a.version_code}'",t); y.write_text(t)
# hard audit: no old version left in text tree or filenames
bad=[]
for p in d.rglob("*"):
    if OLD in p.name: bad.append(str(p))
    elif p.is_file() and p.suffix in {".smali",".xml",".yml",".yaml",".json",".txt",".properties"} and OLD in p.read_text(errors="ignore"): bad.append(str(p))
if bad: sys.exit("plant: FAIL old version remains: "+", ".join(bad[:20]))
print(f"plant: OK engine lib{libname}.so, facts {NEW}, removed {removed}, string files changed {changed}, old version clean")
