# Engineering standards

This is the project's normative definition of done. It is not a style
preference: a change that breaks a **must** here is not ready to land, even if
it looks right in one window.

The standard follows [NSH's Coding Guides](https://github.com/longbridge/nsh/blob/main/skills/nsh/references/coding-guides.md),
[Reactivity](https://nsh.dev/docs/reactivity) and the
[Rust application recipe](https://github.com/longbridge/nsh/blob/main/skills/nsh/references/rust-recipe.md).
Where this document restates those guides, it applies them to Kanso's actual
layers and names the code that owns the rule. The [design system](design-system.md)
owns the visual vocabulary; the [architecture](architecture.md) owns how the app
fits together. This document owns the rules that connect them.

`must` is a gate. `should` is the default; a departure needs a comment next to
the code and an entry in this file.

## 1. Know which parts run once

NSH follows the retained, signal-based model: **a component body runs once, and
only bindings run again.** A value read outside a binding is a snapshot; a
value read in a binding is live.

- A screen body **must not** read a store value and pass the snapshot to a
  child that needs to follow it. Read it in the child's binding, or call the
  store read inside that binding.
- Event listeners **must** use `get_untracked` (or a store `_untracked`
  read) when they only need the value at the moment of the event. They react
  to an event, not to a signal.
- A component's local signal is for transient view state only: a measured
  width, an open popover, a draft. It belongs to the component that renders
  it, not to the app store.
- A store action is okay to call from a listener; a binding must not write a
  signal it also reads.

## 2. The store boundary

`src/state.rs` is the app's store. Its signals are private, because every
caller then goes through an operation that owns its invariants. Purely
transient geometry (the shelf's drag offset, the library's measured width)
stays in the screen that animates it; the store only sees the settled book.

**Required shape**

```rust
pub struct AppState {
    // No pub field. No public Signal, no public Memo, no public ElementRef.
    search: Signal<String>,
    selected: Signal<usize>,
    // ...
}

impl AppState {
    /// Reads are tracked; call them inside a binding.
    pub fn search(&self) -> String {
        self.search.get()
    }

    /// Actions own the invariant, not the caller.
    pub fn set_search(&self, query: String) {
        self.search.set(query);
        self.reset_selection();
    }
}
```

The rules:

- **No public field** in `AppState`; no public signal, memo or ref. Screens
  may not write state directly, and may not import `Signal` to do so.
- **Reads return values, not signal handles.** A method calls `.get()` inside,
  so calling it in a text/style/dynamic binding subscribes that binding. A
  listener uses a named `*_untracked` method, or another action.
- **Actions name an operation, not a field.** `choose_sort`, `set_filter`,
  `set_search`, `select_source` and `dismiss_notice` enforce the extra
  state they need (selection reset, menu close, error clear).
- **One invariant per action.** If two writes must be seen together, keep
  them in one action or wrap them in `batch` when an effect could observe the
  middle.
- **Element refs are UI capabilities, not model state.** A read method may
  return an `ElementRef` so a control can focus or scroll it. It can move the
  view, but cannot change the model.
- **Async work writes through the store.** A background task may capture
  `AppState`; once its result is ready it calls a store action or, when the
  write is private bookkeeping, writes one of the store's own signals.
- **Transient view state stays local.** Example: the library's measured width
  is a local signal; the selected book, filters and open sheet are store
  state because commands, keyboard and async work share them.

Why: this is the NSH recipe's `store.rs` contract ("the state's signal stays
private, pages read and change it through these functions"), and it is the
only way a reader can tell whether an action preserves unrelated invariants.
`ReadSignal` exists in NSH for read-only views; Kanso prefers a read method
because it can also name the domain fact (`library_len`, `progress`) instead of
exposing the shape of the state.

## 3. UI layer and tokens

- `src/screens/` **must not** import `nsh/base` controls. It composes
  `src/ui/`; the shared layer owns the base component, focus, hover, pressed
  and selected behavior.
- `src/ui/` **must not** import `src/screens/` or `src/state/`. It is a
  presentation library, and it must be usable by the developer gallery and by
  a future second screen.
- A new visual need is a `ui` component or variant, not a chain of styles at
  a call site.
- Colors come from `theme.json` through `theme::palette()` (or the app roles
  in `ui/tokens`). A raw `rgb`/`rgba` literal is allowed only in the theme,
  the token definitions, the drawn cover art, and data that depicts another
  theme. The checker enforces the allowlist.
- Shared controls draw their spacing, type, radius, motion and control
  sizes from `ui::tokens`. A component may keep one private optical size in
  its own file when that size is not reused; a screen may keep its own
  composition metrics. Content geometry follows section 4 instead of being
  forced into a UI scale.
- A modal is a base `Dialog`; a menu is a base `Menu`; a selection is a
  `ToggleGroup` or `RadioGroup`. Do not re-create focus, Escape, typeahead or
  a focus trap in a hand-positioned view.

## 4. Geometry: what a point value may be

Every point value must belong to one of the classes below. If it does not,
add it to the owning module as a named constant **and** document it here
before using it.

| Class | Rule | Source of truth |
| --- | --- | --- |
| Shared UI relationships | Reusable control and panel geometry uses `space`, `type_size`, `radius`, `motion`, `size`. A screen never restyles a shared control. | `src/ui/tokens.rs` |
| Screen composition | A screen's own rail, gutters, grid tracks and panel heights stay in that screen's `Layout` or a named local constant; they are not promoted to a global token merely because they are numbers. | `screens/*.rs` |
| The book object | A cover is 2:3. Width is responsive; height is always `cover_height(width)`. No second height literal. | `src/widgets/cover.rs` |
| The shelf scene | Compose the standing volumes in one design space; multiply the whole scene by one `scale`, and move it with one animated offset. Never replace a scene dimension with a UI token, and never rebuild the stage for a settled selection. | `SHELF`, `ShelfMetrics` in `src/widgets/shelf.rs` |
| The appearance preview | A UI component: sample-page height `size::PREVIEW`, spacing/radius tokens, and fixed sample colors because it depicts the other themes. | `src/ui/preview.rs` |
| The window | The minimum and default size are a platform/product contract in the manifest, not a Rust token. | `nsh.json` |
| Physical boundaries | A hairline, the native title-bar inset, a bitmap's pixels. | The owning component; comment why. |

### Covers

A printed book is 2:3. That ratio is an attribute of the object, not a
spacing step: changing it would make the book a different object, not a
tighter layout. Therefore:

- `cover_height(width)` is the only way to get a cover's height;
- hero, index and detail covers all use it;
- width may change at a breakpoint, but height never does.

The widths themselves are layout decisions in `screens/library.rs` and are
bounded so the hero never crowds out the copy. Centralizing the ratio removed
the old detail sheet's 112 × 160 exception (it was not 2:3).

### The shelf illustration

The shelf is a drawing of an index, not a responsive layout. The volumes are
composed in one design space (`SHELF`) and scaled uniformly to the stage, so
the projection, the bank's spacing and the pulled-out volume keep their
proportions at every window size. The stage is a viewport onto that scene: one
unbounded logical offset moves all volumes, the pool repeats the catalogue, and
the visible offset wraps once per catalogue cycle. The settled index is the
only fact the store receives. A `space` token would describe a control gap;
using one here would let a spacing edit deform the drawing. The design-space
dimensions, the pool wrap, the extraction window, the rail and the lane-to-book
mapping are tested as pure functions.

The volume is an architectural paper object, not an outlined card. Resting spines stay
pure solid milk paper; as a volume pulls to the centre its spine smoothly transitions to
high-contrast ink. Only the centred volume, its immediate neighbours and any hovered
volume mount cover artwork; distant queue volumes remain clean milk paper so narrow gaps
never leak half-clipped glyphs. Each volume draws its own isometric floor shadow
synchronized with the rail, books currently being read carry a solid sage dot at the
foot of the spine, and multi-book libraries loop infinitely with soft paper-veil edge
fades so the centred volume is always symmetrically flanked.

### The appearance preview

The preview is a miniature of the app, so it is a UI component. Its outer
sample page is a size token; its internal spacing and radii are the normal
scales. Its colors are deliberately fixed samples, because a preview of Light
must look light while the app is dark. Those samples are data, not the current
theme's semantic colors.

### The window minimum

`nsh.json` is what the platform reads before any Rust runs. It is the only
source of truth for 760 × 560; duplicating it as a Rust constant would create
a second value that can drift. The compact layout is tested at exactly that
minimum (both width and height), so a layout change that stops fitting fails
in CI rather than only on a small screen.

## 5. Accessibility and input

- Every ordinary control is a base `Button`, `Toggle`, `Radio`, `Menu` or
  `Dialog` through `src/ui`.
- Icon-only controls have an accessibility label; headings use
  `AccessibilityRole::Header`; choices expose selected/pressed/checked.
- A dialog traps focus, handles Escape and returns focus to its trigger. A
  menu closes with Escape and returns focus. These are base behaviors; do not
  re-implement them.
- Keyboard and pointer are both first-class. Check Tab, Shift-Tab, Return,
  Space, Escape and arrow keys for every changed surface.
- Motion is explanatory and shortens or disappears under reduce motion.
- Check light and dark, and 760 (compact), 1280 (tight) and 1440 (full)
  windows for any screen-level change.

## 6. Gates

Run from `kanso/`:

```sh
./scripts/check.sh
```

It runs formatting, the boundary checker, Clippy with warnings denied, and
the app's tests; when `nsh` is installed it also runs `nsh check` and
`nsh test`. CI runs the same formatting and boundary checks on every push and
PR, plus the crate and native-app tests it can run without a desktop session.

The boundary checker enforces the mechanical rules:

- private `AppState` fields and no public signal return (across `src/state.rs` and `src/state/*.rs`);
- no base controls in screens;
- no screen/state imports in `ui`;
- no raw colors outside the documented allowlist;
- the declared window minimum still exists in `nsh.json`;
- every `.rs` file in `src/` and `crates/` stays at or under **1,500 lines** — split growing domains into focused submodules (`foo.rs` + `foo/*.rs`) and move unit tests into dedicated `tests.rs` files (`#[cfg(test)] mod tests;`).

A change is not done until the gate passes and the relevant states above have
been checked by hand. A screenshot is evidence of one state, not of focus,
selection or the other appearance.

## 7. Change checklist

- [ ] Does the state belong in the store, or only in this component?
- [ ] Is every read inside a binding, and every listener untracked?
- [ ] Is the write a named action that owns its invariant?
- [ ] Does the UI use a shared `ui` component, or did a page grow a new
      control?
- [ ] Is every point value in one of the geometry classes?
- [ ] Are focus, keyboard, selected/checked state and motion correct?
- [ ] Did the change run at 760, 1280 and 1440, in both appearances?
- [ ] Did the docs move with the code (design system, architecture, this file)?
