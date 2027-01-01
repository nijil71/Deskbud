# Character packs

Deskbud can wear a custom character instead of the built-in buddy. Settings → Him → His looks also includes six built-in ink characters: Ronin, Kaito, Sora, Nyx, Vesper and Sumi. Those six ride the same live rig as Default, so head turns, hair springs, blinking, eye tracking, expressions, hats and props still work. Walking, drag and drop, the right-click menu, speech bubbles, notifications and tools stay the same.

Skins and the in-app customizer still apply to the **Default** buddy. Imported packs still use their own sprite drawings. See [SKINS.md](SKINS.md).

## Import a pack

Settings → Him → His looks:

1. Drop a character **folder** or **`.zip`** on the import box, or
2. Open **Add or make your own**, then press **Choose a folder** or **Choose a .zip**

A character opens in a preview first. Try each state against light, dark and busy backgrounds, at small or large size, facing either direction and leaning left or right. Expand **Compatibility and state fallbacks** to see which artwork each meaning uses. **Import and use** installs and selects the reviewed pack. Cancel leaves your installed packs and current character unchanged. The source must remain unchanged between preview and import; otherwise preview it again. Replacing an existing ID stages the new pack before swapping it in, preserving the old pack when validation or copying fails.

Selecting an installed custom character also opens this preview. **Preview states and compatibility** works for Default and the built-in cast too. Preview sizes are relative; they do not simulate Windows scaling.

A skin `.json` dropped there is imported as a skin. **Open folder** is there if you want to look at the installed packs.

A zip can hold the pack files at the root, or inside one folder.

If the selected pack is deleted or invalid, Deskbud falls back to the built-in buddy.

## Manifest

```json
{
  "id": "pip",
  "name": "Pip",
  "author": "You",
  "version": "1.0.0",
  "scale": 1,
  "flipOnLeft": true,
  "pixelated": false,
  "states": {
    "idle": "idle.svg",
    "walk": "walk.svg",
    "working": "working.svg",
    "happy": "happy.svg",
    "sleep": "sleep.svg",
    "alert": "alert.svg",
    "thinking": "thinking.svg"
  }
}
```

| Field | Notes |
|---|---|
| `id` | Lowercase letters, digits, `_` or `-`. Not `builtin`. |
| `name` | Shown in Settings. |
| `scale` | 0.4–2.2. Default 1. |
| `flipOnLeft` | Mirror the image when he faces left. Default true. |
| `pixelated` | Crisp pixels for pixel art. |
| `states.idle` | Required. Missing legacy states use idle. |
| `states.listening`, `states.permission`, `states.failure` | Optional; fall back to alert, then idle. |
| `states.thinking` | Optional; falls back to working, then idle. |
| `states.success` | Optional; falls back to happy, then idle. |
| `geometry.width`, `geometry.height` | Canvas in rig pixels, 40–400 each; defaults 200 × 250. Artwork fits inside, centered horizontally and aligned to the bottom. |
| `geometry.anchor` | `{ "x": 0.5, "y": 1 }` by default; normalized canvas position placed at the buddy's feet. Values clamp to 0–1. |
| `geometry.hitArea` | Optional `{ "x": 0.1, "y": 0.1, "w": 0.8, "h": 0.9 }`, normalized within the fitted image. Otherwise an alpha sample excludes transparent margins. |

Supported files: `.png`, `.webp`, `.svg`, `.gif`. File names stay inside the pack folder: no `..`, no subfolders, no web links.

## State meanings and pointer bounds

The same behavioral state drives the live character's accessible label and the imported sprite: Ready, Moving, Listening, Thinking, Working, Needs your answer, Attention, Done, Needs another try and Resting. Closed eyes during a drink, stretch or blink do not mean sleep. Voice phases and coding-agent waiting/thinking retain their meanings; held menu poses retain the underlying action's state.

Drawing and pointer bounds share scale, squash, rotation, mirroring and anchor coordinates. Native pointer regions approximate rotated rectangles with 16 horizontal strips. This follows the artwork envelope, not every transparent hole inside it. Automatic alpha bounds sample one decoded frame at 128 × 128; animated packs should define `hitArea` for their full animation envelope. Unloaded or broken artwork has no pointer area. With less motion, imported imagery uses a static poster; returning to full motion restores its source.

## Safe files

Deskbud rejects path traversal, zip-slip, external URLs, shortcuts, and files that resolve outside the pack. SVG is sanitised on the Rust and TypeScript sides: no scripts, handlers, `foreignObject` or remote images.

Limits: 32 KB manifest, 48 KB SVG, 512 KB per image, 2 MB per pack, 4 MB per zip, 32 files.

Installed packs live in `%APPDATA%\com.deskbud.app\characters\`.

## Share a pack

Zip the folder. The other person drops the zip on Settings → Him → His looks. Nothing is uploaded.
