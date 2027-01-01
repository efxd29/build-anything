#!/usr/bin/env bash
# Reborn Horizon: applies app/patches/*.patch, in order, to a clean checkout
# of the pinned Horizon desktop-nightly upstream (../upstream/horizon).
# Fails loudly if the tree is not at the pin or a patch does not apply;
# never edits upstream silently.
set -euo pipefail

APP_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
UPSTREAM_DIR="${UPSTREAM_DIR:-$APP_DIR/../upstream/horizon}"
PIN="${HORIZON_PIN:-fbf1ec3bd1fa6b7749fb4e9c66f58f94a2e6c5b6}"

if [ ! -e "$UPSTREAM_DIR/.git" ]; then
  echo "apply-patches: $UPSTREAM_DIR is not a git checkout" >&2
  exit 1
fi
HEAD="$(git -C "$UPSTREAM_DIR" rev-parse HEAD)"
if [ "$HEAD" != "$PIN" ]; then
  echo "apply-patches: upstream HEAD is $HEAD, expected pin $PIN" >&2
  echo "Check out the pin first; patches are written against it exactly." >&2
  exit 1
fi
if [ -n "$(git -C "$UPSTREAM_DIR" status --porcelain)" ]; then
  echo "apply-patches: upstream tree is dirty; refusing to patch over it" >&2
  git -C "$UPSTREAM_DIR" status --short >&2
  exit 1
fi

shopt -s nullglob
patches=("$APP_DIR"/patches/[0-9]*.patch)
if [ "${#patches[@]}" -eq 0 ]; then
  echo "apply-patches: no patches found in $APP_DIR/patches" >&2
  exit 1
fi
for patch in "${patches[@]}"; do
  echo "apply-patches: $(basename "$patch")"
  git -C "$UPSTREAM_DIR" apply --check "$patch"
  git -C "$UPSTREAM_DIR" apply "$patch"
done
echo "apply-patches: ${#patches[@]} patch(es) applied on $PIN"
git -C "$UPSTREAM_DIR" diff --stat | tail -n 1
