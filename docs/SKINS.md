# Skins

Deskbud can wear a different palette, and optionally a small SVG overlay, hat or accessory. Animations, expressions and props stay the same. Settings → Him → His looks can also change hair, glasses, outfit, extras and colours on the built-in buddy, and **Save as skin** writes that palette here. To swap the whole drawing, use a [character pack](CHARACTERS.md).

## Where skins live

```
%APPDATA%\com.deskbud.app\skins\
```

Each skin is either:

- a folder with `skin.json` (and optional `.svg` files next to it), or
- a single `.json` pack in that folder.

Settings → Him → His looks → **Add or make your own** has a row of buttons for skins. **Open folder** creates the folder if it is missing. **Reload** picks up files you just added. **Start from an example** writes `skins\my-first-skin\` with a documented example.

If the selected custom skin is deleted or invalid, Deskbud falls back to **Default**.

## `skin.json`

```json
{
  "id": "my-first-skin",
  "name": "My first skin",
  "author": "You",
  "version": "1.0.0",
  "palette": {
    "ink": "#2b2118",
    "paper": "#fff6e4",
    "hair": "#3d2b1f",
    "skin": "#fff6e4",
    "shirt": "#f3e2c0",
    "pants": "#3d2b1f",
    "accent": "#d06a2b",
    "glass": "#2b2118",
    "blush": "#e39a8c"
  },
  "layers": {
    "overlay": "<g><circle cx=\"38\" cy=\"30\" r=\"5.5\" fill=\"var(--accent)\" stroke=\"var(--ink)\" stroke-width=\"2\"/></g>",
    "hat": "hat.svg",
    "accessory": ""
  }
}
```

| Field | Notes |
|---|---|
| `id` | Lowercase letters, digits, `_` or `-`. Must not match a built-in id (`ink`, `night`, `color`, `neon`, `paper`). If omitted, the folder or file name is used. |
| `name` | Shown in Settings. |
| `author`, `version` | Optional. |
| `palette` | `#rgb` or `#rrggbb`. Missing keys keep the Default colours. |
| `fill`, `stroke`, `eye`, `glasses`, `accessory` | Optional colour overrides (`fill.skin`, `stroke.color`, `glasses.stroke`, …). |
| `layers.overlay` | SVG drawn on the face (head-local coordinates, face centre = 0,0). |
| `layers.hat` | SVG shown when no other hat is on (same coordinates as Deskbud's hats). |
| `layers.accessory` | SVG drawn on the body. |

A layer can be SVG markup or the name of an `.svg` file in the same folder.

Built-in looks: **Default** (classic ink), **Night**, **Colour**, **Neon**, **Paper**.

## Safe SVG

Deskbud strips anything that could run code or fetch from outside the pack:

- `<script>`, `<foreignObject>`, `<iframe>`, `<image>`, and similar
- event handlers (`onclick`, `onload`, …)
- `javascript:` URIs
- `<use>` or paint URLs that are not `#fragment` references

Allowed drawing: `svg`, `g`, `path`, `circle`, `ellipse`, `rect`, `line`, `polyline`, `polygon`, `text`, gradients, clip paths. Fills and strokes may use `#hex`, `var(--ink)` and the other skin variables.

Keep each SVG under 24 KB and `skin.json` under 64 KB.

## Share a pack

Zip the skin folder (or send the `.json` file). The other person drops it into their `skins` folder and presses **Reload**. Nothing is uploaded.
