# Project Engineering Rules

Keep context lean: use installed global skills on demand rather than duplicating long guides here.

## 1. Visual & UI Craft (Anti-AI-Slop)
- Before building or reshaping UI (web viewer or Android Compose), activate `frontend-design` to commit to an intentional palette, typography, layout, and spacing thesis—avoid generic centered-card or purple-gradient defaults.
- Run a `web-design-guidelines` review on web UI changes for accessibility, keyboard focus, contrast, responsive layout, and reduced-motion hygiene.

## 2. Disciplined Build & Debugging
- Clarify ambiguities and agree on a plan before non-trivial architectural changes.
- Activate `test-driven-development` when adding core logic (coordinate math, binary encoders, parsers, exporters) and write failing tests first.
- Activate `systematic-debugging` on any bug or test failure—trace root causes before proposing patches.
- Verify frontend changes with `webapp-testing` (Playwright UI checks, screenshots, zero console errors) rather than relying on builds alone.

## 3. Security & Supply Chain
- Run `differential-review` before merging meaningful diffs or PRs, especially touching file I/O, ZIP import/export (reject path traversal), permissions, or serialization.
- Run `supply-chain-risk-auditor` before adding new third-party dependencies to npm, Python, or Gradle; prefer official maintainers and pinned versions.
- Keep personal scans, photos, `.blend`, and generated `.glb` outputs ignored by Git. Never commit tokens, credentials, or third-party assets without explicit licensing clearance.
- Review any third-party `SKILL.md` and bundled `scripts/` before installing. Never run active scanning or fuzzing against unauthorized targets.

## 4. 3D Pipeline & Compatibility Standards
- Standard internal coordinates: **meters, right-handed, +Y up** (floor at `y = 0`). Convert deterministically to Blender's **Z-up** on `.blend` export while preserving metric scale (`1.0`).
- Preserve `house-capture/5` field compatibility for Android capture bundles so existing tools remain interoperable.
- Export unbatched, named object hierarchies (`01_Reference_Scan`, `02_Architecture`, `03_Furniture`, `04_Cameras`) for Blender editing; apply draw-call batching only at viewer runtime.

## 5. Installed Global Skills Quick Reference
- Design: `frontend-design`, `web-design-guidelines`
- Verification & Process: `webapp-testing`, `test-driven-development`, `systematic-debugging`
- Security: `differential-review`, `supply-chain-risk-auditor`
