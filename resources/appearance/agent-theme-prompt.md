# Create a Clash of Rust theme

Make a `.cor-theme` file for Clash of Rust desktop and Android based on my brief below.
Use the built-in `postal` template, a dark palette with fixed host layout and artwork slots.
Return the finished archive for me to inspect and import through Settings → Appearance → Themes.

## Archive

Write a ZIP with exactly six regular files, using Store or Deflate compression. Use the exact case and paths below. Keep the ZIP at or below 2 MiB, the combined uncompressed files at or below 3 MiB, each SVG at or below 2 MiB, and `theme.json` at or below 4 KiB.

| Path | SVG viewBox example | Display role |
| --- | --- | --- |
| `theme.json` | | Manifest |
| `assets/cat.svg` | `0 0 128 128` | Small app mark |
| `assets/wordmark.svg` | `0 0 480 95` | Title bar and mobile header |
| `assets/landscape.svg` | `0 0 700 266` | Home card and cropped background accents |
| `assets/sprig.svg` | `0 0 315 113` | Header ornament |
| `assets/postmark.svg` | `0 0 207 102` | Small accent stamp |

Each SVG needs the standard `http://www.w3.org/2000/svg` namespace and a viewBox close to the specified aspect ratio. Use paths, groups, basic shapes and local linear or radial gradients. Use hex colors, `none`, or `url(#local-id)` for paint. Use SVG presentation attributes such as `fill`, `stroke` and `fill-opacity`. Supply vector outlines for lettering. Use transparent backgrounds for the mark, wordmark and ornaments. Keep visual detail clear at small sizes.

Keep all artwork self-contained. Script, CSS styles, text elements, `<use>`, filters, raster images, external references, fonts, DTDs, and arbitrary files are outside this format. Use per-shape `fill-opacity` and `stroke-opacity` for translucency. Keep each SVG within 4,096 XML nodes, with at most 500,000 path commands and dimensions no larger than 4,096 units. Avoid placing important art at the edges of the landscape, which is cropped to fit in some layouts.

## `theme.json` example

```json
{
  "version": 1,
  "name": "New Theme",
  "template": "postal",
  "palette": {
    "canvas": "#0b2532",
    "canvas-bottom": "#0d2b38",
    "sidebar": "#0a2432",
    "sidebar-bottom": "#122f3d",
    "surface": "#173641",
    "inset": "#11242d",
    "raised": "#234653",
    "panel-top": "#1c3d49",
    "panel-bottom": "#132f3b",
    "ink": "#fff1d4",
    "secondary": "#d9d3c3",
    "muted": "#b1c0c3",
    "trim": "#c79b5c",
    "line": "#d6ad7270",
    "subtle-line": "#d6ad7236",
    "chrome-hover": "#294955",
    "accent": "#f2ca8d",
    "accent-wash": "#554234",
    "primary": "#a0473a",
    "primary-bottom": "#792720",
    "success": "#a7dbb2",
    "success-wash": "#22453f"
  }
}
```

Use all palette keys, opaque `#RRGGBB` everywhere except `line` and `subtle-line`, which also accept `#RRGGBBAA`. Use a name of up to 48 letters, numbers, spaces, hyphens or underscores. Use lighter text on dark backgrounds with at least 4.5:1 contrast for `ink`, `secondary`, `muted` and `accent` against the canvas, sidebar, surfaces and panel, for `ink` against primary, accent wash and navigation hover, and for `success` against `success-wash`.

Describe the intended look briefly and include the finished archive. The brief for my theme is:

> [Describe the colors, illustration, mark, wordmark and ornaments you want.]
