# Kanso's design system

This is the standard every screen and component follows. Kanso follows Apple HIG
and macOS 26 Liquid Glass styling across macOS, Windows and Linux: crisp
monochrome system surfaces, pure Apple `systemBlue` (`#007AFF` / `#0A84FF`)
accents, translucent vibrancy chrome, and a warm eye-friendly paper tint
(`#FAF9F5` light / `#1C1C1E` dark) reserved exclusively for the novel reader's
prose sheet.

## Targets

Kanso is a desktop reader for macOS, Windows and Linux. Pointer and keyboard
are both first-class; there is no touch-only path. The window is resizable from
760 × 560, and the layout has three deliberate shapes: compact, tight and full.

## Tokens

Color roles live in `theme.json` and are resolved by `palette()` in
`src/theme.rs`; no screen defines a color. App-only roles are also in
`theme.json`: `sidebar`, `selection`, `faint`, `quiet`, `line-strong`,
`reading-paper`, `shelf`, `shelf-mid`, `shelf-edge`.

The spacing, type, radius, motion, spring and control-size scales live in
`src/ui/tokens.rs`:

| Scale | Steps |
| --- | --- |
| Space | 4, 8, 12, 16, 24 |
| Type | 9 (micro), 11 (caption), 12 (label), 13 (body), 13.5 (control), 14 (subhead), 16 (section), 18 (title), 22 (headline), 28 (display) |
| Radius | 5 (small), 8 (control), 12 (card), 16 (dialog), 999 (full capsule) |
| Motion | 120 ms (fast), 220 ms (base); springs `snappy` (520 / 0.75) & `smooth` (340 / 0.84) |
| Control | 28 (control), 30 (row) |
| Preview | 58 (appearance miniature window) |

Shared-control geometry comes from a scale. A screen's own rail, gutters and
grid tracks stay in its `Layout`; content geometry follows the classes in
[engineering standards](engineering-standards.md#4-geometry-what-a-point-value-may-be):
the book's 2:3 cover, the shelf's single design board, the appearance
preview's component geometry, and the window minimum in `nsh.json`. Those are
not spacing steps; do not turn them into tokens or copy a second literal.

## Component layer

`src/ui/` sits on `nsh/base`, never the other way around:

- `surface`: the four cross-platform Apple material layers (`chrome` sidebar
  vibrancy, `overlay` reading-safe frosted panels, `modal` thick sheets with
  specular rim, and `glass_pill` decorative Liquid Glass capsules) plus `0.5 px`
  Retina hairlines (`hairline_h`, `hairline_v`). Text-bearing reading sheets
  never use glass refraction.
- `button`: `Button` variants primary (`systemBlue` capsule), secondary (soft
  fill capsule), ghost, icon and chip; rail rows and rich-content cards also
  use the base button for focus and activation.
- `menu`: the shared `Menu` frosted panel, trigger and checkable row.
- `dialog`: the modal layer and Apple vibrancy sheet, built on base `Dialog`.
- `segmented`: the shared `ToggleGroup` (`NSSegmentedControl` track and crisp
  active thumb).
- `radio`: `RadioGroup` System Settings cards and InsetGrouped rows for
  appearance/language choices.
- `icon`: the single SVG icon set.
- `preview`: the appearance picker's miniature Apple window.
- `titlebar`: the hidden native title bar's inset and drag strip.

Screens import these; they do not import `nsh/base` controls directly. A new
visual need is added to `ui` as a variant or size, not styled at a call site.

## Rules

- Every control is a button, toggle, radio, menu item or another behavior
  component from `src/ui`; a pressable view is not a button.
- All controls have hover, press, focus-visible, disabled (where meaningful)
  and selected/pressed/checked state. Focus uses the shared ring.
- Icon-only controls have accessibility labels; headings use
  `AccessibilityRole::Header`; selected choices expose selected/pressed/checked.
- A dialog uses base `Dialog`: it traps focus, returns it to the trigger and
  handles Escape. A modal is never a hand-positioned view.
- A menu uses base `Menu`, with the shared panel and row geometry. It is not a
  `MenuButton` (which opens at the pointer) and not a hand-built popover.
- The desktop window hides the system title bar. The sidebar and page colors
  reach the top edge; content is inset by `titleBar()`; a transparent drag strip
  lets the window move.
- Localized text uses the platform UI face. The mono face is reserved for codes,
  counters, shortcuts and aligned numerals. Latin tracking is never applied to
  CJK; translated section labels are sentence case, not uppercased.
- Motion explains a change; it is skipped or shortened under reduce motion.
- Light and dark, compact and full, keyboard and pointer are all checked.

## Motion inventory: archive shelf

The NSH design guide requires a motion inventory before a screen's code and a
check of each line in the running app. This is the shelf's.

| Change | Motion | Tool |
| --- | --- | --- |
| Stage mounts | Volumes glide gently forward along the isometric depth axis over 560 ms; skipped under reduce motion. | `AnimatedValue::timing` |
| Pointer enters a resting volume | The volume peeks 14 pt forward and 6 pt up along the depth axis on a snappy Apple spring, revealing its cover plate and a quiet spine sheen; clears immediately on leave, select or drag. | Local `AnimatedValue::spring`, `spring::snappy()` (`520 / 0.75`) |
| Volume pressed | Content dims to 0.94 on the base button; no scale, because the volume is a placed object. | Base `Button` active state |
| Shelf dragged | The bank follows the pointer 1:1 in the same frame, with no easing. | Native `pan_values` |
| Drag released | The nearest volume is projected from the release velocity and the bank springs to it; the speed carries into the spring. | `AnimatedValue::spring`, `spring::smooth()` (`340 / 0.84`) |
| Trackpad or wheel glide | Continuous pixel-coupled scroll along the bank; 120 ms after wheel input stops, the bank springs to the nearest volume. Arrow keys step one volume with the same spring. | Continuous offset + `AnimatedValue::spring` / `set` |
| Selection crosses a detent | Every volume's extraction weight is continuous over ±1.48 pitches: the centred volume pulls forward, lifts gently (`0.34×` height), transitions its spine to ink contrast and casts a diagonal shadow onto its right neighbour on the UI thread. | `interpolate` + `interpolate_colors` on the UI thread |
| Selected volume changes | The note below fades up over 220 ms; the bank itself is not rebuilt. | `motion().entering(FadeInUp)` |
| Centred volume opened | The book detail sheet fades in over a scrim, while the cover unfolds smoothly from its isometric plane (`skew_y`, `scale_x`) onto the flat sheet cover over 340 ms; the sheet's own cover stays hidden until it lands. | `haptic(Haptic::Impact(Soft))`, `widgets::hero`, `bind_transform` |
| Detail sheet closes | The scrim and card fade out over 170 ms; the flight is cleared at once, so no cover survives the sheet. | `dialog::modal`, `DetailPhase::Closing` |
| Reduce motion | Drag still tracks the pointer; mount assembly is skipped, hover peek snaps without travel, and every release and selection change jumps to the detent. | `reduce_motion()`, native motion policy |
| Ambient / idle | None. Nothing pulses or loops while the bank is at rest. | — |

The shelf has no haptic hardware on macOS, Windows or Linux. The calls are
kept in the interaction so the same component is correct on a future mobile
target; the desktop experience is visual and silent by design.

## Review

The UI layer is the review surface: every component and its states should be
shown together at the current theme before a screen uses a new variant. The
app also has a developer gallery (`⌘⇧D`) that renders the shared buttons,
segments, radios and type at the current theme.
