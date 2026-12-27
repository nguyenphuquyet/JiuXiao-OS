# Launcher comparison

![Launcher: reference above, current software preview below](../comparisons/launcher-dark.png)

## What matches structurally

- Full-screen dark scrim over the current wallpaper, with the taskbar still
  drawn above it.
- Wide, centred, fully rounded dark search field near the top with a
  magnifier and placeholder text.
- **8 columns × 5 rows** grid configuration with icon above label.
- Selection card, side chevrons, and page dots are implemented and appear
  **when the results need them** (the preview's sample data has 12 apps, 2
  rows; arrows/dots therefore are not shown).
- Running-app indicator dot under the icon.

## Remaining differences

- **Background treatment:** reference looks like a blurred, dimmed wallpaper.
  The preview is a translucent dark gradient scrim with an accent radial tint;
  no blur exists in the compositor yet.
- **Grid fill:** reference has 40 icons (5 full rows). The sample used for the
  preview has 12; the empty lower rows are not filled with invented apps.
- **Icon art and labels:** reference uses full-colour app icons and one-line
  CJK labels; the preview uses monogram tiles and English sample names.
- **Page controls:** the reference always shows arrows and dots because it has
  multiple pages; the preview only draws them for real multi-page results.
  This is a behavioural difference by design.
- **Search field geometry:** the preview is ~640 px max width at 1440 px; the
  reference is roughly a quarter of the frame width. Heights/radii are close
  in feel but not identical.
- **Taskbar scale:** the reference launcher's taskbar occupies a slightly
  larger share of its frame than the 56 px preview bar at 1440×900.
- **Fonts, colors:** Inter and the current palette vs. the proprietary face
  and reference palette; exact colours are unmeasured.

## Verification status

The preview is an offline render with `ShellSnapshot::sample(true)` and
`launcher.open = true`. Launcher hit regions, pagination, and empty-state
rendering are covered by host tests. The compositor keyboard filter for the
launcher (typing, arrows, Enter, Escape, PageUp/PageDown) is type-checked only
and has not been exercised.
