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

## B — main LARP performance ports (in progress; CI pending)
- [x] 447b9cb12 DirectStorage concurrent file handles, SSD guard, fallback and tests. Existing file-read concurrency permit and decoded-result cache retained.
- [x] 6e1c82a24 retained fence references across held queues and late signals, adapted to VecDeque and the custom sender/relay.
- [x] fdb35be7c buffer range scratch, adapted to the local BTreeMap registry with bounded per-thread scratch.
- [x] 3e6c00c0a copyback source dedup.
- [x] 58a733cbf LOD scale hold with local TAA/upscaler settings preserved.
- [x] 1cfbb4d7e concurrent pipeline cache publisher: equivalent protection already existed; added Windows locked-destination regression.
- [ ] 9b3d8db98 scoped reciprocal correction for SSR: older shader lowerer does not contain the upstream int_image_load_tests module; adapt helpers/tests and validate cache compatibility before enabling. Other NVIDIA-only changes lower priority on RDNA3.

The checkboxes record code integration only, not successful compilation or GPU validation.

## C — remaining P0 architecture
Complete live descriptor generation/ownership protocol, expand SUBMIT_SPLIT, reduce journal writer contention while keeping GetWriteWatch(RESET) serialized. Do not call these closed on unit tests alone.

## D — validation gate
Windows app and diagnostic compilation, existing memory/queue/shader regression suite, upstream descriptor and SEH regressions. Native Windows AMD debug-layer test, then baseline vs ported vs each experimental flag at identical 1080p settings and cache state; capture frame times (median, p95/p99), FPS, VRAM, committed RAM, copy/graphics/compute timing, image differences and device removals. Do not combine all flags before identifying regressions. Shader prewarm remains last, after code stabilizes.
