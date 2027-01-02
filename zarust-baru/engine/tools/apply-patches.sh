#!/usr/bin/env bash
# Applies engine/patches/*.patch, in order, to a clean checkout of
# the pinned Horizon upstream (../upstream/horizon relative to
# engine/, override with UPSTREAM_DIR).
#
# Pin: 0632bb989214233e82dcd837950a521c15d97d02 (Horizon desktop
# nightly 2027-01-01, Minecraft 26.4.1). Override with HORIZON_PIN
# only when rebasing the patches onto a newer pin on purpose.
#
# Small-rebase tolerant: a patch that does not apply cleanly gets
# one `git apply --3way` attempt (three-way merge against the blob
# the patch was written from), so context drift of a few lines does
# not break the build. That needs the original blobs in the
# checkout, so CI must fetch full history (fetch-depth: 0), not a
# shallow clone. A real conflict still fails hard: the upstream
# tree is reset back to the clean pin and the script exits 1 --
# upstream is never edited silently or left half-patched.
set -euo pipefail

ENGINE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
UPSTREAM_DIR="${UPSTREAM_DIR:-$ENGINE_DIR/../upstream/horizon}"
PIN="${HORIZON_PIN:-0632bb989214233e82dcd837950a521c15d97d02}"

if [ ! -e "$UPSTREAM_DIR/.git" ]; then
  echo "apply-patches: $UPSTREAM_DIR is not a git checkout" >&2
  exit 1
fi
HEAD="$(git -C "$UPSTREAM_DIR" rev-parse HEAD)"
if [ "$HEAD" != "$PIN" ]; then
  echo "apply-patches: upstream HEAD is $HEAD, expected pin $PIN" >&2
  echo "Check out the pin first; patches are written against it." >&2
  exit 1
fi
if [ -n "$(git -C "$UPSTREAM_DIR" status --porcelain)" ]; then
  echo "apply-patches: upstream tree is dirty; refusing to patch over it" >&2
  git -C "$UPSTREAM_DIR" status --short >&2
  exit 1
fi

shopt -s nullglob
patches=("$ENGINE_DIR"/patches/[0-9]*.patch)
if [ "${#patches[@]}" -eq 0 ]; then
  echo "apply-patches: no patches found in $ENGINE_DIR/patches" >&2
  exit 1
fi

applied=0
for patch in "${patches[@]}"; do
  name="$(basename "$patch")"
  if git -C "$UPSTREAM_DIR" apply --check "$patch" 2>/dev/null; then
    git -C "$UPSTREAM_DIR" apply "$patch"
    echo "apply-patches: $name (clean)"
  elif git -C "$UPSTREAM_DIR" apply --3way "$patch"; then
    # --3way stages its result in the index; unstage so the tree
    # state matches a plain apply (working-tree changes only).
    git -C "$UPSTREAM_DIR" reset -q
    echo "apply-patches: $name (3way rebase)"
  else
    echo "apply-patches: $name conflicts with pin $PIN; failing hard" >&2
    echo "apply-patches: resetting upstream tree to the clean pin" >&2
    git -C "$UPSTREAM_DIR" reset -q --hard HEAD
    git -C "$UPSTREAM_DIR" clean -qfd
    exit 1
  fi
  applied=$((applied + 1))
done
echo "apply-patches: $applied patch(es) applied on $PIN"
git -C "$UPSTREAM_DIR" diff --stat | tail -n 1
