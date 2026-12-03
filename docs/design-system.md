# Sukima's design system

This is the standard every screen and component follows. It is intentionally
small: paper, ink, one sage accent, a serif display face and a quiet UI scale.

## Targets

Sukima is a desktop reader for macOS, Windows and Linux. Pointer and keyboard
are both first-class; there is no touch-only path. The window is resizable from
760 × 560, and the layout has three deliberate shapes: compact, tight and full.

## Tokens

Color roles live in `theme.json` and are resolved by `theme()` in
`src/theme.rs`; no screen defines a color. App-only roles are also in
`theme.json`: `sidebar`, `selection`, `faint`, `quiet`, `line-strong`, `shelf`,
`shelf-mid`, `shelf-edge`.

The spacing, type, radius, motion and control-size scales live in
`src/ui/tokens.rs`:

| Scale | Steps |
| --- | --- |
| Space | 2, 4, 8, 12, 16, 24, 32, 48 |
| Type | 8.5 (codes), 10 (caption), 11 (label), 12 (body), 13 (control), 14, 16, 17, 21, 34 |
| Radius | 2 (small), 6 (control), 10 (card), 16 (dialog), full |
| Motion | 120, 180, 240 ms |
| Control | 30 (control), 32 (row) |
| Preview | 54 (appearance sample page) |

Shared-control geometry comes from a scale. A screen's own rail, gutters and
grid tracks stay in its `Layout`; content geometry follows the classes in
[engineering standards](engineering-standards.md#4-geometry-what-a-point-value-may-be):
the book's 2:3 cover, the shelf's single design board, the appearance
preview's component geometry, and the window minimum in `nsh.json`. Those are
not spacing steps; do not turn them into tokens or copy a second literal.

## Component layer

`src/ui/` sits on `nsh/base`, never the other way around:

- `button`: `Button` variants primary, secondary, ghost, icon and chip; rail
  rows and rich-content cards also use the base button for focus and activation.
- `menu`: the shared `Menu` panel, trigger and checkable row.
- `dialog`: the modal layer and paper card, built on base `Dialog`.
- `segmented`: the shared `ToggleGroup` outline and segment.
- `radio`: `RadioGroup` cards and rows for appearance/language choices.
- `icon`: the single SVG icon set.
- `preview`: the appearance picker's miniature page.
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

## Review

The UI layer is the review surface: every component and its states should be
shown together at the current theme before a screen uses a new variant. The
app also has a developer gallery (`⌘⇧D`) that renders the shared buttons,
segments, radios and type at the current theme.
