# Audit Batch 1: trust and correctness

This branch consolidates the pending changes from PRs #24 and #25 and addresses these audit findings:

| Findings | Change |
| --- | --- |
| B01, B04 | Durable, transactional automation saves; all cards validated before commit; errors returned for create/edit/toggle/delete; old state survives failed writes; edits at capacity preserve identity and paused state |
| B02 | Stable accessible names before/during/after tooltip display; empty tooltips hidden; descriptions attached only when useful |
| B03, B05 | Cached models track provider/file identity; obsolete requests cannot commit index/readiness results; missing explicit files do not fall back; writing-model startup checks its captured selection |
| B09, B10 | Destination disclosure for custom servers; off-PC servers do not masquerade as local; separate text/image/JSON/embedding test results |
| B11, B12 | Separate capture selection/action buttons; numeric crop, box and cover geometry; apply/cancel/undo and keyboard-focus preservation |

The animation/character fixes B06–B08 and later UI/feature recommendations are outside Batch 1.

## Capture Studio

![Capture Studio keyboard crop fields](audit-batch-one-crop.jpg)

Choose Crop, enter Left/Top/Width/Height in pixels, and use Tab to apply field changes. Activate Done to apply the crop, Cancel crop to discard it, or Whole picture to remove it. Ctrl+Z/Ctrl+Y undo and redo committed edits. Choosing Box or Cover exposes an Add button so a region can be created and positioned without dragging.

## Validation

- Frontend tests and production type-check/build.
- Rust regression tests for failed writes/replacement, reload after retry, atomic batches, capacity edits, stale edits, missing/replaced model files, obsolete result rejection, endpoint locality and capability results.
- Browser checks through the real UI with mocked IPC: tooltip names/axe, capture semantics/axe, crop values and Tab focus, apply/undo/redo/cancel, manual covers, failed automation saves/toggles, off-PC disclosure and partial model readiness.
- Windows CI builds a test installer, launches the built executable for a startup smoke check and retains the installer as an artifact. Fork fix branches run the same checks without depending on upstream fork-PR approval.

The native startup smoke test does not replace Narrator testing, full install/upgrade/uninstall coverage, or actual model-quality and hardware evaluation. No model weights or user documents are required by the new unit tests or browser fixtures.
