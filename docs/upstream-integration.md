# Upstream integration queue — 2026-12-08

Development branch: `perf/rdna3-memory-foundation`. Keep main unchanged until Windows CI and native AMD A/B validation. Target: RDNA3 12 GiB / 16 GiB system RAM, NVMe.

## A — AMD 4.6.1 baseline stabilization (code integrated; CI pending)

Reference: iceboerg00/larp-amd@6b5c936a56d376f6b3d24225be9cd855eae73b5a, base 122dec1db720927111fadbdeb671ebb90efc19de. GPL-3.0 upstream attribution retained in port commits.
- Descriptor lifetime race c7d9aa1: upstream slot release and tests imported.
- Sparse mapping race be97eb5: graphics queue waits for prior copy work on geometry map/unmap; existing custom unmap path retained.
- Subresource layout 3db0348: barriers, list, resource and host layout resolver imported.
- Shader compiler SEH fdfe2bd: native C guard, build integration and pipeline calls; custom shader cache / memory profile retained.
- Atomic placement b53f699: equivalent local serialization already in cardmem::placement; keep local reservation permits, in-flight charges and failure rollback rather than replacing with stock may_place. Verify concurrent budget admission.
- FSR / XeSS frame generation, Anti-Lag, overlay, Series S UI pool, Wine quads, saves and AZERTY changes imported. Host changes applied by matching baseline context, not by replacing the custom submission implementation.

## B — main LARP performance ports (next, not integrated)
1. 447b9cb12 DirectStorage concurrent file handles, SSD guard, fallback and tests. Check local storage module/API and Windows feature flags; preserve decoded-result cache.
2. 6e1c82a24 retained fence references across held queues and late signals. Adapt to custom sender/relay ownership.
3. fdb35be7c buffer range scratch and 3e6c00c0a copyback dedup.
4. 58a733cbf LOD scale hold; 1cfbb4d7e concurrent pipeline cache publisher; verify existing equivalent behavior before porting.
5. 9b3d8db98 scoped reciprocal correction for SSR, validate shader cache compatibility. Other NVIDIA-only changes lower priority on RDNA3.

## C — remaining P0 architecture
Complete live descriptor generation/ownership protocol, expand SUBMIT_SPLIT, reduce journal writer contention while keeping GetWriteWatch(RESET) serialized. Do not call these closed on unit tests alone.

## D — validation gate
Windows app and diagnostic compilation, existing memory/queue/shader regression suite, upstream descriptor and SEH regressions. Native Windows AMD debug-layer test, then baseline vs ported vs each experimental flag at identical 1080p settings and cache state; capture frame times (median, p95/p99), FPS, VRAM, committed RAM, copy/graphics/compute timing, image differences and device removals. Do not combine all flags before identifying regressions. Shader prewarm remains last, after code stabilizes.
