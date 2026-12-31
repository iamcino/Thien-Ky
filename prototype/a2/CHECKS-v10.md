# A2 v10 self-review — 2026-12-31 01:52 ICT
## Design
- Sample comparisons of king and knight in 4 materials/2 sides (shader-comparison-sample.jpg). Retained v10 after adjusting metal specular response and slate/stone diffuse falloff. Linear-light rendering, warm studio key, cooler fill, soft reflected lobes and material-specific Fresnel; original mesh, no ray-traced/PBR runtime claim. All 96 PNG assets regenerated (48 each at 30° and 40°) from the original NumPy/Pillow renderer; sprite sizes and 24 hit masks regenerated.
- High-contrast contour optional, off by default except when OS/browser requests prefers-contrast: more. White gets restrained dark alpha-edge, black gets restrained warm-light alpha-edge, no rectangular border; no movement, geometry or hitbox change, no default cartoon outline.
- Retained v9 board-wide atlases and mobile progressive disclosures. Local file:// still works without server/engine/Internet.
- Visual review of actual browser board material contact sheet: wood, marble, slate x wood, porcelain, silver/bronze, carved stone. Dark stone on slate is the most demanding combo; opt-in edge makes silhouettes easier to read. Default physical lighting preserved.
## Verified
- 9 model checks, 12 DOM emulation checks, 128 geometry checks, 96 regenerated sprites/24 masks.
- Actual Chromium 158.0.8127.0: all 9 atlases loaded and all 12 combinations rendered; 64 squares, 32 pieces, actual image decoding, correct selection, no script errors. Contrast toggle and system preference pass; anchor unchanged. Actual screenshots from material-browser-evidence; material-browser-contact-v10.jpg composed of real Chromium screenshots (not independently rendered). Contrast comparison also actual runtime.
- Actual 320×720 and 390×844 touch emulation, 1440×1050 desktop: no overflow, 44px ancillary controls, responsive settings/info panels, material selection, result modal and focus restore. Board top 190/193/306px; bottom clock edge 514/576/939px. Images browser-v8-*.png produced again on v10 (test file retained legacy name).
- Prior v7 real browser mouse/touch, keyboard, drag, reduced-motion evidence retained in CHECKS-v7.md; re-run as needed for future release.
- No authoritative game state, Host integration, Windows native, real mobile hardware, measured GPU FPS or PBR renderer. No merge, release or publish.
## Next meaningful iteration
Improve highly sculpted knight / crown / mitre visibility (less faceted head, greater material differentiation), add visual confidence in low contrast and examine 40° actual board capture. Evaluate compressed sprite delivery and loading without reducing quality. Re-run browser smoke/drag/keyboard/forced preference tests after visual changes. Avoid unrelated engine work.

## Final re-run 01:53
- Actual Chromium smoke at 1440×1050 and 390×844, visible centers all 64 and mesh-origin error <1.1px. Raised e2 silhouette selects correctly outside its tile, fixture flight and ground shadow animate, no fixture move committed; alternate 40°/flip/light theme pass; 390 reduced motion has no flight. Native HTML pointer drag e2→e4 passes; emulated touch e2/e4 and keyboard roving focus + Enter pass. Logs and real 40°/light captures in evidence-v10.
- Lossless WebP feasibility measured on all 96 PNG: 3,196,219 bytes PNG → 1,946,404 bytes WebP (39.1% lower), alpha and every visible RGBA pixel exact. Not enabled in v10; evaluate WebP runtime and fallback in next iteration.
