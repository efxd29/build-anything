# Dextop: Galaxy Note 20 (SM-N980F, Android 13) mirror compatibility patch

A patch for [Dextop](https://github.com/NarYuki/Dextop) 1.7.0 and the workflow that builds it. Dextop is GPL-3.0; so is this.

- `dextop-note20/patches/` holds the change, as a patch against upstream tag `v1.7.0`.
- The workflow `.github/workflows/dextop-note20.yml` fetches upstream at that tag, applies the patch, runs the tests and builds the APK.
- Branch `fix/samsung-c1s-android13-mirror` is the full patched source the workflow built from (upstream snapshot commit, then the patch commit).
- Branch `dextop-note20-ci-results` holds the summary, log tails and test results of the latest run.

## What the patch does

On Android 13 the shell identity that Shizuku provides has no `CAPTURE_VIDEO_OUTPUT` permission (the shell package gained it in Android 14). `DisplayManager` therefore refuses the mirroring VirtualDisplay that Dextop's default `virtual_display` backend asks for. Dextop reported only the reflection wrapper, so the reason came out empty: `No compatible mirror backend: virtual_display=`.

- Every failed backend now reports the real framework error and its stack.
- A profile limited to manufacturer `samsung`, model `SM-N980F`, device `c1s`, SDK 33 keeps the normal backend order but continues to `window_manager` and `surface_control` when the configured backend fails. No other device changes behaviour.
- The WindowManager mirror layer is released if attaching it fails.
- Diagnostics gain a `shellCaptureVideoOutput` probe.

## What is and is not verified

Verified by the workflow: the patch applies to `v1.7.0`, the unit tests pass, the APK builds.

Not verified: anything on the phone. Whether the `window_manager` mirror attaches and shows the desktop on a Note 20 has to be tested on the device.

## The APKs

Upstream's release build needs upstream's private signing key. It is not available here and is not replaced with an invented one. The workflow builds:

- `app-github-profile.apk`: compiled ahead of time like a release build. Use this one.
- `app-github-debug.apk`: slower, for debugging.

Both are signed with the build machine's throwaway debug key, so they cannot update an installed upstream Dextop in place. Uninstall it first.
