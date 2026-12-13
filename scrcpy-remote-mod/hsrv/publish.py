#!/usr/bin/env python3
"""Publish the build's files as the only assets of the release tagged `horizon-server-mod-tabtps`.

The release is replaced on every build: the new one is prepared as a draft, the file is
uploaded to it, and only then is the previous release removed and the new one made
public, so the download never points at a release without its file for longer than a
moment. Access comes from the environment variable HSRV_ACCESS and is never printed.
"""
from __future__ import annotations

import hashlib
import json
import os
import subprocess
import sys
import urllib.error
import urllib.request

TAG = 'horizon-server-mod-tabtps'
TITLE = 'TabTPS + Simple Voice Chat + Enhanced Groups native mods for Horizon + standalone server engine (aarch64 Android/Termux)'
ASSET = 'horizon-engine'
REPOSITORY = os.environ['GITHUB_REPOSITORY']
API = f'https://api.github.com/repos/{REPOSITORY}'
ACCESS = os.environ['HSRV_ACCESS']


def call(method: str, url: str, payload: dict | None = None, allowed: tuple[int, ...] = ()) -> tuple[int, object]:
    data = json.dumps(payload).encode() if payload is not None else None
    request = urllib.request.Request(url, data=data, method=method, headers={
        'Authorization': 'Bearer ' + ACCESS,
        'Accept': 'application/vnd.github+json',
        'X-GitHub-Api-Version': '2022-11-28',
        'User-Agent': 'horizon-server-mod-tabtps-build',
        **({'Content-Type': 'application/json'} if data is not None else {}),
    })
    try:
        with urllib.request.urlopen(request, timeout=60) as response:
            body = response.read()
            return response.status, (json.loads(body) if body else None)
    except urllib.error.HTTPError as error:
        body = error.read().decode('utf-8', 'replace')[:600]
        if error.code in allowed:
            return error.code, None
        raise SystemExit(f'{method} {url.replace(API, "")} was refused: HTTP {error.code} {body}')


def releases_with_tag() -> list[dict]:
    found = []
    for page in range(1, 6):
        _, items = call('GET', f'{API}/releases?per_page=100&page={page}')
        assert isinstance(items, list)
        found += [item for item in items if item.get('tag_name') in (TAG, TAG + '-next')]
        if len(items) < 100:
            break
    return found


def check() -> None:
    status, _ = call('GET', f'{API}/releases/tags/{TAG}', allowed=(404,))
    print('a release exists and will be replaced' if status == 200 else 'no release yet, one will be created')


def upload(upload_url: str, path: str) -> dict:
    target = upload_url.split('{', 1)[0] + '?name=' + os.path.basename(path)
    config = (f'header = "Authorization: Bearer {ACCESS}"\n'
              'header = "Accept: application/vnd.github+json"\n'
              'header = "Content-Type: application/octet-stream"\n')
    result = subprocess.run(
        ['curl', '--silent', '--show-error', '--fail-with-body', '--max-time', '900',
         '--config', '-', '--request', 'POST', '--data-binary', '@' + path, target],
        input=config.encode(), stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if result.returncode != 0:
        raise SystemExit('Upload failed: ' + result.stderr.decode('utf-8', 'replace')[:300]
                         + ' ' + result.stdout.decode('utf-8', 'replace')[:300])
    return json.loads(result.stdout)


def sha256(path: str) -> str:
    digest = hashlib.sha256()
    with open(path, 'rb') as handle:
        for block in iter(lambda: handle.read(1 << 20), b''):
            digest.update(block)
    return digest.hexdigest()


def publish(paths: list[str]) -> None:
    """`paths[0]` is horizon-engine; each file is published under its own name."""
    assert os.path.basename(paths[0]) == ASSET
    previous = releases_with_tag()
    for release in previous:
        if release.get('draft'):
            call('DELETE', f'{API}/releases/{release["id"]}', allowed=(404,))
    previous = [release for release in previous if not release.get('draft') and release.get('tag_name') == TAG]
    # While the previous release still owns the tag, the draft is prepared under a working
    # tag; a draft's tag is never created, and the final step below sets the real one.
    commit = os.environ['GITHUB_SHA']
    _, draft = call('POST', f'{API}/releases', {
        'tag_name': TAG + '-next' if previous else TAG, 'target_commitish': commit, 'name': TITLE,
        'body': os.environ.get('HSRV_NOTES', ''), 'draft': True, 'prerelease': False})
    assert isinstance(draft, dict)
    for path in paths:
        name, size = os.path.basename(path), os.path.getsize(path)
        asset = upload(draft['upload_url'], path)
        if asset.get('state') != 'uploaded' or asset.get('size') != size or asset.get('name') != name:
            raise SystemExit(f'Upload of {name} did not complete: state {asset.get("state")}, '
                             f'name {asset.get("name")}, size {asset.get("size")} of {size}')
    for release in previous:
        call('DELETE', f'{API}/releases/{release["id"]}', allowed=(404,))
    call('DELETE', f'{API}/git/refs/tags/{TAG}', allowed=(404, 422))
    _, final = call('PATCH', f'{API}/releases/{draft["id"]}', {
        'tag_name': TAG, 'target_commitish': commit, 'name': TITLE, 'draft': False, 'make_latest': 'false'})
    assert isinstance(final, dict)
    names = sorted(item['name'] for item in final.get('assets', []))
    if names != sorted(os.path.basename(path) for path in paths):
        raise SystemExit('The release does not hold exactly the built files: ' + ', '.join(names))
    base = f'https://github.com/{REPOSITORY}/releases/download/{TAG}/'
    for path in paths:
        name, size = os.path.basename(path), os.path.getsize(path)
        print(f'::notice title={name} published::{base}{name} ({size} bytes, sha256 {sha256(path)})', flush=True)
    summary = os.environ.get('GITHUB_STEP_SUMMARY')
    if summary:
        with open(summary, 'a', encoding='utf-8') as handle:
            handle.write('### Published\n\n' + ''.join(
                f'- [{os.path.basename(path)}]({base}{os.path.basename(path)}), {os.path.getsize(path)} bytes, '
                f'sha256 `{sha256(path)}`\n' for path in paths) + '\n')


if __name__ == '__main__':
    if sys.argv[1:] == ['--check']:
        check()
    elif len(sys.argv) >= 3 and sys.argv[1] == '--publish':
        publish(sys.argv[2:])
    else:
        raise SystemExit('usage: publish.py --check | --publish <horizon-engine> [<file> ...]')
