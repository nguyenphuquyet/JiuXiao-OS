# Control Center comparison

![Control Center: reference panel left, current software preview right](../comparisons/control-center-light.png)

## What matches structurally

- Rounded panel anchored at the top-right above the taskbar, drawn over a
  dimmed full-screen scrim (the preview scrim is lighter than the launcher's).
- Header with title at top-left and a dismiss affordance at top-right.
- **2×2 compact quick tiles** with icon and label, active tile filled with the
  accent blue and white content, inactive tiles pale.
- A media slot with an explicit unavailable state; there is no fake play
  button or media artwork.

## Remaining differences

- **No media controls:** reference has album art, title/artist, and
  previous/play-pause/next. Harmony Desktop has no media service; the tile
  says “Media — Not available”.
- **No brightness/volume sliders:** these require real system services. The
  preview has no sliders; a card lists the disconnected services instead.
- **No rows of circular toggles:** reference has 10 circular quick toggles
  (location, camera, cast, eye comfort, etc.). The preview exposes only the
  three real persisted settings (dark mode, DND, taskbar edge) plus the
  unavailable media slot.
- **Header edit glyph vs. close:** the preview uses a functional close button;
  no edit mode exists yet.
- **Panel proportions:** reference panel is roughly a quarter of the visible
  screen width and over half its height on a 16:10-ish screen; the preview
  panel is 384 px wide and 438 px tall at 1440×900. Shape and placement are
  similar; exact proportions differ.
- **Material:** reference panel is translucent light grey with a softer
  overlapping card look; the preview is an opaque near-white surface (dark
  variant near-black) with a drawn shadow and a 1 px border. There is no
  backdrop blur.
- **Typography and colour values:** Inter vs. proprietary face; sampled
  reference colours are approximate due to JPEG/photo conditions.

## Verification status

The preview is an offline render with `snapshot.quick.open = true` and
`dnd = true` on a light palette. Host tests assert that only real actions are
exposed (`quick_settings_exposes_only_real_actions`). The tiles only toggle
persisted config flags; actual config persistence is tested in `harmony-core`
and covered by the compositor's shell-action code in type-check only.
