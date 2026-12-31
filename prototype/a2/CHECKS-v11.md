# A2 v11 self-review — 2026-12-31 02:42 ICT
## Sculptural changes
- Rounded cap of knight cheek/shoulder: triangulated concave profile, identical subdivision on shared edges, smooth inverse-power distance field, no flat cap, attached eye and nostril. 30° and 40° variants remain mirrored with same ground origin. A first trial had a far-side visible detached eye; measured geometry and repositioned it to the actual surface. A test now confirms no substantial detached alpha components (>=5 px at alpha>=128) for all 96 sprites.
- Bishop: deeper real diagonal mitre groove, refined cap lathe sampling, displaced-surface normal. First trial's coarse groove looked crumpled, re-rendered dense profile and verified clean visible slit.
- Queen: raised scalloped coronet plus connected rounded crests; no change to central finial height. Re-rendered 48 sprite masters across 2 angles, 4 materials, 2 colors, 3 piece types. Others unchanged from v10. Regenerated display sizes and 24 silhouette hit masks.
- Visual before/after: sculpt-v11-comparison.jpg (direct generated mesh images, not browser screenshot). Prior board texturing/lighting/motion/materials maintained.
## Delivery
- Source PNG masters plus local lossless WebP; runtime uses .webp only. Encoder tests exact RGBA for every alpha>0 pixel and exact complete alpha. All 96 WebP expected, all 9 board atlases. Source preserves regeneration method. Browser support: modern WebP browser, not a universal legacy fallback.
- No fake Host/engine; static file:// preview; no production dependency, no repo branch changes, no release or merge.

- Exact measured sprite payload: 3,244,936 B PNG -> 1,976,206 B WebP (39.1% lower), no visible pixel or alpha change. Standalone ZIP v10 3,499,903 B -> v11 2,349,254 B (32.88% smaller); 96 WebP and 0 PNG in runtime. ZIP integrity passed.
## Real testing on the EXTRACTED runtime ZIP, not source directory
- Chromium 158.0.8127.0 decoded every local WebP image (96 × 280×406), both angles and all 9 board atlases. All 12 material pairs rendered, contrast toggle and system preference passed; anchors unchanged. Browser contact sheet is actual captured runtime, reviewed.
- 320×720/390×844 touch-emulation layout, 1440×1050 desktop: no horizontal overflow, 44px ancillary controls, modal, panel disclosure and focus restoration pass. Actual mobile board top 190/193px, clocks bottom 514/576px. Actual 1440 dark board and 40° flipped light theme visually inspected; no cropped tip.
- 1440×1050 and 390×844 smoke passed all 64 visible cell centers and 32 sprite anchors within 1.1px, body hit outside tile, 40°/flip/light theme, preview-only move flight; reduced motion skips flight. Source model/DOM 9/12, 128 geometry, 24 masks, 96 silhouette connectivity and 96 exact-pixel WebP checks pass.
- Full PNG source and current actual browser evidence in this checkpoint; previous evidence remains in v10 checkpoint. No tested actual Windows/mobile hardware, native implementation or Host integration.
- Extracted runtime native HTML drag from e2→e4 passed, and emulated touch e2/e4 + actual keyboard navigation/focus + Enter passed; no extra fixture move committed.
