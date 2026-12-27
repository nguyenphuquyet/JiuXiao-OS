# Taskbar comparison

![Dark taskbar: reference above, current software preview below](../comparisons/taskbar-dark.png)

![Light taskbar: reference above, current software preview below](../comparisons/taskbar-light.png)

## What matches structurally

- Full-width bar at the bottom of the frame.
- Left cluster with a circular launcher button, hairline divider, and an
  unfilled search glyph/label (no search pill).
- Centre group of app icons with running/active indicators and **no large
  accent tile** behind the active app.
- Right cluster with a divider, stacked time/date, a DND bell, and a Control
  Center/sliders button. The bell is driven by the real `dnd` state.
- Light/dark variants differ in tint and glyph colour.

## Remaining differences

- **Icon art:** the preview uses letter monograms because the sample data has
  no matching installed icons; references use colourful app artwork. This is
  the largest visual difference.
- **Status services:** the reference shows chevron, input indicator, keyboard,
  Wi-Fi, battery, and an assistant orb. Harmony Desktop has no network, audio,
  battery, keyboard, or assistant service, so those indicators are
  **deliberately absent** rather than faked.
- **Grouping:** the preview shows one divider after six pinned apps plus one
  running-only app; the reference has larger grouped sets (11 + 3) and more
  icons. Group sizes depend on the live catalog.
- **Blur/material:** the reference bar looks frosted over the wallpaper. The
  preview is a translucent solid tint composited over a generated wallpaper;
  there is no backdrop blur.
- **Typography:** Inter instead of the proprietary reference face; size and
  tracking differ.
- **Wallpaper:** generated gradient instead of the reference's Earth-like
  photograph.
- **Scale:** the reference is 3120 px wide (likely high-DPI); the preview is
  1440 px wide at 1×. Absolute proportions are only approximately comparable.

## Verification status

The previews come from `harmony-ui` tests/sample data. The taskbar is rendered
into the compositor as a memory buffer in code, but it has never been shown in
a Linux compositor. Hit regions are covered by host tests
(`taskbar_has_search_apps_and_status_hit_regions`,
`taskbar_overflow_never_draws_past_available_space`).
