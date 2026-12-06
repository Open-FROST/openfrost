# ofw-mac

This page covers the macOS platform layer in `wallet/crates/ofw-mac`. The crate hosts an `ofw-ui`
application inside a native AppKit window. It depends only on `ofw-ui` and links AppKit, Foundation
and CoreGraphics through handwritten FFI. Along with `ofw-os`, `ofw-mac` is one of the two wallet
crates that may use `unsafe` code.

Pure translation code compiles on every target, so Linux builds stay green and tests verify
translation without a window. AppKit and CoreGraphics modules compile only on macOS. Every
Objective-C callback catches Rust panics with `std::panic::catch_unwind`, so no panic crosses the
FFI boundary.

## Runtime

- `objc.rs` declares the Objective-C runtime functions `objc_getClass`, `sel_registerName`,
  `objc_msgSend`, `objc_msgSendSuper`, `objc_allocateClassPair`, `class_addMethod`,
  `objc_getProtocol`, `class_addProtocol`, `objc_registerClassPair`, `objc_autoreleasePoolPush` and
  `objc_autoreleasePoolPop`.
- `objc_msg.rs` casts `objc_msgSend` to exact non-variadic function pointer shapes for every call.
  On `x86_64`, `NSRect` calls use `objc_msgSend_stret`.
- Every `unsafe` block carries a `// SAFETY:` comment, and the crate denies `unsafe_op_in_unsafe_fn`
  and undocumented unsafe blocks.
- `OwnedObj` pairs retained allocations with `release` on drop, and `AutoreleasePool` balances
  temporary Objective-C pools.

## Window

- `app.rs` starts `NSApplication` on the main thread with regular activation policy, sets
  `OFWAppDelegate` and enters `run`.
- Main-thread `AppState` lives in a `RefCell`. Callbacks drop every borrow before calling AppKit,
  so nested callbacks never alias.
- `window.rs` builds a resizable `NSWindow` with `setContentMinSize:` matching `min_size` and
  registers `OFWWindowDelegate`.
- Window resize and `windowDidChangeBackingProperties:` calls update `App::resize` with the logical
  view size and active `backingScaleFactor`.
- `windowDidBecomeKey:` and `windowDidResignKey:` deliver `Event::FocusWindow`. Losing key focus
  also clears any active IME composition.

## Drawing

- `view.rs` registers `OFWView` as an `NSView` subclass whose `isFlipped` and
  `acceptsFirstResponder` methods return `YES`.
- `drawRect:` calls `App::render`, snapshots the pixel buffer into a detached `PixelFrame` and
  drains pending accessibility events through `drain_a11y_destroyed`.
- `cg.rs` hands that buffer to `CGDataProviderCreateWithData` with a release callback, creates an
  sRGB `CGImage` and calls `CGContextDrawImage`.
- `Canvas` packs premultiplied `0xAARRGGBB` pixels, matching `kCGImageAlphaPremultipliedFirst`
  combined with host 32-bit byte order.
- A local vertical flip cancels `OFWView`'s flipped transform so canvas row zero draws at the top
  edge.

## Input

- `events.rs` and `keycodes.rs` hold pure safe translation functions for virtual key codes,
  modifier masks, mouse buttons, click counts, scroll deltas and coordinates.
- Special and function keys map by macOS virtual key code, so `kVK_Tab` (`48`) with Shift produces
  `Key::Tab` even when AppKit sends a backtab character.
- Character keys read `charactersIgnoringModifiers` first to follow non-ANSI keyboard layouts, then
  fall back to the ANSI key table.
- AppKit view points remain in logical points on Retina displays, so `OFWView` passes flipped
  logical coordinates directly to `ofw-ui`.
- Notched mouse wheel scroll ticks scale by 24 logical points per line, while precise trackpad
  deltas pass unchanged.
- `view_input.rs` wires mouse press, release, move, drag and scroll callbacks on `OFWView`, backed
  by an `NSTrackingArea`.

## Text

- `text_input.rs` holds the platform-free `ImeState` machine and UTF-16 range converters.
- `text_input_mac.rs` attaches the `NSTextInputClient` protocol and all required methods to
  `OFWView`.
- `keyDown:` calls `interpretKeyEvents:` with no state borrow held.
- Active IME preedit updates emit `Event::ImePreedit` and suppress raw `Event::Key` events until
  the user commits or cancels.
- Committing composed text emits `Event::ImeCommit`, while plain typing emits `Event::Key` followed
  by `Event::Text`.
- `selectedRange`, `markedRange`, `attributedSubstringForProposedRange:actualRange:` and
  `firstRectForCharacterRange:actualRange:` query `App::a11y_snapshot` and convert scalar offsets
  to UTF-16.
- Secure text fields omit `text` from snapshots in `ofw-ui`, so IME queries never read password
  characters.

## Menus

- `menu.rs` builds the default macOS `MenuSpec` with App, File, Edit, View, Window and Help menus.
- The default shortcuts bind `⌘Q`, `⌘W`, `⌘C`, `⌘V`, `⌘,` and standard window actions.
- `translate_menu_spec` maps items, check items, radio items, separators and nested submenus into
  pure `MacMenuItem` records.
- `menu_mac.rs` builds native `NSMenu` objects with `autoenablesItems` disabled so `MenuSpec`
  enabled flags take effect.
- Standard macOS actions target `NSApp` or the responder chain, while Edit and context items route
  through `OFWMenuTarget`.
- `AppEffect::ShowMenu` opens a native context menu at the requested view point through
  `popUpMenuPositioningItem:atLocation:inView:`.

## Clipboard

- `clipboard.rs` reads and writes plain UTF-8 strings through `NSPasteboard.generalPasteboard` with
  `NSPasteboardTypeString`.
- `AppEffect::Clipboard` writes the string to the general pasteboard, and the Edit Paste menu item
  reads text into `Event::Text`.

## Example

- `examples/window.rs` shows a `Row` of coloured palette boxes and one focusable input box through
  `ofw_mac::run`.
- The ignored `opens_a_window` test in `tests/translate.rs` launches that example for two seconds
  during manual checks.

## Tests

- `tests/translate.rs` verifies key codes, modifier masks, flipped and unflipped coordinates at 2x,
  scroll scaling, cursors, default menus and `MenuSpec` translation.
- `tests/ime.rs` verifies Pinyin preedit and commit flows, composition cancellation, UTF-16 surrogate
  boundaries, secure field hiding and accessibility event draining.
- `objc.rs` unit tests verify `NSString` UTF-8 round-trips, class registration, `NSTextInputClient`
  protocol lookup and panic catching on macOS.
- `cg.rs` unit tests blit a `Canvas` into an offscreen flipped `CGBitmapContext` and confirm exact
  sRGB channels and top-down pixel order.
