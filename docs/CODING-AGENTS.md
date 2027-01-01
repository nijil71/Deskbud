# Deskbud for Claude Code, Codex and Cursor

Deskbud is a free Windows desktop companion that shows coding-agent activity and tells you when a task needs attention. It runs alongside your existing agent; it does not replace your editor or terminal.

## Set up agent alerts

1. [Install Deskbud](../README.md#install) on Windows 10 or 11, 64-bit.
2. Right-click the buddy, open **Settings → Developers**, and enable the integration for the agent you use.
3. Follow the integration's setup prompt, then start a new task in that agent.
4. Open the agents list to see sessions waiting for you, stuck, or finished. **Go to it** returns you to the relevant window or session.

Agent integrations are optional. Deskbud installs its hooks when you enable an integration; your agent's hook protocol determines which events and approval controls are available.

## What you can see

- **Claude Code activity:** the buddy acts out reading, editing, building and testing. Additional sessions get small helpers.
- **Task completion:** alerts let you return when a longer task finishes.
- **Requests for attention:** supported permission requests and questions appear with their original command or choices. You decide whether to allow or deny.
- **Multiple agents:** Claude Code, Codex and Cursor sessions share one list, ordered by how long they have waited.

Claude Code supports the richest interaction. Do not assume that every Claude-specific action is available in Codex or Cursor. The [feature reference](FEATURES.md) describes each integration and its limits.

## Optional phone notifications

Settings → Phone can link a Telegram bot you control for alerts and supported replies. This sends selected task information through Telegram; bot chats are not end-to-end encrypted. Read the [privacy table](../README.md#privacy) before enabling it.

Local AI is a separate optional feature. Basic agent status integrations do not require downloading Deskbud's AI model. See [AI helpers](AI.md) for model downloads and hardware requirements.

## Troubleshooting and removal

If a session is missing, check that its integration is enabled and start a new task so the agent emits fresh hook events. Keep the agent's own approval rules enabled. [Report a bug](https://github.com/nijil71/Deskbud/issues/new?template=bug_report.yml) with the Deskbud version, agent and symptoms; omit private prompts, tokens and command contents.

Disable integrations in Deskbud before uninstalling so its hooks can be removed. See [uninstall instructions](../README.md#how-do-i-uninstall).
