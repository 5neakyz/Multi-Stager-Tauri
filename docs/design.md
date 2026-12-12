# Design notes: "Runner Terminal" style

> **Credit.** These themes are **heavily inspired by the art direction of Bungie's *Marathon* (2026)**: its website and in-game UI.
> They are **not my own design**. The look belongs to Bungie; this is a fan style study applied to Multi-Stager's colour themes.
> No Marathon logos, artwork or proprietary fonts are used, and Multi-Stager is not affiliated with Bungie.

A rough design reference based on the website plus in-game UI screenshots.
Multi-Stager uses it for its six "Runner Terminal" colour themes (§7). It keeps its own name and icon, and uses none of Marathon's logos, art or proprietary fonts.

---

## 1. What makes the look

| Trait | Where it shows up | How we copy it |
|---|---|---|
| **One acid accent on near-black** | Lime `#C0FE04` on `#131316` everywhere: loaders, "Completed" bars, headings | Each scheme has exactly one loud accent and one quieter "signal" colour |
| **Big flat colour blocks** | Title screen is solid lime; the CyAc ticket is solid green; faction toasts have a solid lilac or red square | Use full-bleed accent panels, not gradients |
| **Corporate-dystopia documents** | "Runner Account Report" ticket, notched edges, tick marks, vertical micro text, ".....OK" leader lines | Notched `clip-path` cards, ruler ticks, rotated mono labels |
| **Three type voices** | Ultra-wide grotesk (PRESS TO CONTINUE), condensed serif (RANK 1 ACHIEVED), mono (all body copy) | Archivo Expanded / Instrument Serif / JetBrains Mono, plus Silkscreen for pixel numbers |
| **Pixel-grid iconography** | Loader creatures and icons built from rounded squares on a dim grid | CSS grid of 2px-radius cells, some lit in accent and some in grey |
| **Hairline HUD furniture** | `+` crosshairs, corner brackets, diagonal slashes, 1px rules | Absolutely positioned decorative elements, 1px lines in `--line` |
| **Film grain** | Subtle noise over every dark surface | SVG `feTurbulence` overlay at about 6% opacity |
| **Barcodes and glyph strings** | `‖‖‖ ✕ ◉ 2893` under the title | Repeating-gradient barcode plus pixel-font codes |

---

## 2. Colours pulled from the source

Sampled straight from the screenshot pixels and the site CSS (`--primary: #c0fe04`).

### Accents
| Swatch | Hex | Source |
|---|---|---|
| 🟩 Runner Lime | `#C0FE04` | Site `--primary`, title screen, loaders, Codex "Completed" |
| Lime (UI text) | `#BCF519` / `#BBEA11` | Codex card highlights |
| Lime (dim) | `#59730F` | "PRESS TO CONTINUE" text on lime |
| Lime (mid) | `#A3CF28` | Half-lit loader pixels |
| 🟢 CyAc Green | `#00D64C` | CyberAcme account ticket |
| CyAc Green (deep) | `#0CB844` | Codex logo |
| 🟪 Mida Lilac | `#CC88F0` | Mida faction toast |
| Codex Magenta | `#B026FF` (approx.) | "Access Codex" button glow |
| 🟥 Arachne Red | `#EC131F` | Arachne faction toast |
| Alert Red | `#F30041` | Site alternate `--primary` |
| 🟧 Signal Orange | `#F24723` | Site CSS accent |
| Fungal Pink | `#E8487F` (approx.) | Tau Ceti fungus key art |
| Tau Teal | `#1A534F` / `#0C201D` | Codex background, Symbiosis key art |

### Neutrals (cool, slightly blue-violet greys)
| Hex | Use |
|---|---|
| `#131316` | Deepest background (loading screen) |
| `#1C1C1C` | Site dark |
| `#1F1F23` | Ticket screen background |
| `#212126` | Patch-notes panel |
| `#303137` | Menu buttons, raised surfaces |
| `#3B3A44` | Borders, empty progress cells |
| `#4B4D57` | Scrollbars, icon fills |
| `#646778` | Unlit loader pixels, muted text |
| `#A8A8AC` | Secondary text |
| `#D0D0D4` | Primary text on dark |
| `#E5E5E6` | Selected menu item fill |

---

## 3. The schemes

All six use the same token names, so a theme is just a block of CSS variables.

```
--bg          page background
--panel       cards, sections
--raised      buttons, inputs, hovered rows
--line        borders, hairlines, empty cells
--muted       tertiary text, unlit pixels
--text        primary text
--text-dim    secondary text
--accent      the one loud colour
--accent-ink  text placed ON accent
--accent-dim  accent at low intensity (half-lit pixels, tracks)
--signal      secondary highlight (tags, toasts)
--alert       errors, warnings, destructive actions
```

### A. DEFAULTRUNNER (default): lime on charcoal
The core game UI. High energy and most like the source.
| token | hex |
|---|---|
| bg | `#131316` |
| panel | `#1F1F23` |
| raised | `#303137` |
| line | `#3B3A44` |
| muted | `#646778` |
| text | `#E5E5E6` |
| text-dim | `#A8A8AC` |
| accent | `#C0FE04` |
| accent-ink | `#131316` |
| accent-dim | `#59730F` |
| signal | `#CC88F0` |
| alert | `#F30041` |

### B. GREENRUNNER: green on graphite
Taken from the CyberAcme debt-collection terminal. Colder and more bureaucratic. Good for dashboards.
| token | hex |
|---|---|
| bg | `#1A1A1E` |
| panel | `#201F24` |
| raised | `#2A2A30` |
| line | `#2E3A33` |
| muted | `#4E6656` |
| text | `#D7F5E0` |
| text-dim | `#7FB592` |
| accent | `#00D64C` |
| accent-ink | `#0E0F10` |
| accent-dim | `#0A6B2E` |
| signal | `#E9EBED` |
| alert | `#EC131F` |

### C. PURPLERUNNER: lilac on violet-ink
Taken from the Mida faction toast. Softer, a bit luxurious, with lime kept as a small pop.
| token | hex |
|---|---|
| bg | `#17151B` |
| panel | `#211D24` |
| raised | `#2E2833` |
| line | `#423B47` |
| muted | `#6E6478` |
| text | `#EEE8F2` |
| text-dim | `#B5A9BE` |
| accent | `#CC88F0` |
| accent-ink | `#17151B` |
| accent-dim | `#5E3A75` |
| signal | `#C0FE04` |
| alert | `#F24723` |

### D. REDRUNNER: red alert on blackout
Taken from the Arachne faction toast. Aggressive, so use it for events, warnings and "hardcore" pages.
| token | hex |
|---|---|
| bg | `#110F11` |
| panel | `#1D191C` |
| raised | `#2B2427` |
| line | `#3E3337` |
| muted | `#6D5A60` |
| text | `#F2E9E9` |
| text-dim | `#B8A3A6` |
| accent | `#EC131F` |
| accent-ink | `#110F11` |
| accent-dim | `#6E0E14` |
| signal | `#E5E5E6` |
| alert | `#F24723` |

### E. INVERTEDRUNNER: inverted, black on lime
The title screen. A light theme: solid lime page with black ink. Use it for hero bands, posters and one-off landing pages, not long reading.
| token | hex |
|---|---|
| bg | `#C0FE04` |
| panel | `#B1EC04` |
| raised | `#A3DA05` |
| line | `#59730F` |
| muted | `#4A600C` |
| text | `#0B0C0A` |
| text-dim | `#3A4A0A` |
| accent | `#0B0C0A` |
| accent-ink | `#C0FE04` |
| accent-dim | `#7E9E14` |
| signal | `#7A2BD9` |
| alert | `#D4002F` |

### F. PINKRUNNER: fungal pink on deep teal
Taken from the Symbiosis key art and the Codex backdrop. The most atmospheric scheme, good for lore and story pages.
| token | hex |
|---|---|
| bg | `#0C201D` |
| panel | `#142B27` |
| raised | `#1F3833` |
| line | `#2C4B45` |
| muted | `#4E7A72` |
| text | `#E4F1EE` |
| text-dim | `#9BB9B2` |
| accent | `#E8487F` |
| accent-ink | `#0C201D` |
| accent-dim | `#7A2A4A` |
| signal | `#BCF519` |
| alert | `#F24723` |

---

## 4. Typography

The originals are proprietary (Marathon Shapiro, PP Fraktion Mono, TT Interphases Pro). These are free Google Fonts stand-ins:

| Role | Original feel | Stand-in | Usage |
|---|---|---|---|
| Display | Ultra-wide heavy grotesk | **Archivo** (wdth 125, wght 800–900) | H1/H2, buttons, ALL CAPS |
| Editorial | Tight condensed serif | **Instrument Serif** | Big announcements, "RANK 1 ACHIEVED" moments |
| Body / UI | Mono | **JetBrains Mono** | All paragraphs, nav, labels. Uppercase with wide tracking for labels |
| Pixel | Bitmap numerals | **Silkscreen** | Counters, codes, barcodes, IDs |

Rules:
- Labels are mono, uppercase, `letter-spacing: 0.12em`, 11–13px.
- Display headings are uppercase and tight (`letter-spacing: -0.01em`).
- Body copy is mono at 15–16px with line-height 1.6, sentence case.
- Never put more than one serif headline on a screen. It is the "event" voice.

---

## 5. Shapes and motifs

- **Corners:** mostly square. Buttons and menu rows get a small 4–6px radius (see the patch-notes menu). Pixel cells get 2–3px.
- **Notched ticket:** cards cut with `clip-path` so the side edges have angled tabs, like the CyAc report.
- **Ruler ticks:** short 1px vertical ticks above and below panels.
- **Crosshair `+`:** 1px, placed at panel corners and in empty space.
- **Pixel grid:** a 7×7 to 20×20 grid of rounded squares. Unlit cells use `--raised`, lit cells use `--accent` and half-lit cells use `--accent-dim`.
- **Progress:** segmented blocks, not smooth bars (`0/5 ▢▢▢▢▢`).
- **Grain:** a noise overlay on everything. Turn it off for INVERTEDRUNNER, or keep it very faint.
- **Leader lines:** `CORE 1 . . . . . . . OK` in tiny mono.

---

## 6. Components in the original template

The study started as a web template with these pieces. Not all of them fit a desktop tool; §7 lists what Multi-Stager uses.

1. Top bar: wordmark, mono nav, theme switcher, CTA
2. Hero: big wide-grotesk headline, barcode and code strip, pixel-grid creature, crosshairs
3. "Press to continue" style marquee strip
4. Feature cards in a 3-column grid with icons and segmented progress
5. Patch notes: side menu plus content panel (the Symbiosis screen)
6. Account ticket: notched report card with big pixel numbers
7. Toast / notification: solid accent square plus serif headline
8. Codex objectives card: completed bars and a segmented tracker
9. Footer: leader-line status list and fine print

---

## 7. How Multi-Stager applies it

All six schemes ship as themes, picked in **Settings → Appearance** (cards that preview each scheme, with the credit above shown beside them). **DefaultRunner** is the default for new installs; VS Code Dark / Light Modern remain available.

| Where | File |
|---|---|
| Scheme tokens (§3), mapping onto the app's tokens, motifs | `src/marathon.css` |
| Theme list, picker swatches, credit text | `src/lib/themes.ts` |
| `Theme` enum, persisted in `settings.json` | `src-tauri/src/settings.rs` |
| Picker | `src/lib/views/SettingsView.svelte` |

Choosing a Runner theme sets `<html data-theme="defaultrunner" data-style="marathon">` (or `greenrunner`, `purplerunner`, `redrunner`, `invertedrunner`, `pinkrunner`).

Differences from the template, for a dense operator tool:

- **Status colours.** The app needs pass / fail / warn for unit checks, so each scheme adds `--m-pass` (green or lime) and `--m-warn`. Fail uses `--alert`; info uses `--signal`.
- **Body size.** Mono body text is 12px, not 15–16px, so device panels and terminals fit on one screen.
- **Fonts are bundled** (`@fontsource`), because the app runs offline. Terminals use JetBrains Mono too.
- **Used:** mono labels with wide tracking; Archivo display view titles and Settings headings; one serif headline (the confirm dialog title); Silkscreen for port names, badges and theme codes; flat accent blocks before view titles; 4px-radius buttons in caps; pixel-cell status dots; segmented progress bars; a 1px crosshair in each view; a notched ticket dialog with ruler ticks; toasts with a solid colour square; grain at 6% (2.5% on InvertedRunner); barcodes and pixel codes on the theme cards.
- **Not used:** hero, marquee, pixel-grid creature and leader-line footer. They don't fit a workbench layout.
