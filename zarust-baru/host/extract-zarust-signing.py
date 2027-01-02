#!/usr/bin/env python3
"""Extract the EXISTING ZaRust signing password for CI signing.

The original ZaRust build (branch `zarust` of this repo) already
carries its signing config in scrcpy-remote-mod/zarust/horizon-mod.patch
(gradle signingConfig for the original zarust.jks, alias `zarust`)
and the key itself as zarust.jks.b64 next to it. Ben accepted that
key living in the public build repo on 2026-12-09; the key must
never be regenerated (a new key forces uninstall).

This tool only reads that existing patch at CI runtime and writes
the password to a private temp file for apksigner. The workflow
points both --ks-pass file: and --key-pass file: at that same
file, and apksigner reads one line per password, so the file
carries the (identical) store/key password on two lines; a
one-line file hits EOF on the key password.
The password is never printed, never written into this project,
and never committed anywhere new. If the secret
ZARUST_KEYSTORE_PASSWORD is set, the workflow uses that instead
and this tool is not needed.
"""
import argparse
import os
import re
import sys


def fail(msg):
    sys.exit(f"extract-zarust-signing: FAIL {msg}")


ap = argparse.ArgumentParser()
ap.add_argument("--patch", required=True,
                help="horizon-mod.patch from branch zarust")
ap.add_argument("--out", required=True,
                help="private temp file to write the password into")
a = ap.parse_args()

try:
    text = open(a.patch, encoding="utf-8", errors="strict").read()
except OSError as e:
    fail(f"cannot read patch: {e}")

# Anchor on the original ZaRust signing block, not any other
# signingConfig in the patch (upstream debug/release configs also
# carry storePassword literals for other keys).
anchor = text.find("zarust.jks next to this file")
if anchor < 0:
    anchor = text.find("val zarustKey")
if anchor < 0:
    fail("original ZaRust signing block not found in patch; "
         "refusing to guess a password")
block = text[anchor:anchor + 4000]


def grab(name):
    m = re.search(name + r'\s*=\s*"([^"]+)"', block)
    return m.group(1) if m else None


store_password = grab("storePassword")
key_password = grab("keyPassword")
key_alias = grab("keyAlias")
if not store_password or not key_password:
    fail("storePassword/keyPassword not found in ZaRust signing block")
if store_password != key_password:
    fail("storePassword and keyPassword differ in ZaRust signing "
         "block; refusing to guess")
if key_alias != "zarust":
    fail(f"keyAlias is {key_alias!r}, expected 'zarust'")

fd = os.open(a.out, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
try:
    # Two lines: line 1 = keystore password, line 2 = key password.
    # apksigner consumes one line per file: password from the same
    # file; one line only = EOF on the key password.
    os.write(fd, (store_password + "\n" + key_password + "\n").encode())
finally:
    os.close(fd)
print("extract-zarust-signing: OK existing ZaRust signing password "
      "written to private temp file, two lines for ks/key "
      "(alias zarust, value not printed)")
