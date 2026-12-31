#!/usr/bin/env python3
"""Plant nightly engine into ZaRust launcher APK tree (apktool decoded).

Real published ZaRust manifest has NO android.app.lib_name: Play launches
com.movtery.zalithlauncher.ui.activities.VMActivity (SDL-based) which loads
libhorizon_android.so (old engine). The nightly desktop port is a
NativeActivity engine (android_main), so planting is:
  * rename the original VMActivity manifest entry (never launched again),
  * add an activity-alias with the original VMActivity component name
    targeting android.app.NativeActivity, carrying lib_name=minecraft
    meta-data, so the launcher's explicit Play intent lands in the
    nightly engine with no launcher menu/UI change,
  * plant the engine as lib/arm64-v8a/libminecraft.so,
  * delete the old engine lib and every old-version asset/string total.
If a host manifest already declares lib_name, that name is used as-is.
No original 26.4.1 part is removed: only old-version files/strings go.
"""
import argparse, pathlib, re, shutil, sys
OLD="26"+".3"; NEW="26.4.1"
VM="com.movtery.zalithlauncher.ui.activities.VMActivity"
ap=argparse.ArgumentParser(); ap.add_argument("--decoded",required=True); ap.add_argument("--lib",required=True); ap.add_argument("--facts",required=True); ap.add_argument("--version-code",type=int,required=True)
a=ap.parse_args(); d=pathlib.Path(a.decoded)
manp=d/"AndroidManifest.xml"; man=manp.read_text(errors="ignore")

def attr(tag,name):
    m=re.search(r'android:'+name+r'="([^"]*)"',tag); return m.group(1) if m else None

# 1) existing lib_name (any attribute order, apktool text manifest)
libname=None
for tag in re.findall(r'<meta-data\b[^>]*/?>',man):
    if attr(tag,"name")=="android.app.lib_name":
        libname=attr(tag,"value"); break

if libname:
    print("plant: existing lib_name",libname)
else:
    # 2) real ZaRust: VMActivity + libhorizon_android.so, no lib_name
    vm=re.search(r'<activity\b[^>]*android:name="'+re.escape(VM)+r'"[^>]*>',man)
    if not vm:
        vm=re.search(r'<activity\b[^>]*android:name="\.ui\.activities\.VMActivity"[^>]*>',man)
    oldlib=d/"lib/arm64-v8a/libhorizon_android.so"
    if not vm:
        sys.exit("plant: FAIL no lib_name and no VMActivity in manifest; not a ZaRust host")
    if not oldlib.exists():
        sys.exit("plant: FAIL VMActivity present but libhorizon_android.so missing; not a ZaRust host")
    tag=vm.group(0)
    proc=attr(tag,"process") or ":game"
    orient=attr(tag,"screenOrientation")
    theme=attr(tag,"theme")
    # rename original entry so the alias can own the component name
    legacy=tag.replace('android:name="'+VM+'"','android:name="'+VM+'Legacy"').replace('android:name=".ui.activities.VMActivity"','android:name="'+VM+'Legacy"')
    man=man.replace(tag,legacy,1)
    alias=('        <activity-alias android:name="'+VM+'" android:targetActivity="android.app.NativeActivity"'
           ' android:exported="false" android:process="'+proc+'"'
           +(' android:screenOrientation="'+orient+'"' if orient else '')
           +(' android:theme="'+theme+'"' if theme else '')
           +' android:configChanges="keyboard|keyboardHidden|orientation|screenLayout|screenSize|smallestScreenSize|uiMode|density">\n'
           '            <meta-data android:name="android.app.lib_name" android:value="minecraft"/>\n'
           '        </activity-alias>\n')
    # NativeActivity target must itself be declared
    native=('        <activity android:name="android.app.NativeActivity" android:exported="false"'
            ' android:process="'+proc+'"'
            +(' android:screenOrientation="'+orient+'"' if orient else '')
            +(' android:theme="'+theme+'"' if theme else '')
            +' android:configChanges="keyboard|keyboardHidden|orientation|screenLayout|screenSize|smallestScreenSize|uiMode|density">\n'
            '            <meta-data android:name="android.app.lib_name" android:value="minecraft"/>\n'
            '        </activity>\n')
    if "</application>" not in man:
        sys.exit("plant: FAIL manifest has no </application>")
    man=man.replace("</application>",native+alias+"    </application>",1)
    manp.write_text(man)
    libname="minecraft"
    print("plant: ZaRust host (no lib_name): VMActivity alias -> NativeActivity lib_name=minecraft, process",proc)

libdst=d/"lib/arm64-v8a"/f"lib{libname}.so"; libdst.parent.mkdir(parents=True,exist_ok=True)
shutil.copy(a.lib,libdst)
# remove old engine + old facts / old version assets total (26.4.1 parts kept)
removed=[]
for p in list(d.rglob("*")):
    if p.is_file() and p!=libdst and (p.name=="libhorizon_android.so" or OLD in p.name or ("horizon-facts-" in p.name and NEW not in p.name)):
        p.unlink(); removed.append(str(p.relative_to(d)))
assets=d/"assets"; assets.mkdir(exist_ok=True)
shutil.copy(a.facts, assets/f"horizon-facts-{NEW}.zip")
# rewrite old version strings in decoded text (smali/res xml/yml/json)
changed=0
for p in d.rglob("*"):
    if p.is_file() and p.suffix in {".smali",".xml",".yml",".yaml",".json",".txt",".properties"}:
        t=p.read_text(errors="ignore")
        if OLD in t:
            p.write_text(t.replace(OLD+"-rust",NEW).replace(OLD,NEW)); changed+=1
y=d/"apktool.yml"
if y.exists():
    t=y.read_text(); t=re.sub(r"versionCode:.*",f"versionCode: '{a.version_code}'",t); y.write_text(t)
bad=[]
for p in d.rglob("*"):
    if OLD in p.name or p.name=="libhorizon_android.so": bad.append(str(p))
    elif p.is_file() and p.suffix in {".smali",".xml",".yml",".yaml",".json",".txt",".properties"} and OLD in p.read_text(errors="ignore"): bad.append(str(p))
if bad: sys.exit("plant: FAIL old version remains: "+", ".join(bad[:20]))
if not libdst.exists() or libdst.stat().st_size==0: sys.exit("plant: FAIL engine lib missing after plant")
if not (assets/f"horizon-facts-{NEW}.zip").exists(): sys.exit("plant: FAIL facts 26.4.1 missing after plant")
print(f"plant: OK engine lib{libname}.so, facts {NEW}, removed {removed}, string files changed {changed}, old version clean")
