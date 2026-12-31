# A2 v7 checkpoint — 2026-12-31 00:22 ICT
## Changes from v6
- 24 alpha-silhouette masks from the actual body image geometry for two angles × two sides × six kinds. Individual raised pieces have a transparent clipped mouse/touch/drag hit target; grid buttons keep all keyboard/ARIA semantics. Click a pawn's raised head above its tile and select its actual square, not the adjacent rank.
- Select/drag lift matches hit target and separate contact shadow. While demonstration plays, source hit is disabled; returned fixture is immutable.
- Self-reviewed actual browser screenshots: found rectangular edge artifact in the first CSS shadow, fixed radial falloff to transparent before rectangle edge. Lighter walnut dark-square palette improves brown piece contrast. Actual screenshots at 1440/390 regenerated after fix.
## Verified
- Node: 9 model, 11 DOM emulation, 128 projected cells/2 angle checks, 24 masks, 96 original unique body-only sprite assets.
- Chromium 158 via pinned test-only local runner, actual 1440 and 390 smoke: all 64 physical centers select intended square; all 32 projected base anchors within 1.1px; head outside e2 tile is clickable; flip, alternate angle, theme, reduced motion. Desktop full motion with actual Web Animations and independent shadow passed, fixture position unchanged after demonstration.
- Actual native browser HTML drag/drop e2 piece to e4 tile passed; actual keyboard roving focus and Enter passed, ARIA grid remains 64 keyboard cells and hit overlay aria-hidden. Emulated touchscreen 390 e2/e4 passed, reduced motion skips flight.
- V6 prior same board geometry passed Chromium 1440×1050, 1280×900, 844×1100, 390×844, 320×720 including no horizontal overflow and clicks; all 12 material combinations also passed. V7 explicitly rechecked 1440 and 390 for new click overlay. Do not call this real mobile hardware or Windows native validation.
- browser-1440.png and browser-390.png are actual headless Chromium screenshots, visually inspected. Preview-30/40 are independent reconstructed review renders, not browser captures.
- No source repo change, publication, real Host or engine; no default background music. User has not yet given final design/merge approval.
## Next self-review
- Compare all four material styles and three board textures in actual browser at both angles and dark/light: contrast especially brown on brown, metallic tinted reflection, porcelain roughness, stone grain; avoid just recoloring. Improve actual light/shadow plausibility with small cautious changes and rerender 96 sprites if needed; retain original mesh.
- Mobile UI refine: main board/clock first, progressively disclose settings instead of exhaustive page, preserve accessible move list at 320px. Desktop hierarchy/clock avatars/material previews can improve. Keyboard focus indicator, 44px controls, no clip/overflow on tiny layouts.
- Benchmark actual startup asset footprint and motion frame intervals if supported; avoid false FPS/hardware claims. Maintain independent original mesh and source files, checkpoint latest package to Library. Stop at 08:00 ICT and summarize newest artifact, actual test evidence, limitations.

## 00:29 ICT addendum: Sovereign (Cino decision)
- Fifth difficulty added to the visual-preview menu, exact wire value sovereign; VI Thiên Vương, EN menu Sovereign and expanded Celestial Sovereign description. Existing easy/medium/hard/auto untouched. No real Host capability implied.
- Local 9 model + 12 DOM emulation checks pass; 128 projection cells and 96 sprites unaffected.
- Contract PR #7 f4b528c: 135 fixtures, 7 wire tests, Wire + Foundation CI green. Old A2 PR #3 menu update 57aee40: A2 + Foundation CI green. Both draft, B review and Host update required; Cino decides merge.
