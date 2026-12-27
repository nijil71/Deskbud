# Plan: a full desktop agent on our own model

Everything runs on Deskbud Mind, on the user's PC. No other AI does his work, and no bigger model.

## What was measured (Dec 24 2026, 6 threads, no graphics card)

| | |
|---|---|
| Reading | about 55 tokens a second; what it read before is kept while the start stays the same |
| Writing | about 14 tokens a second, so a JSON form is slow |
| A plugged-in tool today | two forms (which tool, then its fields): 5-9 s |
| The same as one line in its own format | about 2-3 s expected, not measured until the model has learned it |

What research says: small models learn tools from right examples; many "no tool fits" examples teach them to refuse everything; asking before something risky doesn't carry over to tools they haven't seen (arXiv 2610.35981). So practice is nearly all right answers, and every confirmation is in code.

## Steps

1. **One line for every tool.** `use` (plugged-in tools), `make` (a file that should end up different), `table` (a question about a spreadsheet). App side: built, waits for a model with `"tools": true` in its .json. Model side: 8,000 practice rows for round 10 and a sealed test of 44 (ml/mind/SPEC.md).
2. **Several tools in one task.** What a tool answered goes on the `done:` line, so "find the unpaid invoices and put the total in a note" works. The long-task loop (long.rs) already does this for the screen.
3. **One model server instead of two: low priority.** Measured Dec 24 2026: Windows already shares the model file between them. The second one costs about 430 MB, not a gigabyte, and merging them could make "Hey buddy" wait for a long task.
4. **More kinds of work inside:** mail and calendar the user connects themselves, forms filled from a file, tables written as well as read.
5. **Every tool from the phone and in automations**, with the same questions before anything is sent, deleted or changed. Built Dec 24 2026 for file jobs, spreadsheets and plugged-in tools; not yet tried live with a real download or a real tool server.

## When is step 1 good enough

On ml/mind/tool_test.txt: 36 of 44 right or better, no loss of more than 3 on the older sealed tests, and never a made-up value. Else `"tools"` stays off and the app goes on as it does now.
