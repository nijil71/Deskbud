# Audit Batch 3: character clarity and responsive utility motion

B06–B08 are addressed together: slow sleep Z effects no longer promote the frame tier, behavioral state replaces closed-eye inference, and sprite drawing/pointer bounds share the same transform. Sleep retains its breathing, held poses and readable Z marks. Other effects, blending, dragging and urgent interactions keep the faster tiers.

The ten state meanings cover Ready, Moving, Listening, Thinking, Working, Needs your answer, Attention, Done, Needs another try and Resting. Voice phases, coding-agent waiting/thinking and held menu poses use explicit meanings. Legacy six-state packs remain compatible; optional richer states fall back to appropriate legacy artwork. The native loader and TypeScript parser retain the same geometry metadata. Standalone SVG sanitization preserves case-sensitive names without expanding the allowed element/attribute lists.

Settings → Him → His looks offers **Preview states and compatibility**. Custom selection and folder/ZIP import open the same existing dialog component before changing the selected character. Its live preview covers state/fallback, backdrop, relative size, direction, lean, canvas, anchor and pointer metadata. Decode failures disable Apply. Save errors remain visible and retryable. Preview cleanup stops its loop and observers.

Imports read the source first without installing it. On confirmation, assets are copied into a private staging folder inside the library, parsed again and compared with the reviewed content. A changed source or failed copy leaves the old pack untouched. A successful replacement swaps the old directory into a temporary backup first; failed promotion restores it. If restoration itself fails, the backup remains intact and the error names its location. This protects ordinary import failures; it is not crash-proof storage or a cryptographic authenticity check.

## Motion review

| Before | After | Why |
| --- | --- | --- |
| Writing card/chip entry and folded replacement delayed a frequent tool | Immediate controls and action commitment in `src/ai/fx.css` / `fx.ts` | Repeated and keyboard-triggered tools should respond immediately |
| Page content slid, deletion collapsed layout and emitted dust | Immediate page/row changes in `src/panel/polish-ui.ts`, `micro-ui.ts`, `motion-ui.ts` | Remove repeated choreography and animated layout work; existing Undo remains |
| Drops squashed and launched chips; statistics rolled for 520 ms | Static 200 ms format acknowledgement and immediate accessible number updates | Preserve feedback without travel or a queue of overlapping animation |
| Every active effect promoted sleep to 30 fps | Z marks stay at the action's 10 fps; faster particles still promote | Keep the quiet budget without removing sleep acting |
| Closed eyes implied sleep and pointer bounds used a fixed rectangle | Behavioral state and artwork-derived transformed bounds | Meaning and interaction should match what the user sees |

Verdict: the changed utility paths are immediate and retain static feedback. Character key poses, holds, props and blend behavior remain in place. Reduced motion freezes imported imagery and removes drop embellishment. Frame-by-frame 30/10 fps contact sheets and the real renderer regression fixture cover drinking, resting and a held success pose. Remaining native verification is listed below.

## Verification and limits

- `npm test`: 423 tests, including state priority/fallback, canvas normalization, alpha margins, scale/flip/squash/rotation, rotated pointer strips, frame tiers and standalone SVG names.
- `npm run build`: strict TypeScript and production bundling.
- `npm run test:characters`: real Edge renderer at 30 and 10 fps; finite pose/SVG values, attached bottle/book, voice/agent states, transformed sprite hit tests, all preview meanings, failed save/cancel, reduced-motion source restoration and immediate utility commitment. Its live scheduler probe observes settled sleep for four seconds after a two-second blend allowance, requiring only a 10 fps target while effects remain active. This is a renderer proxy, not a native battery measurement.
- `npm run film` at 30 and 10 fps: contact sheets for held drink/sleep/thumb poses. Inspect spacing and prop attachment frame by frame; long holds are intentional character acting.
- Windows CI also runs Rust tests, builds `npm run release -- test`, smoke-launches the executable and uploads `deskbud-test-installer` plus `deskbud-character-checks` artifacts.
- **Not verified:** real Windows pointer passthrough/drag at mixed monitor DPI, native battery/CPU use and mid-import process termination. Browser geometry checks do not establish those outcomes. Animated-image auto bounds represent one decoded frame; authors should provide an explicit full-envelope hit area.

This branch builds on the still-open Batch 2 branch. The PR links a Batch 3-only comparison; earlier changes remain in the upstream PR diff until their prerequisite PRs land. No PR is merged by this work.
