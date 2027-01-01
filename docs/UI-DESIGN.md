# dragon-rs UI design

Our own interface design for dragon-rs, informed by the look of the original MSI Dragon
Center but not a copy of it. MSI's logo, artwork and code are not shipped with this app;
only the colour direction and the idea of a dark dashboard are taken from the reference.

## Palette read from the reference

Sampled from the Dragon Center images on 2026-12-24. The images are MSI trademarks: they are not
in this repository and the app does not use them.

| Colour | Hex | Where |
|---|---|---|
| Deep crimson | `#9E0A1A` | main logo, tiles, splash |
| Red | `#AB0915` | wide logo |
| Bright red | `#C80415` | splash highlight |
| Near black, blue tint | `#0A0B1A` | background of the artwork |
| White | `#FFFFFF` | small badge logo |

The reference is a black and red brand: a very dark background, one strong red, and
white text. We keep that direction and raise the red slightly so it stays readable on a
dark UI.

## Direction

An instrument cluster, not a card grid. Chosen on 2026-12-24 because the first
version looked dated. Two readouts carry the page, a rev counter strip shows the fan speed, and one
graph takes the remaining space. The ideas come from the "HUD" and "streaming chart" entries of
the ui-ux-pro-max skill; its neon colours, glow and purple palette were not used.

- Surfaces differ by tone. Panels have no outline, no gradient and no shadow.
- Red means something: the current page and mode, the CPU line, a switch that is on, the top of
  the rev counter, and at most one main button per panel. Other choices are grey.
- A state is always a word as well as a colour.

## Our palette

| Token | Hex | Use |
|---|---|---|
| `BG` | `#0C0C0D` | window and title bar |
| `PANEL` | `#161618` | panels |
| `WELL` | `#262629` | tracks, unlit segments |
| `RAISED` | `#343438` | secondary buttons |
| `HOVER` | `#424247` | hover, thumb of a choice |
| `LINE` | `#2C2C30` | separators and grid lines |
| `ACCENT` | `#DB142E` | see "Direction" |
| `ACCENT_DEEP` | `#3A1017` | background of the current page and mode |
| `TEXT` | `#F3F2EF` | primary text, lit segments |
| `TEXT_DIM` | `#A3A29F` | labels and secondary text |
| `SERIES_2` | `#D0CEC8` | GPU line in the graph |
| `OK` | `#7FC98F` | "Normal", below 75 C |
| `WARN` | `#F5B03D` | "Hangat", 75 to 89 C |
| `HOT` | `#FF6B4A` | "Panas", 90 C and above |

## Typography

All fonts are read from Windows at run time; the egui default is the fallback.

- Bahnschrift for figures: 76 for a temperature, 34 for a share, 17 for RPM. Its digits have equal
  width, so a changing value does not jump around.
- Segoe UI Semibold for titles (24) and headings (16), Segoe UI Variable for text (14, 12.5).
- Segoe Fluent Icons for all icons, always next to a label.
- Numbers are written the Indonesian way: `3.609 RPM`, `7,9 GB`.

## Window

- Size 1080 x 720, resizable, minimum 860 x 560; the page scrolls when it does not fit.
- The title bar of Windows stays, painted in `BG`, so snapping and resizing work as usual.
- Dark theme only; the design has no light variant.

## Layout

An 88 wide rail on `BG` with five pages, and the battery and connection at its bottom. Problems
appear as a banner on top of every page. Pages have a wide column and a 272 wide one.

1. **Beranda**: CPU and GPU readouts with rev counters, the temperature graph with a line at
   90 C and the values under the pointer, over 5 minutes, 24 hours or 30 days; memory and storage
   at the right; the power mode across the bottom.
2. **Performa**: a tile per power mode, the draggable fan curve and fan speeds.
   Below them the game profile: the chosen games, and a list to add from that is closed at first.
3. **Perangkat**: one list of settings, each with its control at the right.
4. **Alat**: a large memory release panel with a round meter; below it the disk cleanup, which shows
   sizes first and asks before deleting, and the storage.
5. **Info**: hardware list, and technical details that are closed at first; battery health and storage at the right. The health has a figure, a bar
   and a word, so it does not depend on the colour alone, and a chart of its change over the years.

## Motion

`src/ui/motion.rs` holds the helpers. Every movement shows a cause, ends by itself except for the
fans, and stands still when "Animation effects" is off in Windows. Controls take 0.16 s.

- Fan speed: a fan symbol turns beside the rev counter, faster with more RPM. Users took the red end
  of the strip for a temperature, so it also carries the word "Kipas".
- Memory release: the meter falls, the freed part stays green and then shrinks, the number counts up.
- Power mode: a band of light crosses the new choice; on its tile a wave leaves the icon.
- Storage: meters fill up when they come into view. From 85 % the drive says "Hampir penuh", from
  95 % "Penuh"; the meter then pulses three times and rests.
- Disk cleanup: a band of light runs over the bars during the work; bars and totals move to the
  new size.

Readouts draw at most 30 frames per second, because this laptop runs hot. Measured on 2026-12-25 on
the first page: about 7 % of one core, against 35 % when changes were drawn at the full 144 Hz.

## States

- Loading: spinner in the middle, no fake values.
- No service: a card with the reason and a button that installs it.
- Error: the last values are dropped and a red banner shows the message. Never show a
  stale reading.
- Change in flight: the setting buttons are disabled until the read-back finishes.
- Temperature colours follow `OK/WARN/HOT`; the thresholds are the ones already used
  today (74 and 89 C are the last value of each band).

## Icon

`assets/icon.ico` (programs) and `assets/icon.png` (window): a dragon head in `ACCENT` and
`ACCENT_HOVER` on a rounded `BG` square. Generated with Magnific on 2026-12-24 from a text
prompt only; no MSI artwork was used as a reference.

## egui mapping

`src/theme.rs` holds the tokens and fonts, `src/ui/widgets.rs` the painted controls (choice,
switch, fan, rev counter, meters), `src/ui/motion.rs` the movement, `src/ui/graph.rs` the graph and `src/ui/curve.rs` the fan curve.

## Non-goals

- Copying MSI icons, wallpapers or the Dragon Center layout pixel by pixel.
- A light theme, neon glow, or custom shaders.
