# Maintaining Deskbud's search visibility

The app repository is https://github.com/nijil71/Deskbud. The website source is https://github.com/nijil71/deskbud-website and the live site is https://deskbud-nine.vercel.app/.

## GitHub repository settings (maintainers)

Keep the homepage set to the live site. Suggested About description:

> Free, open-source Windows desktop companion with local AI, Claude Code/Codex/Cursor alerts, focus timers, OCR, and file tools. Built with Rust + Tauri.

Suggested relevant topics:

```text
desktop-companion desktop-pet windows windows-11 productivity local-ai
claude-code codex cursor tauri rust typescript pomodoro ocr automation
```

Topics and the About description are repository settings, not files that a pull request can change. A maintainer with the appropriate permission must apply them on the upstream repository. Keep the name Deskbud consistent across release notes, documentation and the website.

For a precise GitHub repository search, use `deskbud in:name user:nijil71`. Broad results also include similarly named projects; no description or topic setting guarantees first place.

## Google indexing (website owners)

1. Verify a Search Console property for the deployed host you control.
2. Inspect the homepage and the content pages listed in `/sitemap.xml`. Check the selected canonical and any exclusion or crawl errors.
3. Submit the sitemap, then request indexing for new or materially changed pages where appropriate.
4. After deployment, verify HTTP 200 responses, self-referencing canonicals and internal links on the actual production URLs.
5. Track impressions and queries over time. Indexing and ranking are separate; neither a sitemap nor structured data guarantees a ranking.

Use [Google's recrawl guidance](https://developers.google.com/search/docs/crawling-indexing/ask-google-to-recrawl) and [GitHub's topic guidance](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/classifying-your-repository-with-topics). Do not buy stars or links, stuff keywords, or add unsupported ratings to structured data.
