---
name: Brisa
description: A lightweight terminal for macOS, Windows and Linux that arrives complete; its website is a sheet of keycaps you can press.
colors:
  ground: "#12161b"
  ink: "#d6dde6"
  accent: "#8fd0ea"
  selection: "#26384a"
  mint: "#8fdcc0"
  coral: "#ef8a80"
  sand: "#e6c07a"
  blue: "#7fb0ea"
  lilac: "#b9a6ec"
  muted: "#b8c3d1"
  dim: "#556171"
  key-face: "color-mix(in oklab, #12161b, #d6dde6 11%)"
  line: "color-mix(in oklab, #12161b, #d6dde6 17%)"
typography:
  display:
    fontFamily: "Anybody, 'Arial Narrow', sans-serif"
    fontSize: "clamp(2.5rem, 1rem + 5.2vw, 5.25rem)"
    fontWeight: 800
    lineHeight: 0.95
    letterSpacing: "-0.025em"
    fontVariation: "'wdth' 105"
  headline:
    fontFamily: "Anybody, 'Arial Narrow', sans-serif"
    fontSize: "clamp(1.7rem, 1.15rem + 1.9vw, 2.75rem)"
    fontWeight: 800
    lineHeight: 1.02
    letterSpacing: "-0.02em"
    fontVariation: "'wdth' 105"
  title:
    fontFamily: "Anybody, 'Arial Narrow', sans-serif"
    fontSize: "clamp(1.15rem, 0.9rem + 3cqi, 1.7rem)"
    fontWeight: 800
    lineHeight: 1.05
    letterSpacing: "-0.01em"
    fontVariation: "'wdth' 105"
  key-letter:
    fontFamily: "Anybody, 'Arial Narrow', sans-serif"
    fontSize: "clamp(3rem, min(15vw, 26vh), 13rem)"
    fontWeight: 800
    lineHeight: 0.78
    fontVariation: "'wdth' 115"
  lede:
    fontFamily: "Schibsted Grotesk, 'Helvetica Neue', sans-serif"
    fontSize: "clamp(1.05rem, 1rem + 0.35vw, 1.3rem)"
    fontWeight: 400
    lineHeight: 1.5
  body:
    fontFamily: "Schibsted Grotesk, 'Helvetica Neue', sans-serif"
    fontSize: "clamp(1rem, 0.95rem + 0.25vw, 1.125rem)"
    fontWeight: 400
    lineHeight: 1.5
  control:
    fontFamily: "Schibsted Grotesk, 'Helvetica Neue', sans-serif"
    fontSize: "0.875rem"
    fontWeight: 600
    lineHeight: 1.5
  label:
    fontFamily: "DM Mono, ui-monospace, Menlo, monospace"
    fontSize: "clamp(0.7rem, 1.3vw, 1.1rem)"
    fontWeight: 400
    lineHeight: 1
  terminal:
    fontFamily: "DM Mono, ui-monospace, Menlo, monospace"
    fontSize: "clamp(0.8rem, 0.72rem + 0.35vw, 0.98rem)"
    fontWeight: 400
    lineHeight: 1.6
rounded:
  swatch: "0.3rem"
  focus: "6px"
  key-chord: "0.4em"
  key-chip: "0.55rem"
  key-fn: "0.65rem"
  pane: "0.9rem"
  key: "1rem"
  surface: "1rem"
  dialog: "1.1rem"
  key-cta: "1.75rem"
  key-poster: "clamp(1rem, 2vw, 1.75rem)"
  key-hero: "clamp(1.1rem, 3vw, 2.75rem)"
spacing:
  key-gap: "0.6rem"
  gutter: "clamp(1rem, 2.8vw, 2.5rem)"
  column-gap: "clamp(2rem, 5vw, 5rem)"
  section-top: "clamp(5rem, 13vh, 9rem)"
components:
  key:
    backgroundColor: "{colors.key-face}"
    textColor: "{colors.ink}"
    rounded: "{rounded.key}"
  key-accent:
    backgroundColor: "{colors.accent}"
    textColor: "{colors.ground}"
    rounded: "{rounded.key}"
  key-mint:
    backgroundColor: "{colors.mint}"
    textColor: "{colors.ground}"
    rounded: "{rounded.key}"
  key-hero:
    backgroundColor: "{colors.key-face}"
    textColor: "{colors.ink}"
    typography: "{typography.key-letter}"
    rounded: "{rounded.key-hero}"
    padding: "clamp(0.7rem, 2.2vw, 2.1rem)"
    height: "clamp(7.5rem, min(40vh, 36vw), 23rem)"
  key-poster:
    backgroundColor: "{colors.key-face}"
    textColor: "{colors.ink}"
    rounded: "{rounded.key-poster}"
    padding: "clamp(0.6rem, 1.2vw, 1.1rem)"
    width: "clamp(5.5rem, 13vw, 10.5rem)"
  key-fn:
    backgroundColor: "{colors.key-face}"
    textColor: "{colors.ink}"
    typography: "{typography.control}"
    rounded: "{rounded.key-fn}"
    padding: "0 0.85rem"
    height: "2.6rem"
  key-chord:
    backgroundColor: "{colors.key-face}"
    textColor: "{colors.ink}"
    rounded: "{rounded.key-chord}"
    padding: "0 0.5em"
    height: "1.9em"
  key-cta:
    backgroundColor: "{colors.mint}"
    textColor: "{colors.ground}"
    rounded: "{rounded.key-cta}"
    padding: "1.4rem 1.5rem 1.3rem"
  theme-key:
    backgroundColor: "{colors.ground}"
    textColor: "{colors.ink}"
    rounded: "1.6rem"
    padding: "clamp(1rem, 1.8vw, 1.6rem)"
  surface-pane:
    backgroundColor: "color-mix(in oklab, color-mix(in oklab, #12161b, black 22%) 78%, transparent)"
    textColor: "{colors.ink}"
    typography: "{typography.terminal}"
    rounded: "{rounded.surface}"
    padding: "1.25rem 1.4rem 1.4rem"
  palette-dialog:
    backgroundColor: "{colors.key-face}"
    textColor: "{colors.ink}"
    rounded: "{rounded.dialog}"
    width: "min(38rem, calc(100vw - 2rem))"
---

# Design System: Brisa

## Overview

**Creative North Star: "Hoja de atajos"**

Brisa's site is a shortcut legend sheet that works. Keycaps in relief are the headlines, the navigation and the controls: every section opens on a poster-size chord, every button is a key with a hard bottom lip, and pressing the real keys on a keyboard depresses every matching keycap on screen. The page is operated the way the app is, so the page itself is the proof.

Colour is not chosen for the site; it is worn. The ground, the ink, the accent and the flood colours of the keys are the app's four themes (Bruma by default, then Tinta, Grafito, Papel) read straight from the theme data, and a theme key recolours the whole site with a circular reveal that grows from the key that was pressed. Behind everything, two soft wind streaks from the logo drift along a single diagonal.

The density is poster on top, instrument underneath: one huge chord and one heavy headline per section, then compact, working material (a live prompt, tiled panes, a config file, benchmark bars) set in the app's own mono face on translucent panes.

**Key Characteristics:**
- Relief keycaps at five scales, from inline chord to hero poster, all one component.
- Whole keys flooded in the active theme's ANSI colours; ground-coloured ink on every flooded key.
- Four complete themes; nothing on the page holds a colour that a theme does not supply.
- Heavy, slightly widened display type against a quiet grotesk and the app's mono.
- Two motions only: key travel (press and spring back) and wind drift on one axis.
- Flat ground, no cards with drop shadows; depth belongs to keys and to the one dialog.

## Colors

The palette is the terminal's own: a near-black blue ground, cool paper ink, one cyan cursor accent and the pastel ANSI row, all swappable as a set. The frontmatter records Bruma, the default.

### Primary
- **Cursor Cyan** (`accent`): the app's cursor colour. Floods the one key in each chord that carries the action (P in the hero, D in the panes chord, the leading key of the benchmark row), draws the blinking caret after the headline, the focus ring, the skip link and the selected cursor-shape key.

### Secondary
- **Prompt Mint** (`mint`, ANSI 2): the download key for the visitor's system in the hero, the closing download key, the run key of the prompt section, and Brisa's own row in the benchmark (bar and figures).

### Tertiary
- **Coral** (`coral`, ANSI 1), **Sand** (`sand`, ANSI 3), **Blue** (`blue`, ANSI 4), **Lilac** (`lilac`, ANSI 5): flood colours for sets of keys where each key is a different thing (the struck-through "no longer installed" keys, pane tab numbers, pane focus outlines) and syntax colours inside terminal surfaces. Coral also marks a failed command block with a 3px bar.

### Neutral
- **Night Ground** (`ground`): page background, and the ink of every flooded key.
- **Paper Ink** (`ink`): body and headline text; the wind streaks are this colour at 16% alpha.
- **Muted** (`muted`, ANSI 7): ledes, pane text, notes, status lines.
- **Dim** (`dim`, ANSI 8): the faintest terminal text only (suggestions, comments).
- **Key Face** (`key-face`): the resting keycap, ground mixed 11% toward ink.
- **Line** (`line`): 1px outlines and rules, ground mixed 17% toward ink.
- **Selection** (`selection`): text selection background.

### Themes

The same roles resolve per theme. `key-face`, `line`, the key lip and the pane fill are always derived by mixing, never set by hand.

| Role | Bruma | Tinta | Grafito | Papel (light) |
| --- | --- | --- | --- | --- |
| ground | #12161b | #17140f | #111111 | #f5f1e8 |
| ink | #d6dde6 | #e8e0d0 | #cfcfcf | #2c2a26 |
| accent | #8fd0ea | #e3b061 | #ff7a45 | #b4532a |
| selection | #26384a | #3a3122 | #333333 | #e2d9c5 |
| mint (ANSI 2) | #8fdcc0 | #a3b88f | #ff7a45 | #3d6b5c |
| coral (ANSI 1) | #ef8a80 | #d9694f | #e5484d | #c0392b |
| sand (ANSI 3) | #e6c07a | #e3b061 | #d4a85a | #b8860b |
| blue (ANSI 4) | #7fb0ea | #8aa4b8 | #8f8f8f | #36648b |
| lilac (ANSI 5) | #b9a6ec | #c49ab0 | #b0b0b0 | #8a4f7d |
| muted (ANSI 7) | #b8c3d1 | #c9bfa9 | #9a9a9a | #6b655a |

Papel swaps two derivations: the ambient key shadow becomes a warm brown at 28% instead of black at 50%, and the pane fill mixes toward white instead of black.

### Named Rules
**The Worn Palette Rule.** Every colour on the page is a theme slot or a mix of two theme slots. A literal hex in a component is a bug, because it will not follow the theme key.

**The Slot, Not Hue Rule.** Tone names (mint, coral, sand, blue, lilac) are Bruma's names for ANSI slots 2, 1, 3, 4, 5. Assign a tone by what the slot means in the terminal, not by the colour you expect; in another theme the slot is a different colour.

**The Ground Ink Rule.** Text and glyphs on any flooded key are the ground colour. Never ink or white.

**The One Flooded Key Rule.** In a chord, only the key that completes the action is flooded. Modifiers stay on the neutral key face.

## Typography

**Display Font:** Anybody, variable width (with Arial Narrow, sans-serif)
**Body Font:** Schibsted Grotesk (with Helvetica Neue, sans-serif)
**Label/Mono Font:** DM Mono, the face bundled with the app (with ui-monospace, Menlo, monospace)

**Character:** Anybody at weight 800 and a slightly widened axis reads like a legend stamped on a keycap, blunt and wide; Schibsted Grotesk keeps the explanations plain; DM Mono is reserved for what the app itself would print.

### Hierarchy
- **Key letter** (800, width 115%, `clamp(3rem, min(15vw, 26vh), 13rem)` in the hero, line-height 0.78): the single letter or glyph on a poster key. Sized by the key, scaled down for section posters and the benchmark row.
- **Display** (800, width 105%, `clamp(2.5rem, 1rem + 5.2vw, 5.25rem)`, line-height 0.95, -0.025em): the one page headline, max 14ch, balanced, followed by the blinking caret.
- **Headline** (800, width 105%, `clamp(1.7rem, 1.15rem + 1.9vw, 2.75rem)`, line-height 1.02, -0.02em): section titles, max 24ch, balanced. Theme names on theme keys and the closing download key use the same voice at their own clamp.
- **Title** (800, width 105%, `clamp(1.15rem, 0.9rem + 3cqi, 1.7rem)`, line-height 1.05, -0.01em): pane titles, sized by their container, and the benchmark result line.
- **Lede** (400, `clamp(1.05rem, 1rem + 0.35vw, 1.3rem)`, line-height 1.5): one muted paragraph under a headline, max 54ch, `text-wrap: pretty`.
- **Body** (400, `clamp(1rem, 0.95rem + 0.25vw, 1.125rem)`, line-height 1.5): default text. Pane text narrows to 44ch at 0.98rem.
- **Control** (600, 0.875rem): text on function-row keys and inline control labels; 700 on small flooded keys.
- **Label** (DM Mono 400, `clamp(0.7rem, 1.3vw, 1.1rem)`, line-height 1, lowercase, ~0.8 opacity): the legend in the top-left corner of a poster key, plus F-numbers, metadata and status lines.
- **Terminal** (DM Mono 400, `clamp(0.8rem, 0.72rem + 0.35vw, 0.98rem)`, line-height 1.6): prompt, output and config surfaces. Tabular figures wherever mono carries numbers.

### Named Rules
**The Mono Is The App Rule.** DM Mono appears only where a key legend, a keystroke, a figure or terminal text is shown. It never sets a sentence of marketing copy.

**The Stamped Weight Rule.** Anybody is used at 800 only, widened to 105% for words and 115% for single key letters. No lighter weights, no uppercase transforms, no positive tracking.

## Layout

A single full-width column with a fluid gutter (`clamp(1rem, 2.8vw, 2.5rem)`) and no max-width container; measure is controlled per text block in `ch` (14ch display, 24ch headline, 54ch lede, 44ch pane text). Sections start `clamp(5rem, 13vh, 9rem)` below the previous one and are separated by space alone, without rules or alternating bands.

Each section follows the same order: a poster chord (two or three keys, left-aligned), the headline, the lede, then the working material. Where a section has two parts they sit in a two-column grid with a `clamp(2rem, 5vw, 5rem)` column gap, text on one side and the instrument on the other, aligned to the bottom edge. Keys in a row are separated by 0.6rem at control scale and by a fluid gap at poster scale.

The header is a quiet sticky row: the logo and wordmark as plain text, section links as muted text, then a GitHub mark, the language code and the palette key, which is the only raised key in the header. The language code opens a small popover listing every language by its own name. It has no bar; the ground fades out beneath it so content scrolls under it. Theme switching lives in the themes section and the palette, not the header. The footer is a four-column grid (brand and tagline, project links, credits with their licenses, language) above a bar with the copyright, the author link and the version; external links open in a new tab and carry a small arrow glyph.

Responsive behaviour: two-column grids collapse to one column at 60rem (hero foot at 52rem); tiled panes stack in source order at 56rem; below 60rem the header keeps only the brand, GitHub mark, language code and palette key, and the footer grid drops to two columns, then one at 30rem. Poster keys scale with the viewport through clamps rather than changing layout. Where hover is unavailable the keyboard hint is replaced by a touch hint.

## Elevation & Depth

Depth is physical, not atmospheric. The ground is flat and there are exactly two raised things: keys, and the command palette (which is built as a large key). A key's height is a solid lip under it, in the key's own colour darkened 46%, plus a soft ambient shadow below the lip. Pressing moves the cap down by the lip height less 2px and shortens the lip by the same amount, so the key bottoms out instead of fading.

Panes and terminal surfaces are not raised. They are translucent fills (ground darkened 22%, 78% opaque, 14px backdrop blur) with a 1px line outline, so the wind streaks pass behind them.

### Shadow Vocabulary
- **Key lip** (`0 calc(var(--depth) - var(--press)) 0 var(--lip)`): the hard bottom edge of every key. `--depth` runs from 0.18em on inline chords and 0.28rem on function keys to 0.5rem by default, 0.8 to 1.1rem on download keys and up to 1.4rem on hero keys.
- **Key ambient** (`0 calc(var(--depth) - var(--press) + 0.6rem) 1.4rem -0.4rem var(--shade)`): the soft contact shadow under the lip. Dropped on inline chord keys, which keep the lip only.
- **Palette** (`inset 0 1px 0` top highlight, `0 0.6rem 0` lip, `0 3rem 5rem -1rem var(--shade)`): the dialog as a key that has risen off the sheet, over a blurred, 72%-ground backdrop.
- **Icon drop** (`drop-shadow(0 1.2rem 1.4rem var(--shade))`): the app icon resting on the closing download key.

### Named Rules
**The Lip Is A Key Rule.** A hard offset shadow means "this presses". It belongs to keys and to nothing else: never to a pane, an image, a text block or a decorative shape.

**The Travel Rule.** Elevation changes only by key travel. Press is 0.07s ease-out; release is 0.5s on the overshoot spring. Nothing lifts on hover; hover lightens the face by 8%.

## Shapes

Everything is a rounded rectangle and the radius scales with the object, the way keycap corners do: 0.4em on an inline chord key, 0.65rem on a function key, 1rem by default, 1.75rem on a download key, up to 2.75rem on a hero key. Flat surfaces sit at 0.9 to 1.1rem. The only small radius is 0.3rem on colour swatches; the only circles are the theme preview dots in the palette.

Borders are 1px outlines in the line colour, inset by 1px, used on translucent panes and on keys whose face equals the ground (theme keys and swatches) so they stay visible. Rules between rows are 1px lines in the same colour. Icons are a single family of 24-unit stroked glyphs (1.9 stroke, round caps and joins, no fill) sized in `em`, drawn for the Mac key symbols and a few actions. Third-party marks (GitHub, Apple, Windows, Linux) are the exception: filled, in the current text colour.

The wind is the one non-rectangular form: two round-capped strokes, 14 to 34px thick, fading from nothing at the tail to 16% ink at the head, the upper one led by a dot, all travelling along -9deg.

## Components

### Keys
One component at every scale; size, radius and lip depth are set per use, behaviour never changes.
- **Shape:** rounded rectangle (1rem default) with a solid lip (0.5rem default) and ambient shadow.
- **Neutral:** key-face fill, ink text. Used for modifiers, navigation and secondary actions.
- **Flooded:** accent, mint, coral, sand, blue or lilac fill with ground-coloured text. Accent marks the acting key of a chord; mint marks download and run.
- **Poster key:** near-square, mono legend top-left, glyph or 115%-width letter bottom-right. Hero keys share the row width at 23rem maximum height; section posters are 5.5 to 10.5rem wide.
- **Function key:** 2.6rem high, 0.875rem semibold label, optional mono F-number in a quieter tone before it.
- **Inline chord:** 1.9em square keys in mono, 0.3em apart, set in running text or beside a control label; lip only.
- **Platform download keys:** one key per system in the hero (macOS, Windows, Linux), stacked, 1.1rem radius, 0.45rem lip; filled platform mark, display-weight name, mono metadata beneath, download glyph at the right. Only the visitor's system is mint (`data-os` on `<html>`, macOS when unknown); the others stay neutral. The install section repeats the Windows and Linux keys, always neutral, under the closing download key.
- **Closing download key:** mint, 2rem radius, 1.1rem lip; display-weight label with a glyph, mono metadata beneath.
- **Hover / Active / Focus:** hover lightens the face 8%; press travels to the lip less 2px; focus is a 2px accent outline offset 4px.
- **Latched / selected:** a toggled key stays down (`aria-pressed`), and a selected option may also flood with accent.
- **Linked press:** every key carries the id of the physical key it represents; a real keypress, or pressing one on-screen key, depresses all of its twins.

### Chips
- **Style:** there is no separate chip. Short command suggestions and tags are small keys (0.55rem radius, 0.25rem lip, mono text); the struck-through list uses small flooded keys (0.8rem radius, 0.4rem lip, bold) with a line through the text.

### Cards / Containers
- **Corner Style:** 0.9 to 1rem.
- **Background:** the translucent pane fill with a 14px backdrop blur.
- **Shadow Strategy:** none; see Elevation & Depth.
- **Border:** 1px line outline, inset. A focused pane takes a 2px outline in its own tone.
- **Internal Padding:** 1rem 1.15rem for panes, 1.25rem 1.4rem for terminal and config surfaces.
- **Panes:** a header row (1.7rem mono tab number on a tone square, title, close button), muted text, then a grid of chord-plus-label rows pinned to the bottom. Panes tile by splitting right or down and animate between layouts over 0.55s.

### Inputs / Fields
- **Style:** the only fields are the prompt line inside the terminal surface and the palette's search field; both are borderless, inherit the surrounding type and use the accent caret.
- **Focus:** the global 2px accent outline, offset 4px.

### Navigation
- **Style:** the quiet row described in Layout. Only the palette key is a key; everything else is text, so the poster keys below keep the page's weight.
- **Mobile:** section and theme keys leave the row; the palette key remains and the palette carries every destination and action.

### Command Palette
A dialog built as one large key (key-face fill, 1.1rem radius, 0.6rem lip, top highlight). It drops in 1.2rem with the spring, over a blurred backdrop. A mono search field sits on top behind a mint prompt mark, with a 1px rule under it. Rows have a 0.6rem radius: a quiet 5.2rem kind column, a semibold label, and the row's chord, version or theme dots at the right. The selected row floods with accent and ground-coloured text.

### Theme Keys
Large keys (1.6rem radius, 0.9rem lip) whose face is that theme's own ground, carrying the theme name in headline type, a line of prompt in mono and a strip of its ANSI swatches. The selected theme stays pressed. Choosing one reveals the new theme as a circle expanding from the pressed key over 850ms.

### Benchmark Bars
Bars are keys: Brisa's bar is mint, competitors use a neutral face mixed 55% toward ink, width animates over 0.8s. Figures are mono, tabular, right-aligned; Brisa's figures take the mint colour.

## Do's and Don'ts

### Do:
- **Do** build every control as a key: face, lip darkened 46%, press travel of the lip less 2px, spring release.
- **Do** take every colour from the theme slots or from a mix of two slots, and check new work in all four themes, Papel included.
- **Do** put ground-coloured text on flooded keys and flood only the acting key of a chord.
- **Do** open a section with its real shortcut as a poster chord, then headline, lede and a working instrument.
- **Do** keep Anybody at 800, width 105% for words and 115% for key letters, with negative tracking between -0.01em and -0.025em.
- **Do** keep all travel on the -9deg wind axis and all press motion vertical.
- **Do** honour reduced motion: the wind holds still, view transitions are skipped, travel is instant.
- **Do** give every on-screen key the id of the physical key it stands for, so real keypresses move it.

### Don't:
- **Don't** put a hard offset shadow on anything that is not a key.
- **Don't** hard-code a hex in a component or name a colour by its Bruma hue when choosing a tone.
- **Don't** raise panes or terminal surfaces with shadows; they are translucent and outlined.
- **Don't** set marketing sentences in DM Mono, or use Anybody below 800.
- **Don't** add a second accent per chord, gradients on key faces, or glows.
- **Don't** introduce a motion that is neither key travel nor wind drift.
- **Don't** show a shortcut, figure or behaviour the app does not have.
