#!/usr/bin/env python3
"""Fetch the Zalith Reborn 1.4.4.0-TOWO APK from Appteka, hash-pinned.

Ben's order 2026-12-30: the Reborn menu APK is the host; our own Horizon
port (libminecraft.so) gets planted into it in CI. The download link on
https://appteka.store/apps/d4cr285417/download is signed and expiring
(/download/<id>/<file>.apk?e=...&s=...), so it must never be hardcoded:
this script fetches the download page fresh, parses the .apk link out of
it, downloads the APK, and fails HARD unless the SHA-256 is exactly the
audited file (AUDIT-reborn.md, 2026-12-30):

    29d9a74e65a98363aeeac7f0321841644b0cf051153e6f6148a299a229c48f8e
    330065344 bytes, ZalithReborn-1.4.4.0-TOWO.apk

A different hash means Appteka served a different build than the one the
smali/manifest patch patterns were audited against; patching it blind
would be guessing, so the job stops here.

Usage:
    fetch-reborn.py --out reborn.apk [--page-url URL] [--sha256 HEX]
                    [--page-html-file FILE]   (local parser test only)
"""
import argparse
import hashlib
import html
import re
import sys
import urllib.parse
import urllib.request

DEFAULT_PAGE = "https://appteka.store/apps/d4cr285417/download"
DEFAULT_SHA256 = "29d9a74e65a98363aeeac7f0321841644b0cf051153e6f6148a299a229c48f8e"
USER_AGENT = (
    "Mozilla/5.0 (Linux; Android 13; SM-N980F) AppleWebKit/537.36 "
    "(KHTML, like Gecko) Chrome/120.0 Mobile Safari/537.36"
)


def fail(msg):
    print(f"fetch-reborn: FAIL: {msg}", file=sys.stderr)
    sys.exit(1)


def fetch_bytes(url, timeout=120):
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return resp.read(), resp.geturl()


def find_apk_link(page_html, page_url):
    """Return the absolute .apk download URL from the download page.

    Candidates: href/src attributes and bare URLs containing '.apk'.
    Preference: a /download/ path (the signed Appteka link shape seen
    2026-12-30). Exactly the link is used; the signed query is never
    printed in full (it expires, but logs are forever).
    """
    candidates = []
    for raw in re.findall(r"""(?:href|src)\s*=\s*["']([^"']+)["']""", page_html, re.I):
        candidates.append(html.unescape(raw))
    for raw in re.findall(r"""https?://[^\s"'<>]+\.apk(?:\?[^\s"'<>]*)?""", page_html):
        candidates.append(html.unescape(raw))
    apk = []
    for cand in candidates:
        absolute = urllib.parse.urljoin(page_url, cand)
        path = urllib.parse.urlsplit(absolute).path
        if path.lower().endswith(".apk") and absolute not in apk:
            apk.append(absolute)
    if not apk:
        fail(
            "no .apk link found on the download page "
            f"({len(candidates)} href/src candidates scanned); "
            "Appteka page shape changed, refusing to guess"
        )
    preferred = [u for u in apk if "/download/" in urllib.parse.urlsplit(u).path]
    chosen = (preferred or apk)[0]
    if len(apk) > 1:
        print(f"fetch-reborn: {len(apk)} .apk links on page, using the /download/ one")
    parts = urllib.parse.urlsplit(chosen)
    print(f"fetch-reborn: apk link {parts.scheme}://{parts.netloc}{parts.path} (signed query hidden)")
    return chosen


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--out", required=True, help="where to write the APK")
    ap.add_argument("--page-url", default=DEFAULT_PAGE)
    ap.add_argument("--sha256", default=DEFAULT_SHA256)
    ap.add_argument(
        "--page-html-file",
        help="read the download page from a local file instead of fetching "
        "(parser test only; the APK itself is still downloaded)",
    )
    args = ap.parse_args()

    if args.page_html_file:
        with open(args.page_html_file, "r", encoding="utf-8", errors="replace") as fh:
            page_html = fh.read()
        page_url = args.page_url
    else:
        print(f"fetch-reborn: fetching {args.page_url}")
        try:
            body, page_url = fetch_bytes(args.page_url)
        except Exception as exc:  # network shape unknown: report, stop
            fail(f"cannot fetch download page: {exc}")
        page_html = body.decode("utf-8", errors="replace")

    apk_url = find_apk_link(page_html, page_url)

    print("fetch-reborn: downloading APK (330065344 bytes expected)")
    digest = hashlib.sha256()
    total = 0
    req = urllib.request.Request(apk_url, headers={"User-Agent": USER_AGENT})
    try:
        with urllib.request.urlopen(req, timeout=600) as resp, open(args.out, "wb") as fh:
            while True:
                chunk = resp.read(1024 * 1024)
                if not chunk:
                    break
                fh.write(chunk)
                digest.update(chunk)
                total += len(chunk)
    except Exception as exc:
        fail(f"APK download failed: {exc}")

    got = digest.hexdigest()
    print(f"fetch-reborn: downloaded {total} bytes")
    print(f"fetch-reborn: sha256 {got}")
    if got != args.sha256.lower():
        fail(
            f"sha256 mismatch: got {got}, expected {args.sha256.lower()} "
            "(audited ZalithReborn-1.4.4.0-TOWO.apk). Refusing to patch "
            "a different build than the one audited."
        )
    print("fetch-reborn: sha256 matches the audited Reborn APK")


if __name__ == "__main__":
    main()
