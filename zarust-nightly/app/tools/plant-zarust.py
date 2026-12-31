#!/usr/bin/env python3
"""Plant nightly engine into ZaRust launcher APK by direct zip surgery.

Run #2 failed in Plant at apktool rebuild: aapt2 attribute not found.
ZaRust resources were compiled with a newer toolchain than apktool's
bundled aapt2 understands, so resources must NOT be decoded/rebuilt.
This script never touches res/ and never rebuilds resources.arsc
structure: it copies every entry byte-for-byte except
  * AndroidManifest.xml  - binary AXML edited in place (see below),
  * classes*.dex         - string_data 26.3 -> 26.4.1, checksums fixed,
  * resources.arsc       - global string pool strings 26.3 -> 26.4.1,
                           package chunk copied byte-for-byte,
  * assets text files    - 26.3 -> 26.4.1,
and it removes the old engine (libhorizon_android.so), the old facts
(assets/engine-data.zip) and old signatures, then adds the nightly
engine lib/arm64-v8a/libminecraft.so + assets/horizon-facts-26.4.1.zip.
No original 26.4.1 part is removed; only old-version parts go.

Manifest: real ZaRust has no android.app.lib_name; Play launches
VMActivity (SDL, loads the old engine). We rename that activity entry
to VMActivityLegacy, declare android.app.NativeActivity with
lib_name=minecraft meta-data, and add an activity-alias owning the
original VMActivity component name targeting NativeActivity, copying
theme/process/orientation/configChanges from the original entry.
Launcher menu/UI/component names stay exactly as shipped.
"""
import argparse, hashlib, pathlib, struct, sys, zipfile, zlib

OLD = "26" + ".3"
NEW = "26.4.1"
VM = "com.movtery.zalithlauncher.ui.activities.VMActivity"
NATIVE = "android.app.NativeActivity"
LIB_META = "android.app.lib_name"
LIB_NAME = "minecraft"
ANDROID_NS = "http://schemas.android.com/apk/res/android"

def fail(msg):
    sys.exit("plant: FAIL " + msg)

def replace_old_bytes(data: bytes) -> bytes:
    return (data.replace((OLD + "-rust").encode(), NEW.encode())
                .replace((OLD + "-Rust").encode(), NEW.encode())
                .replace(OLD.encode(), NEW.encode()))

# ---------- binary AXML ----------
def parse_pool(d, off):
    typ, hsize, size = struct.unpack_from("<HHI", d, off)
    if typ != 0x0001:
        fail("manifest: first chunk is not a string pool")
    scount, stylecount, flags, sstart, stylestart = struct.unpack_from("<IIIII", d, off + 8)
    if stylecount:
        fail("manifest: styled string pool not supported")
    offs = struct.unpack_from("<%dI" % scount, d, off + hsize)
    strs = []
    for o in offs:
        pos = off + sstart + o
        if flags & 0x100:  # UTF-8
            def read_len(pos):
                v = d[pos]; pos += 1
                if v & 0x80:
                    v = ((v & 0x7f) << 8) | d[pos]; pos += 1
                return v, pos
            _clen, pos = read_len(pos)
            blen, pos = read_len(pos)
            strs.append(d[pos:pos + blen].decode("utf-8", "replace"))
        else:  # UTF-16
            ln = struct.unpack_from("<H", d, pos)[0]; pos += 2
            if ln & 0x8000:
                ln = ((ln & 0x7fff) << 16) | struct.unpack_from("<H", d, pos)[0]; pos += 2
            strs.append(d[pos:pos + 2 * ln].decode("utf-16-le", "replace"))
    return strs, flags, size

def build_pool(strs, flags):
    utf8 = bool(flags & 0x100)
    offsets, blob = [], bytearray()
    for s in strs:
        offsets.append(len(blob))
        if utf8:
            b = s.encode("utf-8")
            for ln in (len(s), len(b)):
                if ln >= 0x80:
                    blob += bytes([0x80 | (ln >> 8), ln & 0xff])
                else:
                    blob.append(ln)
            blob += b + b"\x00"
        else:
            b = s.encode("utf-16-le")
            ln = len(b) // 2
            if ln >= 0x8000:
                blob += struct.pack("<HH", 0x8000 | (ln >> 16), ln & 0xffff)
            else:
                blob += struct.pack("<H", ln)
            blob += b + b"\x00\x00"
    while len(blob) % 4:
        blob.append(0)
    hsize = 28
    sstart = hsize + 4 * len(strs)
    size = sstart + len(blob)
    out = struct.pack("<HHIIIII", 0x0001, hsize, size, len(strs), 0, flags, sstart)
    out += struct.pack("<I", 0)  # stylesStart
    out += struct.pack("<%dI" % len(strs), *offsets)
    out += bytes(blob)
    assert len(out) == size
    return out

def patch_manifest(d: bytes, version_code: int) -> bytes:
    if len(d) < 8 or struct.unpack_from("<HHI", d, 0)[0] != 0x0003:
        fail("manifest: not binary AXML")
    strs, flags, poolsize = parse_pool(d, 8)
    rest_off = 8 + poolsize
    # resource map chunk follows the pool; keep it byte-for-byte.
    # New strings are appended after existing ones, and none of them is
    # an android attribute name, so the map stays valid as-is.
    typ, _hs, resmap_size = struct.unpack_from("<HHI", d, rest_off)
    if typ != 0x0180:
        fail("manifest: no resource map after string pool")
    body = bytearray(d[rest_off:])  # resmap + all nodes, edited below

    def sidx(s):
        if s not in strs:
            strs.append(s)
        return strs.index(s)

    # walk nodes in body; node offsets are body-relative
    nodes = []
    off = resmap_size
    while off < len(body):
        typ, hsize, size = struct.unpack_from("<HHI", body, off)
        if size <= 0:
            fail("manifest: bad chunk size")
        nodes.append((off, typ, hsize, size))
        off += size

    def elem_name(off):
        name = struct.unpack_from("<I", body, off + 20)[0]
        return strs[name] if name < len(strs) else None

    def attrs(off):
        astart, asize, acount = struct.unpack_from("<HHH", body, off + 24)
        out = []
        for i in range(acount):
            ao = off + 16 + astart + i * asize
            ans, aname, raw = struct.unpack_from("<III", body, ao)
            vsize, vzero, vtype, vdata = struct.unpack_from("<HBBI", body, ao + 12)
            out.append(dict(off=ao, ns=ans, name=aname, raw=raw,
                            vtype=vtype, vdata=vdata))
        return out

    # versionCode + find VMActivity / application end
    vm_off = None
    app_end_off = None
    depth = 0
    for off, typ, hsize, size in nodes:
        if typ == 0x0102:  # start element
            el = elem_name(off)
            for a in attrs(off):
                if strs[a["name"]] == "versionCode" and el == "manifest":
                    struct.pack_into("<I", body, a["off"] + 16, version_code)
            if el == "activity":
                for a in attrs(off):
                    if strs[a["name"]] == "name" and a["raw"] != 0xffffffff \
                            and strs[a["raw"]] == VM:
                        vm_off = off
            depth += 1
        elif typ == 0x0103:  # end element
            depth -= 1
            if elem_name(off) == "application":
                app_end_off = off
    if vm_off is None:
        fail("manifest: VMActivity activity not found; not a ZaRust host")
    if app_end_off is None:
        fail("manifest: no </application>")

    vm_attrs = {strs[a["name"]]: a for a in attrs(vm_off)}
    # rename original entry so the alias can own the component name
    legacy_idx = sidx(VM + "Legacy")
    name_attr = vm_attrs["name"]
    struct.pack_into("<I", body, name_attr["off"] + 8, legacy_idx)   # rawValue
    struct.pack_into("<I", body, name_attr["off"] + 16, legacy_idx)  # typed data

    ns_idx = sidx(ANDROID_NS)
    def make_attr(name, raw_idx, vtype, vdata):
        return struct.pack("<IIIHBBI", ns_idx, sidx(name), raw_idx, 8, 0, vtype, vdata)

    def str_attr(name, value):
        vi = sidx(value)
        return make_attr(name, vi, 0x03, vi)

    def bool_attr(name, value):
        return make_attr(name, 0xffffffff, 0x12, 0xffffffff if value else 0)

    def copy_attr(name):
        a = vm_attrs.get(name)
        if a is None:
            return None
        return bytes(body[a["off"]:a["off"] + 20])

    def start_elem(el, attr_blobs):
        blob = b"".join(attr_blobs)
        size = 36 + len(blob)
        hdr = struct.pack("<HHI", 0x0102, 16, size)
        hdr += struct.pack("<II", 0, 0xffffffff)          # line, comment
        hdr += struct.pack("<II", 0xffffffff, sidx(el))   # ns, name
        hdr += struct.pack("<HHHHHH", 20, 20, len(attr_blobs), 0, 0, 0)
        return hdr + blob

    def end_elem(el):
        return struct.pack("<HHIII", 0x0103, 16, 24, 0, 0xffffffff) + \
               struct.pack("<II", 0xffffffff, sidx(el))

    def meta_lib():
        return (start_elem("meta-data", [str_attr("name", LIB_META),
                                         str_attr("value", LIB_NAME)])
                + end_elem("meta-data"))

    inherited = [b for b in (copy_attr("theme"), copy_attr("process"),
                             copy_attr("screenOrientation"),
                             copy_attr("configChanges")) if b]
    native = (start_elem("activity",
                         [str_attr("name", NATIVE), bool_attr("exported", False)]
                         + inherited)
              + meta_lib() + end_elem("activity"))
    alias = (start_elem("activity-alias",
                        [str_attr("name", VM), bool_attr("exported", False),
                         str_attr("targetActivity", NATIVE)] + inherited)
             + meta_lib() + end_elem("activity-alias"))

    new_body = bytes(body[:app_end_off]) + native + alias + bytes(body[app_end_off:])
    pool = build_pool(strs, flags)
    total = 8 + len(pool) + len(new_body)
    return struct.pack("<HHI", 0x0003, 8, total) + pool + new_body

# ---------- dex ----------
def read_uleb(d, pos):
    v = shift = 0
    while True:
        b = d[pos]; pos += 1
        v |= (b & 0x7f) << shift; shift += 7
        if not (b & 0x80):
            return v, pos

def write_uleb(v):
    out = bytearray()
    while True:
        b = v & 0x7f; v >>= 7
        if v:
            out.append(b | 0x80)
        else:
            out.append(b); return bytes(out)

def patch_dex(d: bytes) -> bytes:
    if d[:4] != b"dex\n":
        fail("dex: bad magic")
    d = bytearray(d)
    sids_size, sids_off = struct.unpack_from("<II", d, 56)
    changed = 0
    for i in range(sids_size):
        off = struct.unpack_from("<I", d, sids_off + 4 * i)[0]
        _ln, pos = read_uleb(d, off)
        end = d.index(0, pos)
        raw = bytes(d[pos:end])
        if OLD.encode() not in raw:
            continue
        new = replace_old_bytes(raw)
        # append replacement string_data at EOF (4-aligned)
        while len(d) % 4:
            d.append(0)
        new_off = len(d)
        utf16_len = len(new.decode("utf-8", "surrogatepass")
                        .encode("utf-16-le", "surrogatepass")) // 2
        d += write_uleb(utf16_len) + new + b"\x00"
        struct.pack_into("<I", d, sids_off + 4 * i, new_off)
        for j in range(off, end + 1):  # erase old bytes total
            d[j] = 0
        changed += 1
    if OLD.encode() in bytes(d):
        fail("dex: old version bytes remain after patch")
    struct.pack_into("<I", d, 32, len(d))                    # file_size
    data_off = struct.unpack_from("<I", d, 108)[0]
    struct.pack_into("<I", d, 104, len(d) - data_off)        # data_size
    d[12:32] = hashlib.sha1(bytes(d[32:])).digest()          # signature
    struct.pack_into("<I", d, 8, zlib.adler32(bytes(d[12:])))  # checksum
    print(f"plant: dex strings patched {changed}")
    return bytes(d)

# ---------- resources.arsc (global pool only, no rebuild) ----------
def patch_arsc(d: bytes) -> bytes:
    typ, hsize, size = struct.unpack_from("<HHI", d, 0)
    if typ != 0x0002:
        fail("arsc: bad header")
    strs, flags, poolsize = parse_pool(d, hsize)
    new_strs = [replace_old_bytes(s.encode()).decode() for s in strs]
    changed = sum(1 for a, b in zip(strs, new_strs) if a != b)
    pool = build_pool(new_strs, flags)
    rest = d[hsize + poolsize:]  # package chunk, byte-for-byte
    total = hsize + len(pool) + len(rest)
    out = struct.pack("<HHI", typ, hsize, total) + d[8:hsize] + pool + rest
    if OLD.encode() in out or OLD.encode("utf-16-le") in out:
        fail("arsc: old version remains after pool patch")
    print(f"plant: arsc global-pool strings patched {changed}, "
          f"package chunk untouched ({len(rest)} bytes)")
    return out

# ---------- main zip surgery ----------
ap = argparse.ArgumentParser()
ap.add_argument("--apk", required=True)
ap.add_argument("--lib", required=True)
ap.add_argument("--facts", required=True)
ap.add_argument("--version-code", type=int, required=True)
ap.add_argument("--out", required=True)
a = ap.parse_args()

lib_bytes = pathlib.Path(a.lib).read_bytes()
facts_bytes = pathlib.Path(a.facts).read_bytes()
if not lib_bytes or not facts_bytes:
    fail("engine lib or facts empty")

zin = zipfile.ZipFile(a.apk)
names = zin.namelist()
if "lib/arm64-v8a/libhorizon_android.so" not in names:
    fail("old engine libhorizon_android.so missing; not a ZaRust host")
if "AndroidManifest.xml" not in names or "resources.arsc" not in names:
    fail("manifest/resources.arsc missing; not a ZaRust host")

removed, kept = [], 0
with zipfile.ZipFile(a.out, "w") as zout:
    for info in zin.infolist():
        n = info.filename
        base = n.rsplit("/", 1)[-1]
        if (n == "lib/arm64-v8a/libhorizon_android.so"
                or n == "assets/engine-data.zip"          # old facts
                or OLD in n
                or ("horizon-facts-" in n and NEW not in n)
                or n in ("lib/arm64-v8a/libminecraft.so",
                          f"assets/horizon-facts-{NEW}.zip")
                or (n.startswith("META-INF/") and
                    (base == "MANIFEST.MF" or base.endswith(
                        (".SF", ".RSA", ".DSA", ".EC"))))):
            removed.append(n)
            continue
        data = zin.read(n)
        if n == "AndroidManifest.xml":
            data = patch_manifest(data, a.version_code)
        elif n.endswith(".dex") and "/" not in n:
            data = patch_dex(data)
        elif n == "resources.arsc":
            data = patch_arsc(data)
        elif n.startswith("assets/") and n.rsplit(".", 1)[-1] in (
                "csv", "json", "txt", "md", "xml", "properties"):
            data = replace_old_bytes(data)
        # preserve original compression (stored stays stored: arsc/png)
        zi = zipfile.ZipInfo(n, date_time=info.date_time)
        zi.compress_type = info.compress_type
        zi.external_attr = info.external_attr
        zi.create_system = info.create_system
        zout.writestr(zi, data)
        kept += 1
    for n, data in (("lib/arm64-v8a/libminecraft.so", lib_bytes),
                    (f"assets/horizon-facts-{NEW}.zip", facts_bytes)):
        zi = zipfile.ZipInfo(n)
        zi.compress_type = zipfile.ZIP_DEFLATED
        zi.external_attr = 0o644 << 16
        zout.writestr(zi, data)

# hard audit: no old version in the LAUNCHER, 26.4.1 parts present+whole.
# The nightly engine/facts are original 26.4.1 parts: never modified and
# never content-scanned for the old version (run #3 flagged libminecraft.so
# itself -- its own binary legitimately contains those bytes). Entry NAMES
# are still checked for every entry, launcher contents fully checked.
NEW_PARTS = {"lib/arm64-v8a/libminecraft.so", f"assets/horizon-facts-{NEW}.zip"}
z = zipfile.ZipFile(a.out)
for n in z.namelist():
    if OLD in n:
        fail(f"old version remains in entry name {n}")
    if n in NEW_PARTS:
        continue
    data = z.read(n)
    if OLD.encode() in data or OLD.encode("utf-16-le") in data:
        fail(f"old version remains in launcher entry {n}")
if z.read("lib/arm64-v8a/libminecraft.so") != lib_bytes:
    fail("engine 26.4.1 not byte-identical after plant")
if z.read(f"assets/horizon-facts-{NEW}.zip") != facts_bytes:
    fail("facts 26.4.1 not byte-identical after plant")
for need in ("lib/arm64-v8a/libminecraft.so", f"assets/horizon-facts-{NEW}.zip",
             "resources.arsc", "AndroidManifest.xml"):
    if need not in z.namelist():
        fail(f"missing {need}")
man = z.read("AndroidManifest.xml")
for s in (NATIVE, LIB_META, VM):
    if s.encode("utf-16-le") not in man:
        fail(f"manifest missing {s}")
print(f"plant: OK kept {kept} entries untouched-by-rebuild, removed {removed}, "
      f"engine+facts {NEW} planted byte-identical, launcher old-version clean")
