# BTA material animation bridge

**Status:** implemented host-side integration; not yet a first-boot or in-game validation.

The NNS animation object now owns a validated BTA animation handle alongside the existing BCA skeleton handle. `NNS_G3dAnmObjInit` recognizes BTA material resources and releases the handle with the same sidecar lifetime rules used for BCA resources, including resource free, model free, render-object reset and explicit animation-object free.

During `NNS_G3dDraw`, each material name is matched against the BTA material dictionary. The sample uses the NNS object's FX32 frame and ratio, then sends a per-draw texture matrix to the DS texture-matrix stack. The matrix is calculated in integer FX32 arithmetic; there is no floating-point conversion and no mutation of the original NSBMD material resource.

The current matrix builder supports exporter conventions **MAYA (0)** and **MAX (2)**. It deliberately rejects **SI3D (1)** and **XSI (3)** rather than applying an unverified transform. A rejected transform is counted in the NNS model failure diagnostics; the draw falls back to the non-animated material state.

`Arkeon_NNS_G3dMaterialTextureMatrixProbe` checks the fixed-point matrix coefficients for both supported modes and verifies that unsupported modes are rejected. The corresponding Rust unit test runs this C probe in the crate test suite.

## Remaining validation

- Run the full Windows, Linux and Android CI matrix after this change.
- Exercise the real title/opening BTA resources from a legally supplied Platinum data set and compare animated materials against reference frames.
- Verify texture-matrix stack behavior across consecutive materials and nested NNS callers.
- Add SI3D/XSI only after their transform conventions are independently established.
- This change does not complete NitroMain, the opening overlay closure, 2D scene composition or the Android gameplay host.
