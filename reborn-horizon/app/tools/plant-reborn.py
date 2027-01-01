#!/usr/bin/env python3
"""Plant the Horizon desktop-nightly engine into a decoded Zalith Reborn host.

Clean new project: Zalith Reborn 1.4.4.0-TOWO (package
com.movtery.zalithlauncher, versionCode 142420) is the ORIGINAL host --
its menu (LauncherActivity), layout, buttons and control editor stay
exactly as shipped. This is NOT ZaRust and shares no source with it,
with Diamond/Starling, or with any deleted mixed project.

Runs in CI AFTER `apktool d` on the host APK, BEFORE `apktool b`:

    python3 plant-reborn.py --decoded DIR --lib libminecraft.so \
        --facts horizon-facts-26.4.1.zip --version-code N

What it does, by real search of the decoded smali/manifest tree, and
FAILING HARD (exit 1, nothing half-guessed) when a required pattern is
not found:

 1. Manifest (text XML from apktool): adds ONE new activity,
    HorizonGameActivity (same package as the original game
    MainActivity), process :game, exported=false, theme /
    screenOrientation / configChanges copied verbatim from the
    original MainActivity entry, meta-data
    android.app.lib_name=minecraft. Package, label, icon and
    versionName are untouched; versionCode becomes N (manifest and
    apktool.yml, which apktool b actually honours).
 2. Play seam: LauncherActivity.event(LaunchGameEvent) body is
    replaced with startActivity(HorizonGameActivity) -- no Java
    login/download path. If that exact method is absent, other
    LaunchGameEvent handlers are searched and logged; the patch is
    applied only to a handler proven to live in an Activity subclass,
    otherwise the build fails listing every candidate found.
 3. HorizonGameActivity smali (new file): extends
    android.app.NativeActivity so the engine surface and the ORIGINAL
    Reborn ControlLayout overlay live in the SAME activity (the one
    principle taken from Diamond; no Diamond code/UI). onCreate calls
    super, applies immersive fullscreen flags, instantiates the real
    ControlLayout class found in the tree (exact descriptor from its
    .class line, constructor proven to exist), addContentView
    MATCH_PARENT, then calls the original load/init method: preferring
    the exact call the original MainActivity makes (same method, same
    const-string argument, read from its smali), else a public
    load*/setLayout*/init* method whose parameters can be satisfied
    without inventing values. The choice is logged. This file is glue
    only -- layout, buttons and editor are the original Reborn ones.
 4. Java runtime removed: assets/components/ (JRE/LWJGL) deleted,
    non-arm64 lib dirs deleted, arm64 renderer/Pojav/JRE libs deleted
    by explicit denylist (kept libs are logged for audit; unknown
    libs are KEPT so the launcher menu cannot lose a lib it needs).
    lib/arm64-v8a/libminecraft.so + assets/horizon-facts-26.4.1.zip
    planted byte-identical. System.loadLibrary("exithook" /
    "pojavexec" / "pojavexec_awt") calls (JREUtils.<clinit> and
    anywhere else) are nopped so removing those libs cannot crash
    class loading; any other loadLibrary of a removed lib is logged
    as a warning, never silently ignored.
 5. Splash: JRE-unpack call in SplashActivity is nopped when found;
    else, if SplashActivity references LauncherActivity, onCreate is
    short-circuited to open the menu directly. Fail-soft with a loud
    log when neither pattern exists (menu must still open; a splash
    that tries to unpack missing components is then a known risk,
    reported, not hidden).
 6. Anti-mixing guard, hard fail: ZaRust/zarust (case-insensitive),
    LogosForge, "DOWNLOADING " (invented UI text; anchored with the
    trailing space so original wording is not flagged),
    progress.txt / shell.log (boundary-anchored so the original
    Horizon "world-progress.txt" is not flagged), and Diamond in
    compound-identifier form (DiamondLauncher/DiamondHorizon/...).
    "Agree and Install" and bare "Diamond"/"Starling" may
    legitimately occur in the ORIGINAL host ("Agree and Install" is
    in the pristine host's own strings.xml; Diamond/Starling may be
    item/theme names), so those are baseline-diffed per file:
    occurrences already present in the pristine decoded tree are
    logged as host-original and allowed; any NEW occurrence (new
    file, or a higher count in the same file) introduced by planting
    fails the build hard. The planted engine/facts are scanned with
    the hard patterns plus "Agree and Install" (bare Diamond inside
    original engine strings is not mixing, so bare Diamond/Starling
    are not counted there).
    A libhorizon_android.so in the host also fails hard: that is the
    ZaRust engine, never part of original Reborn.
"""
import argparse
import hashlib
import pathlib
import re
import shutil
import sys

PACKAGE = "com.movtery.zalithlauncher"
ORIGINAL_VERSION_CODE = 142420
FACTS_NAME = "horizon-facts-26.4.1.zip"
LIB_ENTRY = "lib/arm64-v8a/libminecraft.so"
STUB_LOAD_LIBRARIES = {"exithook", "pojavexec", "pojavexec_awt"}

# Arm64 libs that belong to the Java runtime / Pojav / LWJGL / renderer
# stack and must go. Anything not matched is KEPT and logged: deleting
# an unknown lib the launcher menu needs would break the menu, while
# keeping a game-only lib only costs size.
REMOVE_LIB_RE = re.compile(
    r"^lib(?:pojavexec.*|exithook|awt.*|jawt|java.*|jvm|jli|instrument|"
    r"net|nio|zip|verify|management.*|splashscreen|lcinit|fontmanager|"
    r"javajpeg|lcms|mlib_image|attach|dt_socket|jdwp|jsig|j2gss|j2pcsc|"
    r"j2pkcs11|sunec|sctp|jimage|jdk.*|lwjgl.*|glfw.*|openal.*|stb.*|"
    r"tinyfiledialogs.*|jnidispatch.*|osmesa.*|gl4es.*|virgl.*|"
    r"renderer.*|angle.*|moltenvk.*|shaderc.*|spirv.*|vulkan.*|egl.*|"
    r"gles.*|freetype.*|ffi.*|jemalloc.*)\.so$",
    re.IGNORECASE,
)

# Never allowed anywhere, pristine host included: presence means a
# wrong/contaminated host or mixed source we added.
HARD_GUARD = [
    (rb"(?i)zarust", "ZaRust/zarust"),
    (rb"LogosForge", "LogosForge"),
    (rb"DOWNLOADING ", "DOWNLOADING<space> (invented download UI)"),
    (rb"(?<![\w-])progress\.txt", "progress.txt"),
    (rb"(?<![\w-])shell\.log", "shell.log"),
    (rb"Diamond(?:Launcher|Horizon|Forge)|(?:Horizon|Launcher)Diamond",
     "Diamond compound identifier"),
]
# Baseline-diffed per file against the pristine decoded host: counts
# already in the original host pass (host-original), any increase or
# new file fails hard. Third field: skip planted engine/facts when
# counting (bare Diamond/Starling inside original engine strings is
# not mixing; "Agree and Install" in the planted engine WOULD be an
# added mixed string, so it is counted there too).
BASELINE_GUARD = [
    (rb"Agree and Install", "Agree and Install", False),
    (rb"(?<![A-Za-z])Diamond(?![A-Za-z])", "bare Diamond", True),
    (rb"(?<![A-Za-z])Starling(?![A-Za-z])", "bare Starling", True),
]


def log(msg):
    print(f"plant-reborn: {msg}", flush=True)


def fail(msg):
    sys.exit(f"plant-reborn: FAIL {msg}")


# ---------------------------------------------------------------- tree
class Tree:
    def __init__(self, root: pathlib.Path):
        self.root = root
        if not (root / "AndroidManifest.xml").is_file():
            fail(f"{root} has no AndroidManifest.xml; not an apktool decode")
        self.smali_roots = sorted(
            p for p in root.iterdir()
            if p.is_dir() and re.fullmatch(r"smali(_classes\d+)?", p.name))
        if not self.smali_roots:
            fail(f"{root} has no smali*/ directory; not an apktool decode")
        self.smali_files = []
        for r in self.smali_roots:
            self.smali_files += sorted(r.rglob("*.smali"))
        if not self.smali_files:
            fail("decoded tree contains no .smali files")
        # descriptor -> (path, super_descriptor, text)
        self.classes = {}
        for p in self.smali_files:
            text = p.read_text(encoding="utf-8", errors="replace")
            m = re.search(r"^\.class\s+(?:[\w-]+\s+)*(L[\w/$]+;)", text, re.M)
            if not m:
                continue
            sup = re.search(r"^\.super\s+(L[\w/$]+;)", text, re.M)
            self.classes[m.group(1)] = (p, sup.group(1) if sup else None, text)
        log(f"decoded tree: {len(self.smali_files)} smali files, "
            f"{len(self.classes)} classes, roots "
            f"{[r.name for r in self.smali_roots]}")

    def find_class_file(self, filename):
        return [p for p in self.smali_files if p.name == filename]

    def descriptor_of(self, path):
        for desc, (p, _s, _t) in self.classes.items():
            if p == path:
                return desc
        return None

    def is_activity(self, desc, depth=0):
        """Proven Activity subclass via the tree's own .super chain."""
        if desc in ("Landroid/app/Activity;",
                    "Landroid/app/NativeActivity;",
                    "Landroidx/appcompat/app/AppCompatActivity;",
                    "Landroidx/activity/ComponentActivity;",
                    "Landroidx/fragment/app/FragmentActivity;"):
            return True
        if depth > 32 or desc not in self.classes:
            return False
        sup = self.classes[desc][1]
        return bool(sup) and self.is_activity(sup, depth + 1)


def parse_methods(text):
    """[(name, params, return, start, end, block_text)] for .method blocks."""
    out = []
    for m in re.finditer(
            r"^\.method\s+(?:[\w-]+\s+)*?([\w$<>]+)\(([^)]*)\)([\w/$;\[]+)\s*$",
            text, re.M):
        end = text.find("\n.end method", m.end())
        if end < 0:
            continue
        end = text.index("\n", end + 1) + 1 if "\n" in text[end + 1:] else len(text)
        out.append((m.group(1), m.group(2), m.group(3),
                    m.start(), end, text[m.start():end]))
    return out


def method_access(block):
    m = re.match(r"\.method\s+([^\n]*)", block)
    return m.group(1) if m else ""


def split_params(params):
    """Split a smali parameter descriptor list into type descriptors."""
    out, i = [], 0
    while i < len(params):
        if params[i] == "[":
            j = i
            while params[j] == "[":
                j += 1
            if params[j] == "L":
                j = params.index(";", j) + 1
            else:
                j += 1
            out.append(params[i:j]); i = j
        elif params[i] == "L":
            j = params.index(";", i) + 1
            out.append(params[i:j]); i = j
        else:
            out.append(params[i]); i += 1
    return out


# ---------------------------------------------------------------- guard
def scan_guard(root: pathlib.Path, skip_rel=()):
    """Return (hard_hits, baseline_counts) over every file under root.

    baseline_counts is keyed (relpath, label) so the final scan can
    diff per file: same file, same-or-lower count = host-original;
    new file or higher count = added by planting, fail hard."""
    hard, counts = [], {}
    skip = set(skip_rel)
    for p in sorted(root.rglob("*")):
        if not p.is_file():
            continue
        rel = p.relative_to(root).as_posix()
        data = p.read_bytes()
        for pat, label in HARD_GUARD:
            if re.search(pat, data) or re.search(pat, rel.encode()):
                hard.append((rel, label))
        for pat, label, skip_planted in BASELINE_GUARD:
            if skip_planted and rel in skip:
                continue  # planted engine/facts: not counted for these
            n = len(re.findall(pat, data)) + len(re.findall(pat, rel.encode()))
            if n:
                counts[(rel, label)] = n
    return hard, counts


def guard_baseline(root):
    hard, counts = scan_guard(root)
    if hard:
        fail("anti-mixing guard: pristine host already contains "
             + ", ".join(f"{label} in {rel}" for rel, label in hard)
             + " -- wrong/contaminated host, refusing to plant")
    for (rel, label), n in sorted(counts.items()):
        log(f"guard baseline: {label!r} x{n} in {rel} "
            "(host-original, allowed; any increase fails)")
    if not counts:
        log("guard baseline: no baseline-diffed strings in host")
    return counts


def guard_final(root, baseline_counts):
    hard, counts = scan_guard(
        root, skip_rel=(LIB_ENTRY, f"assets/{FACTS_NAME}"))
    if hard:
        fail("anti-mixing guard: mixed-project string(s) after plant: "
             + ", ".join(f"{label} in {rel}" for rel, label in hard))
    for key, n in sorted(counts.items()):
        if n > baseline_counts.get(key, 0):
            fail(f"anti-mixing guard: new {key[1]!r} occurrence(s) in "
                 f"{key[0]} ({baseline_counts.get(key, 0)} -> {n}); "
                 "planting introduced a mixed-project string")
    log("guard: hard patterns clean everywhere (incl. planted .so/facts), "
        "baseline-diffed strings no higher than pristine host "
        "(host-original occurrences allowed, added ones fail)")


# ---------------------------------------------------------------- manifest
def patch_manifest(root, version_code):
    path = root / "AndroidManifest.xml"
    text = path.read_text(encoding="utf-8")
    m = re.search(r'package="([^"]+)"', text)
    if not m:
        fail("manifest: no package attribute")
    if m.group(1) != PACKAGE:
        fail(f"manifest: package {m.group(1)!r} != {PACKAGE!r}; "
             "not the original Zalith Reborn host")
    if "HorizonGameActivity" in text:
        fail("manifest: HorizonGameActivity already declared; "
             "tree is not pristine")

    # versionCode in manifest (apktool may keep it only in apktool.yml)
    vm = re.search(r'android:versionCode="(\d+)"', text)
    if vm:
        text = text[:vm.start(1)] + str(version_code) + text[vm.end(1):]
        log(f"manifest: versionCode {vm.group(1)} -> {version_code}")
    else:
        log("manifest: no android:versionCode attribute (apktool.yml only)")

    # original game MainActivity entry: copy theme/orientation/configChanges
    main = None
    for am in re.finditer(r"<activity(?=[\s>])[^>]*?(/?)>", text, re.S):
        attrs = dict(re.findall(r'(android:[\w]+)="([^"]*)"', am.group(0)))
        name = attrs.get("android:name", "")
        if name == "MainActivity" or name.endswith(".MainActivity"):
            main = (name, attrs)
            break
    if main is None:
        fail("manifest: no activity named *.MainActivity; cannot copy "
             "theme/orientation/configChanges from the original game "
             "activity, refusing to invent them")
    main_name, main_attrs = main
    if main_name.startswith("."):
        main_fqcn = PACKAGE + main_name
    elif "." not in main_name:
        main_fqcn = f"{PACKAGE}.{main_name}"
    else:
        main_fqcn = main_name
    game_pkg = main_fqcn.rsplit(".", 1)[0]
    horizon_fqcn = f"{game_pkg}.HorizonGameActivity"
    copied = []
    for attr in ("android:theme", "android:screenOrientation",
                 "android:configChanges"):
        if attr in main_attrs:
            copied.append(f'{attr}="{main_attrs[attr]}"')
        else:
            log(f"manifest: MainActivity has no {attr}; not copied")
    process = main_attrs.get("android:process", ":game")
    if process != ":game":
        log(f"manifest: MainActivity process is {process!r}; "
            "HorizonGameActivity still uses :game per design")
    entry = (
        f'        <activity android:name="{horizon_fqcn}" '
        f'android:exported="false" android:process=":game"'
        + (" " + " ".join(copied) if copied else "") + ">\n"
        '            <meta-data android:name="android.app.lib_name" '
        'android:value="minecraft" />\n'
        "        </activity>\n")
    if "</application>" not in text:
        fail("manifest: no </application> to insert activity before")
    text = text.replace("</application>", entry + "    </application>", 1)
    path.write_text(text, encoding="utf-8")
    log(f"manifest: added {horizon_fqcn} (process :game, exported=false, "
        f"lib_name=minecraft, copied {copied or 'nothing'} from "
        f"{main_fqcn}); package/label/icon/versionName untouched")

    # apktool.yml versionInfo is what `apktool b` actually stamps
    yml = root / "apktool.yml"
    if yml.is_file():
        y = yml.read_text(encoding="utf-8")
        ym = re.search(r"(versionCode:\s*'?)([0-9]+)('?)", y)
        if ym:
            y = y[:ym.start(2)] + str(version_code) + y[ym.end(2):]
            yml.write_text(y, encoding="utf-8")
            log(f"apktool.yml: versionCode {ym.group(2)} -> {version_code}")
        else:
            log("apktool.yml: no versionCode line found; manifest value "
                "must carry it")
            if not vm:
                fail("neither manifest nor apktool.yml carries versionCode")
    elif not vm:
        fail("no apktool.yml and no manifest versionCode")
    return horizon_fqcn


# ---------------------------------------------------------------- play seam
def patch_play_seam(tree, horizon_desc):
    body = (
        "    .locals 2\n"
        "    new-instance v0, Landroid/content/Intent;\n"
        f"    const-class v1, {horizon_desc}\n"
        "    invoke-direct {v0, p0, v1}, Landroid/content/Intent;-><init>"
        "(Landroid/content/Context;Ljava/lang/Class;)V\n"
        "    invoke-virtual {p0, v0}, Landroid/app/Activity;"
        "->startActivity(Landroid/content/Intent;)V\n"
        "    return-void\n")

    def try_patch(path, desc, want_name=None):
        text = tree.classes[desc][2]
        for name, params, ret, start, end, block in parse_methods(text):
            if not params.endswith("LaunchGameEvent;") or ret != "V":
                continue
            if want_name and name != want_name:
                continue
            # keep .annotation/.param blocks, replace executable body
            head = block.split("\n", 1)[0] + "\n"
            keep = "".join(
                a.group(0) for a in re.finditer(
                    r"    \.annotation[^\n]*\n(?:.*\n)*?    \.end annotation\n"
                    r"|    \.param[^\n]*\n(?:    \.annotation[^\n]*\n"
                    r"(?:.*\n)*?    \.end annotation\n)?    \.end param\n",
                    block))
            new_block = head + keep + body + ".end method\n"
            path.write_text(text[:start] + new_block + text[end:],
                            encoding="utf-8")
            tree.classes[desc] = (path, tree.classes[desc][1],
                                  text[:start] + new_block + text[end:])
            return name, params
        return None

    # 1. exact seam: LauncherActivity.event(LaunchGameEvent)
    for p in tree.find_class_file("LauncherActivity.smali"):
        desc = tree.descriptor_of(p)
        if desc and tree.is_activity(desc):
            hit = try_patch(p, desc, want_name="event")
            if hit:
                log(f"play seam: {desc}->event({hit[1]}) replaced with "
                    "startActivity(HorizonGameActivity); Java "
                    "login/download path bypassed")
                return
            log(f"play seam: {desc} has no event(LaunchGameEvent) method; "
                "searching alternative handlers")
        elif desc:
            log(f"play seam: {desc} is not a proven Activity subclass; "
                "searching alternative handlers")

    # 2. alternative LaunchGameEvent handlers, Activity subclasses only
    candidates = []
    for desc, (p, _s, text) in sorted(tree.classes.items()):
        for name, params, ret, *_ in parse_methods(text):
            if params.endswith("LaunchGameEvent;") and ret == "V":
                candidates.append((desc, name, params, p,
                                   tree.is_activity(desc)))
    for desc, name, params, p, is_act in candidates:
        log(f"play seam candidate: {desc}->{name}({params})V "
            f"activity={is_act} file={p.relative_to(tree.root)}")
    for desc, name, params, p, is_act in candidates:
        if is_act:
            hit = try_patch(p, desc, want_name=name)
            if hit:
                log(f"play seam: alternative handler {desc}->{name} "
                    "patched to startActivity(HorizonGameActivity)")
                return
    fail("play seam: no LauncherActivity.event(LaunchGameEvent) and no "
         "alternative LaunchGameEvent handler in a proven Activity "
         f"subclass; candidates found: "
         f"{[(d, n) for d, n, *_ in candidates] or 'none'} -- refusing "
         "to guess the Play path")


# ---------------------------------------------------------------- overlay
def find_control_layout(tree):
    files = tree.find_class_file("ControlLayout.smali")
    if not files:
        fail("overlay: no ControlLayout.smali in decoded tree; the "
             "original Reborn control overlay cannot be attached and "
             "no substitute UI will be invented")
    descs = [(tree.descriptor_of(p), p) for p in files]
    descs = [(d, p) for d, p in descs if d]
    if len(descs) == 1:
        log(f"overlay: ControlLayout = {descs[0][0]}")
        return descs[0]
    # disambiguate by which one the original game MainActivity uses
    main_texts = [tree.classes[tree.descriptor_of(p)][2]
                  for p in tree.find_class_file("MainActivity.smali")
                  if tree.descriptor_of(p) in tree.classes]
    used = [(d, p) for d, p in descs
            if any(d in t for t in main_texts)]
    if len(used) == 1:
        log(f"overlay: {len(descs)} ControlLayout classes; MainActivity "
            f"uses {used[0][0]}")
        return used[0]
    fail(f"overlay: multiple ControlLayout classes {descs} and "
         "MainActivity does not disambiguate; refusing to guess")


def control_init_call(tree, control_desc, control_text):
    """Smali lines (using v0=control, v1/v2 scratch) or None.

    Preference: the exact load/setLayout/init call original MainActivity
    makes, with its const-string/int argument read from that smali.
    Else a public load*/setLayout*/init* method satisfiable from
    this/no-arg without inventing values. Else None (logged)."""
    methods = {(n, p): (r, method_access(b))
               for n, p, r, *_s, b in
               [(n, p, r, s, e, blk) for n, p, r, s, e, blk
                in parse_methods(control_text)]}
    interesting = re.compile(r"^(load|setLayout|init)")

    def satisfiable(name, params, consts):
        """consts: {arg_index: ('string'|'int', value)} from call site."""
        lines, regs = [], []
        for i, t in enumerate(split_params(params)):
            reg = f"v{1 + i}"
            if t in ("Landroid/content/Context;", "Landroid/app/Activity;"):
                regs.append("p0")
            elif i in consts and consts[i][0] == "string" \
                    and t == "Ljava/lang/String;":
                lines.append(f'    const-string {reg}, "{consts[i][1]}"')
                regs.append(reg)
            elif i in consts and consts[i][0] == "int" and t in "IZBCS":
                lines.append(f"    const {reg}, {consts[i][1]}")
                regs.append(reg)
            else:
                return None
        invoke = (f"    invoke-virtual {{v0"
                  + (", " + ", ".join(regs) if regs else "")
                  + f"}}, {control_desc}->{name}({params})V")
        return lines + [invoke]

    # 1. replicate MainActivity's own call
    for p in tree.find_class_file("MainActivity.smali"):
        desc = tree.descriptor_of(p)
        if desc not in tree.classes:
            continue
        lines = tree.classes[desc][2].splitlines()
        const_by_reg = {}
        for line in lines:
            cs = re.search(r'const-string\s+(\w+),\s*"([^"]*)"', line)
            if cs:
                const_by_reg[cs.group(1)] = ("string", cs.group(2))
            ci = re.search(r"const(?:/\d+)?\s+(\w+),\s*(-?0x[0-9a-fA-F]+|-?\d+)",
                           line)
            if ci:
                const_by_reg[ci.group(1)] = ("int", ci.group(2))
            inv = re.search(
                r"invoke-virtual\s*\{([^}]*)\},\s*"
                + re.escape(control_desc) + r"->(\w+)\(([^)]*)\)V", line)
            if inv and interesting.match(inv.group(2)):
                regs = [r.strip() for r in inv.group(1).split(",")]
                consts = {i: const_by_reg[r] for i, r in enumerate(regs[1:])
                          if r in const_by_reg}
                call = satisfiable(inv.group(2), inv.group(3), consts)
                if call:
                    log(f"overlay init: replicating MainActivity call "
                        f"{control_desc}->{inv.group(2)}({inv.group(3)})V "
                        f"with call-site constants {consts}")
                    return call
                log(f"overlay init: MainActivity calls "
                    f"{inv.group(2)}({inv.group(3)})V but its arguments "
                    "are not constants; cannot replicate without guessing")

    # 2. public load*/setLayout*/init* satisfiable from this / no-arg
    ranked = sorted(
        ((0 if n.startswith("load") else 1 if n.startswith("setLayout")
          else 2, n, p) for (n, p), (r, acc) in methods.items()
         if interesting.match(n) and r == "V" and "public" in acc
         and "static" not in acc))
    for _rank, name, params in ranked:
        call = satisfiable(name, params, {})
        if call:
            log(f"overlay init: using public {control_desc}->"
                f"{name}({params})V (no MainActivity call replicated)")
            return call
    log("overlay init: WARNING no replicable/public load*/setLayout*/"
        "init* method found on ControlLayout; attaching the view only "
        "(its constructor may load the default layout; unverified)")
    return None


def write_horizon_activity(tree, horizon_fqcn, control_desc, control_path):
    horizon_desc = "L" + horizon_fqcn.replace(".", "/") + ";"
    control_text = tree.classes[control_desc][2]
    ctors = [(p, method_access(b)) for n, p, r, *_x, b in
             [(n, p, r, s, e, blk) for n, p, r, s, e, blk
              in parse_methods(control_text)] if n == "<init>"]
    if any(p == "Landroid/content/Context;" for p, _a in ctors):
        ctor_call = [f"    invoke-direct {{v0, p0}}, {control_desc}"
                     "-><init>(Landroid/content/Context;)V"]
        log(f"overlay: ControlLayout constructor (Context) proven")
    elif any(p == "Landroid/content/Context;Landroid/util/AttributeSet;"
             for p, _a in ctors):
        ctor_call = ["    const/4 v2, 0x0",
                     f"    invoke-direct {{v0, p0, v2}}, {control_desc}"
                     "-><init>(Landroid/content/Context;"
                     "Landroid/util/AttributeSet;)V"]
        log("overlay: ControlLayout constructor (Context, AttributeSet) "
            "proven; passing null AttributeSet")
    elif any(p == "" for p, _a in ctors):
        ctor_call = [f"    invoke-direct {{v0}}, {control_desc}-><init>()V"]
        log("overlay: ControlLayout no-arg constructor proven")
    else:
        fail(f"overlay: ControlLayout constructors {[p for p, _ in ctors]} "
             "include none of (Context)/(Context,AttributeSet)/(); "
             "refusing to guess instantiation")

    init_call = control_init_call(tree, control_desc, control_text) or []
    # same smali root as LauncherActivity (its dex), package path of class
    launcher = tree.find_class_file("LauncherActivity.smali")
    root = launcher[0].parents[1] if launcher else tree.smali_roots[0]
    # parents[1] is wrong if package depth != 1; walk up to smali root
    if launcher:
        for parent in launcher[0].parents:
            if parent in tree.smali_roots:
                root = parent
                break
    out = root / (horizon_fqcn.replace(".", "/") + ".smali")
    if out.exists():
        fail(f"overlay: {out} already exists; tree is not pristine")
    out.parent.mkdir(parents=True, exist_ok=True)
    smali = f""".class public {horizon_desc}
.super Landroid/app/NativeActivity;

.field private controlLayout:{control_desc}

.method public constructor <init>()V
    .locals 0
    invoke-direct {{p0}}, Landroid/app/NativeActivity;-><init>()V
    return-void
.end method

.method private applyFullscreen()V
    .locals 2
    invoke-virtual {{p0}}, Landroid/app/Activity;->getWindow()Landroid/view/Window;
    move-result-object v0
    invoke-virtual {{v0}}, Landroid/view/Window;->getDecorView()Landroid/view/View;
    move-result-object v0
    const/16 v1, 0x1706
    invoke-virtual {{v0, v1}}, Landroid/view/View;->setSystemUiVisibility(I)V
    return-void
.end method

.method public onWindowFocusChanged(Z)V
    .locals 0
    if-eqz p1, :cond_0
    invoke-direct {{p0}}, {horizon_desc}->applyFullscreen()V
    :cond_0
    return-void
.end method

.method protected onCreate(Landroid/os/Bundle;)V
    .locals 3
    invoke-super {{p0, p1}}, Landroid/app/NativeActivity;->onCreate(Landroid/os/Bundle;)V
    invoke-direct {{p0}}, {horizon_desc}->applyFullscreen()V
    new-instance v0, {control_desc}
{chr(10).join(ctor_call)}
    iput-object v0, p0, {horizon_desc}->controlLayout:{control_desc}
    new-instance v1, Landroid/widget/FrameLayout$LayoutParams;
    const/4 v2, -0x1
    invoke-direct {{v1, v2, v2}}, Landroid/widget/FrameLayout$LayoutParams;-><init>(II)V
    invoke-virtual {{p0, v0, v1}}, Landroid/app/Activity;->addContentView(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V
{chr(10).join(init_call) + chr(10) if init_call else ''}    return-void
.end method
"""
    out.write_text(smali, encoding="utf-8")
    log(f"overlay: wrote {out.relative_to(tree.root)} extends "
        "NativeActivity; original ControlLayout attached in the same "
        "activity via addContentView MATCH_PARENT, immersive flags "
        "0x1706 (sticky|fullscreen|hide-nav|layout-*)")
    return horizon_desc


# ---------------------------------------------------------------- java out
def remove_java(tree, lib_src, facts_src):
    root = tree.root
    components = root / "assets" / "components"
    if components.is_dir():
        size = sum(p.stat().st_size for p in components.rglob("*")
                   if p.is_file())
        shutil.rmtree(components)
        log(f"java: removed assets/components/ ({size} bytes JRE/LWJGL)")
    else:
        log("java: WARNING assets/components/ not present; host layout "
            "differs from the documented Reborn host")

    lib_root = root / "lib"
    removed, kept = [], []
    if lib_root.is_dir():
        for abi_dir in sorted(p for p in lib_root.iterdir() if p.is_dir()):
            if abi_dir.name != "arm64-v8a":
                removed += [f"lib/{abi_dir.name}/{p.name}"
                            for p in abi_dir.rglob("*") if p.is_file()]
                shutil.rmtree(abi_dir)
                continue
            for p in sorted(abi_dir.iterdir()):
                if p.name == "libhorizon_android.so":
                    fail("java: lib/arm64-v8a/libhorizon_android.so in "
                         "host -- that is the ZaRust engine; this tree "
                         "is contaminated, refusing to plant")
                if p.name == "libminecraft.so" or REMOVE_LIB_RE.match(p.name):
                    removed.append(f"lib/arm64-v8a/{p.name}")
                    p.unlink()
                elif p.is_file():
                    kept.append(p.name)
    log(f"java: removed libs {removed}")
    log(f"java: kept arm64 libs (launcher menu may need them; audit "
        f"this list) {kept}")

    for src, rel in ((lib_src, LIB_ENTRY), (facts_src, f"assets/{FACTS_NAME}")):
        data = pathlib.Path(src).read_bytes()
        if not data:
            fail(f"plant: {src} is empty")
        dest = root / rel
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(data)
        log(f"plant: {rel} {len(data)} bytes sha256 "
            f"{hashlib.sha256(data).hexdigest()[:16]} byte-identical")
    return removed


def stub_load_libraries(tree, removed_libs):
    kept_arm64 = {q.name for q in (tree.root / "lib" / "arm64-v8a").glob("*.so")} \
        if (tree.root / "lib" / "arm64-v8a").is_dir() else set()
    removed_names = {pathlib.Path(r).name[3:-3] for r in removed_libs
                     if r.startswith("lib/arm64-v8a/") and r.endswith(".so")
                     and pathlib.Path(r).name.startswith("lib")
                     and pathlib.Path(r).name not in kept_arm64}
    stubbed, warned = [], []
    for desc, (path, _s, text) in sorted(tree.classes.items()):
        lines = text.splitlines(keepends=True)
        changed = False
        const_by_reg = {}
        for i, line in enumerate(lines):
            cs = re.search(r'const-string\s+(\w+),\s*"([^"]*)"', line)
            if cs:
                const_by_reg[cs.group(1)] = cs.group(2)
            inv = re.search(
                r"invoke-static\s*\{(\w+)\},\s*Ljava/lang/System;"
                r"->loadLibrary\(Ljava/lang/String;\)V", line)
            if inv:
                name = const_by_reg.get(inv.group(1))
                if name in STUB_LOAD_LIBRARIES:
                    indent = line[:len(line) - len(line.lstrip())]
                    lines[i] = (f"{indent}nop  # plant-reborn: "
                                f"loadLibrary(\"{name}\") removed with "
                                "the Java runtime\n")
                    changed = True
                    stubbed.append(f"{desc} loadLibrary({name})")
                elif name in removed_names:
                    warned.append(f"{desc} loadLibrary({name})")
        if changed:
            new_text = "".join(lines)
            path.write_text(new_text, encoding="utf-8")
            tree.classes[desc] = (path, tree.classes[desc][1], new_text)
    if stubbed:
        log(f"java: stubbed removed-runtime loadLibrary calls {stubbed}")
    else:
        log("java: WARNING no loadLibrary(exithook/pojavexec*) call "
            "found to stub; if JREUtils was renamed/obfuscated its "
            "<clinit> may still crash -- check first launch log")
    for w in warned:
        log(f"java: WARNING {w} loads a removed lib and was NOT "
            "stubbed (only exithook/pojavexec* are stubbed by design); "
            "verify this class is unreachable from the menu")


# ---------------------------------------------------------------- splash
def bypass_splash(tree):
    files = tree.find_class_file("SplashActivity.smali")
    if not files:
        log("splash: WARNING no SplashActivity.smali; nothing to bypass "
            "(menu entry is then whatever the manifest declares)")
        return
    for p in files:
        desc = tree.descriptor_of(p)
        if desc not in tree.classes:
            continue
        text = tree.classes[desc][2]
        lines = text.splitlines(keepends=True)
        # 1. surgical: nop a JRE unpack/extract/install invoke
        for i, line in enumerate(lines):
            inv = re.search(
                r"invoke-\w+\s*\{[^}]*\},\s*(L[\w/$]+;)->(\w+)\([^)]*\)"
                r"([\w/$;\[]+)", line)
            if inv and re.search(r"(?i)unpack|extract|install.*jre|"
                                 r"jre.*(install|extract|unpack)|"
                                 r"setup.*runtime", inv.group(2)):
                indent = line[:len(line) - len(line.lstrip())]
                ret = inv.group(3)
                nxt = next((j for j in range(i + 1, min(i + 4, len(lines)))
                            if lines[j].strip()), None)
                move = (re.search(r"move-result(?:-object|-wide)?\s+(\w+)",
                                  lines[nxt]) if nxt is not None else None)
                if ret == "V" and not move:
                    lines[i] = (f"{indent}nop  # plant-reborn: JRE unpack "
                                f"{inv.group(2)} bypassed\n")
                elif move and ret in ("Z", "I", "B", "C", "S"):
                    lines[i] = (f"{indent}const/4 {move.group(1)}, 0x1"
                                "  # plant-reborn: JRE unpack "
                                f"{inv.group(2)} bypassed, success assumed\n")
                    lines[nxt] = ""
                    log(f"splash: WARNING unpack {inv.group(2)} returned "
                        f"{ret}; substituted constant success -- verify "
                        "splash flow on device")
                else:
                    log(f"splash: unpack-like call {inv.group(2)} returns "
                        f"{ret} with move-result pattern not safely "
                        "substitutable; leaving it")
                    continue
                new_text = "".join(lines)
                p.write_text(new_text, encoding="utf-8")
                tree.classes[desc] = (p, tree.classes[desc][1], new_text)
                log(f"splash: bypassed JRE unpack call {inv.group(1)}->"
                    f"{inv.group(2)} in {desc} rest of splash init kept")
                return
        # 2. fallback: short-circuit onCreate to the menu, if the splash
        #    itself references LauncherActivity
        launcher = [tree.descriptor_of(q) for q in
                    tree.find_class_file("LauncherActivity.smali")]
        launcher = [d for d in launcher if d]
        if launcher and launcher[0] in text:
            for name, params, ret, start, end, block in parse_methods(text):
                if name == "onCreate" and params == "Landroid/os/Bundle;":
                    head = block.split("\n", 1)[0] + "\n"
                    keep = "".join(
                        a.group(0) for a in re.finditer(
                            r"    \.annotation[^\n]*\n(?:.*\n)*?"
                            r"    \.end annotation\n", block))
                    super_desc = tree.classes[desc][1]
                    body = (
                        "    .locals 2\n"
                        f"    invoke-super {{p0, p1}}, {super_desc}"
                        "->onCreate(Landroid/os/Bundle;)V\n"
                        "    new-instance v0, Landroid/content/Intent;\n"
                        f"    const-class v1, {launcher[0]}\n"
                        "    invoke-direct {v0, p0, v1}, "
                        "Landroid/content/Intent;-><init>"
                        "(Landroid/content/Context;Ljava/lang/Class;)V\n"
                        "    invoke-virtual {p0, v0}, Landroid/app/"
                        "Activity;->startActivity"
                        "(Landroid/content/Intent;)V\n"
                        "    invoke-virtual {p0}, Landroid/app/Activity;"
                        "->finish()V\n"
                        "    return-void\n")
                    new_text = (text[:start] + head + keep + body
                                + ".end method\n" + text[end:])
                    p.write_text(new_text, encoding="utf-8")
                    tree.classes[desc] = (p, super_desc, new_text)
                    log("splash: WARNING no unpack call identified; "
                        "SplashActivity.onCreate short-circuited to "
                        "LauncherActivity+finish (all splash init "
                        "skipped, incl. any non-JRE setup -- verify "
                        "control-layout defaults on device)")
                    return
        log(f"splash: WARNING {desc} has neither an identifiable JRE "
            "unpack call nor a LauncherActivity reference; left "
            "untouched (fail-soft) -- it may try to unpack the removed "
            "components; menu opening must be verified on device")


# ---------------------------------------------------------------- main
def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--decoded", required=True,
                    help="apktool-decoded host directory (modified in place)")
    ap.add_argument("--lib", required=True, help="libminecraft.so to plant")
    ap.add_argument("--facts", required=True,
                    help="horizon-facts-26.4.1.zip to plant")
    ap.add_argument("--version-code", type=int, required=True)
    a = ap.parse_args()

    root = pathlib.Path(a.decoded)
    if a.version_code <= ORIGINAL_VERSION_CODE:
        fail(f"version-code {a.version_code} <= original Reborn "
             f"{ORIGINAL_VERSION_CODE}; install-over would be a downgrade")
    if pathlib.Path(a.facts).name != FACTS_NAME:
        log(f"plant: WARNING facts file named "
            f"{pathlib.Path(a.facts).name!r}, planted as {FACTS_NAME!r}")

    baseline_counts = guard_baseline(root)
    tree = Tree(root)
    horizon_fqcn = patch_manifest(root, a.version_code)
    control_desc, control_path = find_control_layout(tree)
    horizon_desc = write_horizon_activity(
        tree, horizon_fqcn, control_desc, control_path)
    patch_play_seam(tree, horizon_desc)
    removed_libs = remove_java(tree, a.lib, a.facts)
    stub_load_libraries(tree, removed_libs)
    bypass_splash(tree)
    guard_final(root, baseline_counts)
    log("OK: engine+facts planted, Play seam -> HorizonGameActivity, "
        "original ControlLayout overlay in the same activity, Java "
        "runtime removed. NOT proven: smali assembly (apktool b), "
        "menu opening, overlay touch, engine start -- device/CI proof "
        "still owed")


if __name__ == "__main__":
    main()
