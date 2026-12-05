# Run summary

- run: https://github.com/efxd29/build-anything/actions/runs/47457494854
- build branch commit: 9bfbd19aaef9b9a7aad417737d0259d1061d31f6
- upstream: v1.7.0 (04eac9e848abc99cf4eed31dd3043c66017b714d)
- patched source: 966be8a778b3fb245458b231ada964b122fc3ec4 on fix/samsung-c1s-android13-mirror
- finished: 2026-12-05T01:01:47Z, script time 538s

| step | outcome |
| --- | --- |
| assemble patched source | success |
| publish source branch | success |
| install flutter 3.41.6 | success |
| restore dependencies | success |
| android unit tests | success |
| profile apk (arm64) | success |
| flutter tests | success |
| release | success |

- release: https://github.com/efxd29/build-anything/releases/tag/dextop-note20-build-5

```
-rw-r--r-- 1 runner runner 64662765 Dec  5 01:00 ./Dextop-1.7.0-note20-profile-arm64.apk
56944d7aaa59be839cd5577dada9ea51993f304001e3c291e64ad786539de83f  ./Dextop-1.7.0-note20-profile-arm64.apk
```

## Android unit test totals
```
moe.n4tsu.dextop.CardCompanionCallerVerifierTest: tests=3 failures=0 errors=0 skipped=0
moe.n4tsu.dextop.CardCompanionSessionPolicyTest: tests=1 failures=0 errors=0 skipped=0
moe.n4tsu.dextop.DeviceMatchTest: tests=6 failures=0 errors=0 skipped=0
moe.n4tsu.dextop.HomeLaunchRecoveryTest: tests=6 failures=0 errors=0 skipped=0
moe.n4tsu.dextop.MirrorStrategyPlanTest: tests=22 failures=0 errors=0 skipped=0
moe.n4tsu.dextop.NotificationTaskLocatorTest: tests=3 failures=0 errors=0 skipped=0
moe.n4tsu.dextop.OperationLogSanitizerTest: tests=1 failures=0 errors=0 skipped=0
moe.n4tsu.dextop.StellarBinderRetryGateTest: tests=2 failures=0 errors=0 skipped=0
TOTAL tests=44 failures=0 errors=0 skipped=0
```
