# Character packs

Deskbud can wear a custom character instead of the built-in buddy. Walking, drag and drop, the right-click menu, speech bubbles, notifications and tools stay the same. Only the drawing changes.

Skins and the in-app customizer still apply to the **built-in** buddy. See [SKINS.md](SKINS.md).

## Where packs live

```
%APPDATA%\com.deskbud.app\characters\
```

Each pack is a folder with `character.json` or `pack.json`, plus the state images next to it.

Settings → Buddy:

- **Built-in Buddy** or a discovered pack
- **Open folder**, **Reload**, **Create starter character**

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
    "alert": "alert.svg"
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
| `states.idle` | Required. Other states fall back to idle. |

Supported files: `.png`, `.webp`, `.svg`, `.gif`. File names stay inside the pack folder: no `..`, no subfolders, no web links.

## Safe files

Deskbud rejects path traversal, external URLs and files that resolve outside the pack (including symlinks that leave the folder). SVG is sanitised on the Rust and TypeScript sides: no scripts, handlers, `foreignObject` or remote images.

Limits: 32 KB manifest, 48 KB SVG, 512 KB per image, 2 MB per pack.

## Share a pack

Zip the folder. The other person drops it into their `characters` folder and presses **Reload**. Nothing is uploaded.
