# Artisan – approved original Thiên Kỳ models
Cino accepted the HD Artisan look on 2027-01-02, then approved the rounded knight correction. Six original procedural Staunton models, no third-party models or photos; Maztermind Luxury/Premium Tournament informed the contrast of matte mineral bodies, brass and walnut only. The procedural definitions are in `models.pipe`. The knight is an eight-section loft of an authored cubic silhouette, smoothly rounded and carved on both sides; no old extrude-and-bevel geometry remains. The six definitions and two body materials can also be exported by Bob to GLB for a later native renderer, but the Web fixture only ships lossless raster assets.

Bob 2.0 MIT, original upstream: https://github.com/Bndrwe/bob/releases/tag/v2.0. License included. Verified release linux-x86_64-noavx digest: `6e789c5bfa39ce35ead693ddeea95f5c0b38cc1b4e41e593732522cfd21db385`. No executable committed. Rebuild with Python Pillow/NumPy:
```sh
python artisan/generate.py --bob /path/to/bob
python generate-board-textures.py
python test-runtime-assets.py
```
Script camera calibration uses invisible bounds and a separate ±0.5 unit ground marker pair; 640×928 transparent renders, 40 spp, no denoising, premultiplied-alpha resampling to 280×406. Origin (140,328), 190 pixels per unit; no moving frozen shadows. View scales 1 at 30°, .73 at 40° preserve uniform relative size and prevent projected heads from taking adjacent physical square centers. The generated masks share the visible silhouette. `manifest.json` records asset digests, calibration, and bounds. `artisan-assets.js` holds runtime geometry metadata.
