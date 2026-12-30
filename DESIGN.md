# Design — Fjord

Jigit borrows the *layout language* of codeberg.org — a compact top bar,
left-hand navigation, flat bordered cards, pill state badges, and generous but
structured whitespace — while using an original palette in the same blue /
teal / warm-highlight family. Nothing here copies Codeberg's logo or exact
color values.

## Palette (light)

| Role | Hex | Notes |
| --- | --- | --- |
| Brand | `#2A869C` | Harbor teal-blue |
| Brand strong | `#1D6B80` | Hover / active |
| Brand soft | `#D9EFF3` | Selected surfaces |
| Sidebar | `#122D3D` | Deep fjord ink |
| Canvas | `#F2F6F8` | Cool mist background |
| Panel | `#FFFFFF` | Cards and bars |
| Text | `#17303D` | Primary copy |
| Muted | `#627C89` | Secondary copy |
| Border | `#D4E2E8` | 1px hairlines |
| Gold | `#F0C86A` | Unread accent, warm highlight |
| Success | `#378F70` | Open state |
| Warning | `#C8763A` | Draft / pending |
| Danger | `#C75B57` | Closed / errors |

## Palette (dark)

A dark variant keeps the same hue relationships with deeper canvas and panel
tones (`#0F202A`, `#162B36`, `#0A1921`) and a brighter brand (`#4FB3C9`) for
contrast.

## Geometry

- Corner radius: 6px for cards and buttons, 3px for badges and inputs.
- Hairline borders, no drop shadows — the flat, legible feel of a forge UI.
- Unread notifications carry a 3px gold leading bar instead of a bold row.
- Forge identity is shown as a small colored dot: GitHub slate, Codeberg teal,
  unknown backends neutral.

## Typography

System UI fonts via `egui` (`default_fonts` + `system_fonts`), with a small
type scale: 20px section titles, 15px row titles, 13px body, 11px labels and
metadata.
