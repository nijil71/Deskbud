# Audit Batch 2: make existing capabilities understandable

Automations now have a field editor for **When**, **Only if**, **Do** and **Repeat**. You can start with a sentence or create directly with fields. Relevant trigger details appear as you choose a trigger; existing details remain visible. Changing the trigger clears its previous details explicitly. Unsupported conditions, invalid thresholds, missing matches and unsupported schedule combinations return errors before saving. Action planning and all existing runtime guards remain in the backend.

1. Create with fields or describe a goal, then review the interpreted fields.
2. **Review changes** validates edited fields. Editing invalidates the previous review and disables Preview/Save until reviewed again.
3. **Preview** displays the trigger, present condition result, source folder, planned action text and approval/countdown requirements. It executes no actions, reads no event file contents and loads no model. It uses a sample trigger; it does not promise that an app, provider or future file is ready.
4. **Enable automation** saves the draft. Editing a saved automation preserves its enabled/paused state. Search finds saved triggers and actions.
5. **Run now** opens a separate review of real actions. It explicitly bypasses scheduling/conditions and runs even when paused. File-dependent runs name the newest matching file; changed action settings or file metadata invalidate that review. Message/clipboard actions requiring event context wait for a real trigger. Destructive approvals and power countdowns still apply.
6. Run history shows Queued, Waiting, Needs approval, Blocked, Skipped, Running, Completed, Failed, Cancelled and Interrupted states. Expand a run and choose **Inspect automation** to repair it. Jobs from an edited, paused or removed rule are cancelled before expiry can affect a replacement rule.

The journal is part of the transactional automation file on this PC: latest **100 runs**, up to **7 days**, at most **32 fixed event descriptions** each. It excludes trigger contents, paths, action output and exception text. Expired records are pruned on use/startup. A closed app cannot physically expire files at a precise wall-clock instant. Pending journal entries become Interrupted at restart; pending work is not retried automatically. Clearing history does not cancel queued/active actions; those entries are not recreated by later progress updates. The saved automation's existing last-result field is separate and can contain its local action result.

Deskbud must be open. Missed event triggers are not replayed; scheduled actions may catch up once within two hours (power actions: two minutes). Schedules use Windows local time. Queued jobs expire after four hours. Sending/deleting ask each run; power actions give 30 seconds to cancel. Self-trigger suppression, rate limits and disabling after repeated failures remain active.

## Privacy and data

Settings → **Privacy and data** brings together configured microphone, screen/capture, clipboard, file/activity, AI destination, optional network services, Telegram and external-tool access. It distinguishes Deskbud configuration from Windows permission grants; last-use timestamps are explicitly unavailable. Controls turn off voice/search/AI, stop hints/activity, pause screen-text automations and stop/delete capture history. A separate confirmed control turns off optional news/weather/GitHub alerts/release checks/lyrics services and clears the saved weather location. Existing connection, clipboard and tool screens manage their respective data or permissions. Off does not imply removal of data previously sent to a provider or Telegram.

The same page shows **Find anything** index counts (indexed, queued, failed, missing vectors), last scan, actual default roots, scan limits, exclusions, cache location and the current pause/block reason. Indexing can be paused/resumed, rebuilt or deleted and paused. These actions change cached text/captions/vectors; original files and installed models are retained. Background commits are fenced by an index generation and checked against the current feature setting, including late success/failure and vector responses. Work already sent to a provider cannot be recalled.

The configured roots and exclusions are visible here; this batch does not add custom scope editing. Rebuild retries files that failed previously. Index persistence errors are visible instead of being reported as completed saves.

## Display

Settings → Him → **Panel text size** offers Compact, Comfortable (default) and Large using the existing type tokens. Narrow page navigation has visible earlier/more buttons with accessible names and disabled endpoint states. Wide windows retain the existing sidebar and its keyboard navigation. Existing native dialogs are reused for previews and real-run reviews.

## Validation

- `npm test` and `npm run build`.
- Windows personal-fork CI: Rust tests, test installer and native startup smoke check. The PR links the final run and installer artifact.
- Browser fixtures in `src/dev/batch-two-preview.ts` exercise creation, unsupported conditions, non-executing preview, enable/edit, explicit run review, history, privacy/index controls, navigation overflow and display settings. They never execute native actions. Screenshots are browser fixtures, not evidence of a real file operation or model inference.
- Regression coverage includes bounded/expired journal data, review invalidation, structured field validation, preview guards, old queued-rule invalidation, stale index generations, display fallback and job vocabulary.

This work is based on the unmerged Batch 1 branch. Review the Batch 2-only comparison linked in the PR; the upstream PR includes its prerequisites until Batch 1 lands. No PR is merged by this task.
