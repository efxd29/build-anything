#!/usr/bin/env bash
# Builds Dextop v1.7.0 with the Galaxy Note 20 (Android 13) mirror patch.
#
# This repository's token may not add workflow files, so this script is run
# from the existing "wfdsink" workflow on the dextop-note20-build branch only.
# A finished run proves the code compiles and the JVM unit tests ran. It does
# not prove the mirror attaches on the phone; that needs the device.
set -uo pipefail

START=$(date +%s)
BUDGET_SECONDS=${BUDGET_SECONDS:-1380}   # the host job is capped at 30 minutes
remaining() { echo $(( BUDGET_SECONDS - ( $(date +%s) - START ) )); }

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
UPSTREAM_REPO=https://github.com/NarYuki/Dextop.git
UPSTREAM_TAG=v1.7.0
UPSTREAM_COMMIT=04eac9e848abc99cf4eed31dd3043c66017b714d
SOURCE_BRANCH=fix/samsung-c1s-android13-mirror
RESULTS_BRANCH=dextop-note20-ci-results
FLUTTER_VERSION=3.41.6
REPO="${GITHUB_REPOSITORY:?}"
RUN_URL="${GITHUB_SERVER_URL:-https://github.com}/$REPO/actions/runs/${GITHUB_RUN_ID:-0}"
TAG="dextop-note20-build-${GITHUB_RUN_NUMBER:-0}"

WORK="${RUNNER_TEMP:-/tmp}/dextop-note20"
rm -rf "$WORK"; mkdir -p "$WORK/out/logs" "$WORK/out/apk"
cd "$WORK"

# Credentials left by actions/checkout for this repository only.
AUTH_HEADER="$(git -C "$REPO_ROOT" config --local --get http.https://github.com/.extraheader || true)"
push() { git -c "http.https://github.com/.extraheader=$AUTH_HEADER" push --force "https://github.com/$REPO.git" "$@"; }

O_SOURCE=skipped; O_PUBLISH=skipped; O_FLUTTER_SDK=skipped; O_DEPS=skipped
O_ANDROID=skipped; O_APK=skipped; O_FLUTTER=skipped; O_RELEASE=skipped
RELEASE_URL=none

stage() { # stage <name> <log> <cmd...>; returns the command's status
  local name="$1" log="$2"; shift 2
  local left; left=$(remaining)
  if [ "$left" -lt 60 ]; then echo "::warning::$name skipped, out of time"; return 124; fi
  echo "::group::$name (time left ${left}s)"
  timeout --signal=TERM --kill-after=20 "$((left - 45))" "$@" > >(tee "out/logs/$log") 2>&1
  local rc=$?
  echo "::endgroup::"
  echo "$name exit=$rc"
  return $rc
}
outcome() { case "$1" in 0) echo success;; 124|137) echo "timed out";; *) echo "failure (exit $1)";; esac; }

assemble_source() {
  set -e
  git clone --quiet --depth 1 --branch "$UPSTREAM_TAG" "$UPSTREAM_REPO" upstream
  actual="$(git -C upstream rev-parse HEAD)"
  echo "upstream $UPSTREAM_TAG is $actual"
  test "$actual" = "$UPSTREAM_COMMIT"
  mkdir src
  git -C upstream archive HEAD | tar -x -C src
  # Upstream's own workflows are left out: the token may not publish workflow files.
  rm -rf src/.github/workflows
  cd src
  git init --quiet --initial-branch "$SOURCE_BRANCH"
  git config user.name "github-actions[bot]"
  git config user.email "41898282+github-actions[bot]@users.noreply.github.com"
  git add -A
  git commit --quiet -m "Dextop $UPSTREAM_TAG upstream snapshot ($UPSTREAM_COMMIT)" \
    -m "Source: $UPSTREAM_REPO. Upstream .github/workflows omitted. No other change."
  git am "$REPO_ROOT"/dextop-note20/patches/*.patch
  git log --oneline
}

install_flutter() {
  set -e
  git clone --quiet --depth 1 --branch "$FLUTTER_VERSION" https://github.com/flutter/flutter.git flutter-sdk
  flutter-sdk/bin/flutter --version
  flutter-sdk/bin/flutter config --no-analytics
  yes | flutter-sdk/bin/flutter doctor --android-licenses >/dev/null 2>&1 || true
}

publish_results() {
  mkdir -p results/logs results/junit out/reports
  cp -r src/build/app/test-results out/reports/ 2>/dev/null || true
  {
    echo "# Run summary"
    echo
    echo "- run: $RUN_URL"
    echo "- build branch commit: ${GITHUB_SHA:-unknown}"
    echo "- upstream: $UPSTREAM_TAG ($UPSTREAM_COMMIT)"
    echo "- patched source: $(git -C src rev-parse HEAD 2>/dev/null) on $SOURCE_BRANCH"
    echo "- finished: $(date -u +%Y-%m-%dT%H:%M:%SZ), script time $(( $(date +%s) - START ))s"
    echo
    echo "| step | outcome |"
    echo "| --- | --- |"
    echo "| assemble patched source | $O_SOURCE |"
    echo "| publish source branch | $O_PUBLISH |"
    echo "| install flutter $FLUTTER_VERSION | $O_FLUTTER_SDK |"
    echo "| restore dependencies | $O_DEPS |"
    echo "| android unit tests | $O_ANDROID |"
    echo "| profile apk (arm64) | $O_APK |"
    echo "| flutter tests | $O_FLUTTER |"
    echo "| release | $O_RELEASE |"
    echo
    echo "- release: $RELEASE_URL"
    echo
    echo '```'
    (cd out/apk && ls -l ./*.apk && sha256sum ./*.apk) 2>/dev/null || echo "no apk"
    echo '```'
    echo
    echo "## Android unit test totals"
    echo '```'
    python3 - <<'PY' || true
import glob, xml.etree.ElementTree as ET
total = fail = err = skip = 0
for path in sorted(glob.glob("out/reports/test-results/**/*.xml", recursive=True)):
    r = ET.parse(path).getroot()
    t, f, e, s = (int(r.get(k, 0)) for k in ("tests", "failures", "errors", "skipped"))
    total += t; fail += f; err += e; skip += s
    print(f"{r.get('name')}: tests={t} failures={f} errors={e} skipped={s}")
    for case in r.iter("testcase"):
        for bad in list(case.findall("failure")) + list(case.findall("error")):
            print(f"  FAILED {case.get('name')}: {(bad.get('message') or '')[:300]}")
print(f"TOTAL tests={total} failures={fail} errors={err} skipped={skip}")
PY
    echo '```'
  } > results/SUMMARY.md
  for f in out/logs/*.log; do
    [ -f "$f" ] && tail -n 200 "$f" > "results/logs/$(basename "$f")"
  done
  grep -n -E "^e: |error:|FAILED|FAILURE|What went wrong" -A6 out/logs/*.log 2>/dev/null | head -n 400 > results/logs/errors.txt || true
  cp out/reports/test-results/*/*MirrorStrategyPlanTest*.xml results/junit/ 2>/dev/null || true
  [ -n "${GITHUB_STEP_SUMMARY:-}" ] && cat results/SUMMARY.md >> "$GITHUB_STEP_SUMMARY"
  (
    cd results
    rm -rf .git
    git init --quiet --initial-branch "$RESULTS_BRANCH"
    git config user.name "github-actions[bot]"
    git config user.email "41898282+github-actions[bot]@users.noreply.github.com"
    git add -A
    git commit --quiet -m "Results of run ${GITHUB_RUN_ID:-0}"
    push "HEAD:refs/heads/$RESULTS_BRANCH"
  ) || echo "::warning::could not publish results branch"
}

export -f assemble_source install_flutter
export REPO_ROOT UPSTREAM_REPO UPSTREAM_TAG UPSTREAM_COMMIT SOURCE_BRANCH FLUTTER_VERSION

stage "Assemble patched source" source.log bash -c assemble_source; rc=$?; O_SOURCE=$(outcome $rc)
if [ $rc -eq 0 ]; then
  (cd src && push "HEAD:refs/heads/$SOURCE_BRANCH") > out/logs/publish-source.log 2>&1; O_PUBLISH=$(outcome $?)
  stage "Install Flutter" flutter-sdk.log bash -c install_flutter; rc=$?; O_FLUTTER_SDK=$(outcome $rc)
fi
if [ $rc -eq 0 ]; then
  export PATH="$WORK/flutter-sdk/bin:$PATH"
  stage "Restore dependencies" pub-get.log bash -c "cd src && flutter pub get"; rc=$?; O_DEPS=$(outcome $rc)
fi
if [ $rc -eq 0 ]; then
  # First build generates android/local.properties, which the Gradle unit tests need.
  stage "Build profile APK" build-profile.log bash -c \
    "cd src && flutter build apk --flavor github --profile --target-platform android-arm64 --dart-define=DISTRIBUTION_CHANNEL=github --build-name=1.7.0-note20"
  O_APK=$(outcome $?)
  cp src/build/app/outputs/flutter-apk/app-github-profile.apk out/apk/Dextop-1.7.0-note20-profile-arm64.apk 2>/dev/null || true
  stage "Android unit tests" android-unit-tests.log bash -c \
    "cd src/android && ./gradlew testGithubDebugUnitTest --console=plain"
  O_ANDROID=$(outcome $?)
  stage "Flutter tests" flutter-test.log bash -c "cd src && flutter test"
  O_FLUTTER=$(outcome $?)
fi

APK="out/apk/Dextop-1.7.0-note20-profile-arm64.apk"
if [ -f "$APK" ] && [ -n "$AUTH_HEADER" ]; then
  GH_TOKEN="$(printf '%s' "$AUTH_HEADER" | sed 's/.*basic //I' | base64 -d | cut -d: -f2-)"
  export GH_TOKEN
  NOTES="Dextop $UPSTREAM_TAG plus the Galaxy Note 20 (SM-N980F, Android 13) mirror fallback patch.
Profile build (compiled ahead of time), arm64 only, signed with a throwaway debug key: uninstall the installed Dextop before installing this one.
NOT verified on a physical device. Android unit tests: $O_ANDROID. Flutter tests: $O_FLUTTER.
Source: branch $SOURCE_BRANCH. Run: $RUN_URL"
  if RELEASE_URL="$(gh release create "$TAG" "$APK" --repo "$REPO" --prerelease \
        --target "$(git -C src rev-parse HEAD)" \
        --title "Dextop 1.7.0 Note 20 test build ${GITHUB_RUN_NUMBER:-0}" --notes "$NOTES" 2> out/logs/release.log)"; then
    O_RELEASE=success
  else
    O_RELEASE="failure"; RELEASE_URL=none; cat out/logs/release.log
  fi
  unset GH_TOKEN
fi

publish_results
cat results/SUMMARY.md
