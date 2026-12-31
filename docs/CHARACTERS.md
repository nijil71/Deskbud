# Character packs

Deskbud can wear a custom character instead of the built-in buddy. Settings → Him → His looks also includes six built-in ink characters: Ronin, Kaito, Sora, Nyx, Vesper and Sumi. Those six ride the same live rig as Default, so head turns, hair springs, blinking, eye tracking, expressions, hats and props still work. Walking, drag and drop, the right-click menu, speech bubbles, notifications and tools stay the same.

Skins and the in-app customizer still apply to the **Default** buddy. Imported packs still use their own sprite drawings. See [SKINS.md](SKINS.md).

## Import a pack

Settings → Him → His looks:

1. Drop a character **folder** or **`.zip`** on the import box, or
2. Open **Add or make your own**, then press **Choose a folder** or **Choose a .zip**

A skin `.json` dropped there is imported as a skin. The new character is selected right away. **Open folder** is there if you want to look at the installed packs.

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

Deskbud rejects path traversal, zip-slip, external URLs, shortcuts, and files that resolve outside the pack. SVG is sanitised on the Rust and TypeScript sides: no scripts, handlers, `foreignObject` or remote images.

Limits: 32 KB manifest, 48 KB SVG, 512 KB per image, 2 MB per pack, 4 MB per zip, 32 files.

Installed packs live in `%APPDATA%\com.deskbud.app\characters\`.

## Share a pack

Zip the folder. The other person drops the zip on Settings → Him → His looks. Nothing is uploaded.
