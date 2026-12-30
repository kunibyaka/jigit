# Design — Fjord

Jigit borrows the *layout language* of codeberg.org — a compact top bar,
left-hand navigation, flat bordered cards, pill state badges, and generous but
structured whitespace — while using an original palette in the same blue /
teal / warm-highlight family. Nothing here copies Codeberg's logo or exact
color values.

## Palette (light)

| Role | Hex | Notes |
| --- | --- | --- |
| Brand | `#27859C` | Harbor teal-blue |
| Brand strong | `#1A6A80` | Hover / active |
| Brand soft | `#D8EEF3` | Selected surfaces |
| Sidebar | `#0F2C3B` | Deep fjord ink |
| Canvas | `#F3F7F9` | Cool mist background |
| Panel | `#FFFFFF` | Cards and bars |
| Text | `#152E3B` | Primary copy |
| Muted | `#5E7986` | Secondary copy |
| Border | `#D2E0E6` | 1px hairlines |
| Gold | `#D99A2E` | Unread accent, warm highlight |
| Success | `#2F8E6C` | Open state |
| Warning | `#C8763A` | Draft / pending |
| Danger | `#C8524B` | Closed / errors |

## Palette (dark, default)

The dark theme is the default and uses a deep fjord ink canvas (`#0B1820`),
panel (`#112430`), sidebar (`#07131A`), borders (`#223D4A`), a brighter brand
(`#3DAFC7` / `#64C8DB`) and a warm gold accent (`#E8B64F`) for highlights and
high activity. Both themes keep the same hue relationships and stay distinct
from Codeberg's exact blue palette.

## Geometry

- Corner radius: 6px for cards and buttons, 3px for badges and inputs.
- Hairline borders, no drop shadows — the flat, legible feel of a forge UI.
- Unread notifications carry a 3px gold leading bar instead of a bold row.
- Forge identity is shown as a small colored dot: GitHub slate, Codeberg teal,
  unknown backends neutral.

## Motion

- Sidebar navigation and account buttons ease their hover highlight over
  140 ms instead of snapping.
- The top bar shows an indeterminate sliding progress bar while accounts sync,
  the repository list uses pulsing skeleton rows, and account sync dots pulse
  while loading.
- `prefers-reduced-motion` is not wired yet; animations are short and subtle.

## Typography

Built-in `egui` fonts (`default_fonts` only; no system font scanning), with a
small type scale: 20px section titles, 15px row titles, 13px body, 11px labels
and metadata.
