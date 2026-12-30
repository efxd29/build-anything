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
                    [--attempts N] [--retry-delay SECONDS]

Transient Appteka failures (timeout, connection reset, HTTP 408/425/
429/5xx, truncated download) are retried with exponential backoff.
Every attempt re-fetches the download page, so an expired signed link
is never reused. A complete download with the wrong SHA-256 is NOT
retried: that is a different build than the audited one, fail hard.
"""
import argparse
import hashlib
import html
import http.client
import os
import re
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

DEFAULT_PAGE = "https://appteka.store/apps/d4cr285417/download"
DEFAULT_SHA256 = "29d9a74e65a98363aeeac7f0321841644b0cf051153e6f6148a299a229c48f8e"
USER_AGENT = (
    "Mozilla/5.0 (Linux; Android 13; SM-N980F) AppleWebKit/537.36 "
    "(KHTML, like Gecko) Chrome/120.0 Mobile Safari/537.36"
)
EXPECTED_BYTES = 330065344
RETRY_HTTP_CODES = {408, 425, 429, 500, 502, 503, 504}


class TransientFetchError(Exception):
    """Retryable network failure (timeout/reset/5xx/truncated)."""


def is_transient(exc):
    if isinstance(exc, urllib.error.HTTPError):
        return exc.code in RETRY_HTTP_CODES
    return isinstance(
        exc,
        (
            urllib.error.URLError,
            TimeoutError,
            ConnectionError,
            http.client.IncompleteRead,
            http.client.RemoteDisconnected,
        ),
    )


def backoff_seconds(delay, attempt):
    # attempt is 1-based for the attempt that just failed.
    return min(delay * (2 ** (attempt - 1)), 60)


def fail(msg):
    print(f"fetch-reborn: FAIL: {msg}", file=sys.stderr)
    sys.exit(1)


def fetch_bytes(url, timeout=45):
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            return resp.read(), resp.geturl()
    except Exception as exc:
        if is_transient(exc):
            raise TransientFetchError(str(exc)) from exc
        raise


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



def download_once(apk_url, part_path, expected_bytes):
    """Download to part_path; return (total, sha256). Transient -> raise."""
    digest = hashlib.sha256()
    total = 0
    req = urllib.request.Request(apk_url, headers={"User-Agent": USER_AGENT})
    try:
        # timeout is socket inactivity, not total time: a stalled
        # Appteka connection fails in 120s and gets retried fresh
        # instead of hanging the job (run #5 timeout).
        with urllib.request.urlopen(req, timeout=120) as resp, open(part_path, "wb") as fh:
            length = resp.headers.get("Content-Length")
            while True:
                chunk = resp.read(1024 * 1024)
                if not chunk:
                    break
                fh.write(chunk)
                digest.update(chunk)
                total += len(chunk)
            if length is not None and total != int(length):
                raise TransientFetchError(
                    f"truncated download: {total} of {length} bytes"
                )
    except TransientFetchError:
        raise
    except Exception as exc:
        if is_transient(exc):
            raise TransientFetchError(str(exc)) from exc
        raise
    if expected_bytes and total != expected_bytes:
        raise TransientFetchError(
            f"truncated download: {total} bytes, expected {expected_bytes}"
        )
    return total, digest.hexdigest()


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--out", required=True, help="where to write the APK")
    ap.add_argument("--page-url", default=DEFAULT_PAGE)
    ap.add_argument("--sha256", default=DEFAULT_SHA256)
    ap.add_argument("--expected-bytes", type=int, default=EXPECTED_BYTES,
                    help="expected APK size; 0 disables the size check")
    ap.add_argument("--attempts", type=int, default=5,
                    help="total attempts on transient failures")
    ap.add_argument("--retry-delay", type=float, default=10,
                    help="first backoff delay in seconds, doubled per retry, capped at 60")
    ap.add_argument(
        "--page-html-file",
        help="read the download page from a local file instead of fetching "
        "(parser test only; the APK itself is still downloaded)",
    )
    args = ap.parse_args()
    if args.attempts < 1:
        fail("--attempts must be >= 1")
    if args.retry_delay < 0:
        fail("--retry-delay must be >= 0")

    part_path = args.out + ".part"
    for attempt in range(1, args.attempts + 1):
        try:
            if args.page_html_file:
                with open(args.page_html_file, "r", encoding="utf-8", errors="replace") as fh:
                    page_html = fh.read()
                page_url = args.page_url
            else:
                # Fresh page every attempt: signed link never reused.
                print(f"fetch-reborn: attempt {attempt}/{args.attempts}: fetching {args.page_url}")
                body, page_url = fetch_bytes(args.page_url)
                page_html = body.decode("utf-8", errors="replace")

            apk_url = find_apk_link(page_html, page_url)
            print(f"fetch-reborn: downloading APK ({args.expected_bytes} bytes expected)")
            total, got = download_once(apk_url, part_path, args.expected_bytes)
        except TransientFetchError as exc:
            try:
                os.remove(part_path)
            except OSError:
                pass
            if attempt >= args.attempts:
                fail(f"Appteka fetch failed after {args.attempts} attempts: {exc}")
            wait = backoff_seconds(args.retry_delay, attempt)
            print(
                f"fetch-reborn: transient failure on attempt {attempt}/{args.attempts}: {exc}; "
                f"retrying in {wait:g}s with a fresh signed link",
                file=sys.stderr,
            )
            time.sleep(wait)
            continue
        except Exception as exc:
            try:
                os.remove(part_path)
            except OSError:
                pass
            fail(f"cannot fetch Reborn APK: {exc}")

        print(f"fetch-reborn: downloaded {total} bytes")
        print(f"fetch-reborn: sha256 {got}")
        if got != args.sha256.lower():
            try:
                os.remove(part_path)
            except OSError:
                pass
            fail(
                f"sha256 mismatch: got {got}, expected {args.sha256.lower()} "
                "(audited ZalithReborn-1.4.4.0-TOWO.apk). Refusing to patch "
                "a different build than the one audited."
            )
        os.replace(part_path, args.out)
        print("fetch-reborn: sha256 matches the audited Reborn APK")
        return


if __name__ == "__main__":
    main()
