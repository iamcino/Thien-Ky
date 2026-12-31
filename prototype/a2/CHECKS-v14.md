# A2 V14 self-review — 2026-12-31 05:42 ICT

## Implementation
- Cached the current scene's 64 semantic cell entries (button, base label and optional piece/shadow/hit) per structural redraw. Selection, target/name changes, invalid click, Escape, keyboard arrows, command preview, drag-start/end update only changed attributes/classes and focus. Structural scene/angle/flip/material/language/setup still rebuild geometry. Theme and contrast cancel transient playback.
- Promotion target becomes the roving focus before opening the modal; cancel returns there with source/targets preserved, selecting any promotion only previews its whitelisted UCI. The alternative move list uses the destination as active square.
- Explicit high-contrast focused tile, dashed selected tile and solid target discs in Chromium forced-colors mode. The original chess materials and mesh shapes remain recognizable. Adjacent controls and selected material/level have explicit outlines.

## Actual Chromium 158.0.8127.0 baseline/candidate
Same 1280×720 reduced-motion browser, 5 warm-up cycles followed by 40 cycles of seven synchronous JS keyboard/click dispatch actions (280 samples). MutationObserver scoped to board subtree; timings include synchronous dispatch/handler/focus, not rendering through next frame, total input latency, network or GPU FPS.
| Metric | V13 source | V14 source | V14 extracted ZIP rerun |
|---|---:|---:|---:|
| p50 JS ms | 13 | 0.4 | 0.3 |
| p95 JS ms | 22 | 0.8 | 0.6 |
| mean JS ms | 14.28 | 0.37 | 0.26 |
| direct child nodes added | 3080 | 0 | 0 |
| direct child nodes removed | 3080 | 0 | 0 |
| original semantic/visual nodes retained | 0/160 | 160/160 | 160/160 |
Counts are direct mutation records; descendants of removed row/layer nodes are not counted separately. Attributes change as needed (2240 total in V14). Exact machine-specific values in evidence-v14/perf-v13.json, perf-v14.json and runtime-regressions.log, no physical hardware FPS claim.

## Tests on extracted file:// Web ZIP
- 1280×720 & 390×844: all 64 projected hit centers and 32 sprite ground anchors <1.1px, real raised head pointer, orientation/angle/theme, reduced motion. Real native HTML drag, real keyboard, touchscreen emulation; rapid source selection/arrow/Enter/Escape cancels active motion, restores original visibility, leaves 160 nodes attached, one roving tab stop, correct target labels, no stale motion. Four promotions still work, modal cancel restores focus.
- Chromium AX tree via CDP, actual exposed 8×8 named gridcells, selected source, target accessible names and polite status region; VI/EN names. Forced-colors emulation computed dashed selection, solid 3px focus, 3px contrast marker with texture; examined actual screenshot. Not a physical Windows screen reader or WCAG certification.
- Actual all 8 special motion results plus flipped 40° castling, ground-origin diffs ~0.01px, capture/castle/en-passant/promotion, cancellation theme/flip/material/angle/Escape/menu/reduced motion, native drag flight survives dragend. Midflight lift 13.31px, shadow .48, impact .85, rook delay 73ms; material timing 376/486ms. Visual only, no position/history/clock/captured count committed.
- Actual 96 WebP decode, 9 board atlases, 12 material combinations, system contrast & explicit contrast, 5 viewport VI/EN menu/setup, preference reload/reset/failure; 1280x720 and 844x768 independent sidebar scrolling; 14 model, 13 DOM, 128 geometry, prefs checks. 201 assets byte-identical to V13.
- Standalone web ZIP 2,357,447 bytes; 96 lossless WebP, zero PNG, integrity validated and extracted locally. Full source preserves PNG, mesh, original generator and current tests/evidence. No Host or legal engine, no native Windows/physical device/GPU benchmark, no audio, no publish/merge.
