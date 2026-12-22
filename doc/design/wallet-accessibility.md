# Wallet accessibility

This note gives the accessibility design for OpenFROST Wallet ([wallet.md](wallet.md)). Version 1.0
requires accessibility, and phase 1 of the toolkit builds from the tree schema in section 2.

## 1. Requirements

**Scope.** OpenFROST Wallet uses WCAG 2.2 AA as its desktop acceptance baseline. A CSS pixel maps to
one logical toolkit point at 100 percent display scale. The baseline covers every shipping flow on
macOS and Linux, including key generation, receive, coin control, PSBT transfer, signing and
broadcast.

Accessibility is part of the acceptance criteria for every feature. The implementation uses
handwritten OS FFI and the toolkit's own D-Bus code. It uses no GUI crate and no accessibility crate.

**Keyboard.** A user can reach every command with the keyboard alone. This covers menus, context
actions, column sorting and resizing, coin selection, QR frame changes, file transfer and signer
selection.

- No command requires drag, hover, right-click, a timed gesture or pointer precision. Every drag
  operation has button and menu alternatives.
- Tab and Shift+Tab move between controls in reading order. Arrow keys move within the rail, the
  menus, the tables and the signer picker.
- Enter activates buttons, and Space toggles check boxes. A standard platform convention takes
  precedence where it differs from these keys.
- F6 and Shift+F6 cycle among the rail, the header, the content and the status bar.
  Platform-standard menu shortcuts invoke the same wallet commands.
- A signer dialog keeps focus inside the dialog while the dialog is open. Escape cancels only the
  active dialog. The wallet app returns focus to the invoking control after a dialog closes.
- Scroll behaviour keeps the focused control or the active table cell fully visible. Sticky headers
  and status bars never cover the focus indicator.
- Each table header exposes sort commands through buttons. Arrow-key commands and a numeric width
  dialog resize columns.
- Tables support Home, End, Page Up, Page Down and platform-standard selection commands.
  Virtualization never changes the logical keyboard order.
- QR import and export have file and clipboard alternatives. Animated QR sequences have Previous
  frame and Following frame buttons.

The default focus indicator has a 2 logical px navy outer ring and a 1 px white separation ring. The
navy rail uses a 2 px glacier ring with navy separation. These combinations give a contrast of at
least 8.42:1 against their adjacent backgrounds. The ring surrounds the whole control and stays
visible at 200 percent text scale.

Each interactive target measures at least 24 by 24 logical px. The default target size is 32 by 32
px. A change in wallet state from a signer, backend or Nostr event never moves focus.

### Contrast

Normal text requires 4.5:1. Large text, meaningful graphics, state boundaries and focus indicators
require 3:1. Essential wallet text meets 4.5:1 even where the text qualifies as large.

The light theme fixes muted green at `#2F6B4F` and amber at `#8A5200`. Any colour replacement
requires a new calculation and a reviewed test update.

For each sRGB channel, `c = channel / 255`. The linear channel is `c / 12.92` when `c <= 0.04045`,
and `((c + 0.055) / 1.055) ^ 2.4` otherwise. Relative luminance is `L = 0.2126 R + 0.7152 G + 0.0722
B`. Contrast is `(Llight + 0.05) / (Ldark + 0.05)`.

| Colour | Relative luminance |
| --- | ---: |
| White `#FFFFFF` | 1.000000 |
| Navy `#102F3B` | 0.024590 |
| Glacier `#8DD4DA` | 0.578116 |
| Muted green `#2F6B4F` | 0.116842 |
| Amber `#8A5200` | 0.114379 |

| Colour pair | Ratio | Rule |
| --- | ---: | --- |
| Navy on white, or white on navy | 14.08:1 | The pair passes every text and graphics requirement. |
| Navy on glacier, or glacier on navy | 8.42:1 | The pair passes for selected text, rail focus and progress. |
| White on glacier, or glacier on white | 1.67:1 | The pair fails text and meaningful graphics. Glacier on white needs a navy boundary, and glacier fills always use navy text. |
| Green on white, or white on green | 6.29:1 | The pair passes normal text and graphics. The standard theme uses green symbols on white. |
| Amber on white, or white on amber | 6.39:1 | The pair passes normal text and graphics. The standard theme uses amber symbols on white. |
| Navy on green, or green on navy | 2.24:1 | The pair fails normal text, large text and graphics. Green fills cannot sit behind navy ink, and green dots cannot sit directly on the navy rail. |
| Navy on amber, or amber on navy | 2.20:1 | The pair fails normal text, large text and graphics. Amber indicators on navy need a white backing. |
| Glacier on green, or green on glacier | 3.76:1 | The pair passes graphics and large text but fails normal text. Selected rows use navy status text. |
| Glacier on amber, or amber on glacier | 3.82:1 | The pair passes graphics and large text but fails normal text. Selected rows use navy status text. |
| Green on amber, or amber on green | 1.01:1 | The pair fails every meaningful use. State words and shapes must distinguish green and amber indicators. |

A glacier selection fill on white has a 2 px navy border, a navy check mark and an exposed selected
state. A glacier progress bar sits on a navy track and includes numeric text such as `2 of 3
signature responses`. White text never appears on glacier.

### States

Every coloured state has a word and a distinct shape in addition to its colour. Status text stays in
the accessibility tree after any live announcement expires.

- The Signed state uses a green check and the word `Signed`.
- The Waiting state uses an amber clock and the word `Waiting`.
- The Show QR state uses a QR symbol and a button named for the signer.
- The Plug in state uses a USB symbol and an explicit connection instruction.
- The Asked over Nostr state uses a message symbol, the complete state wording and the request age.
- Offline status uses a hollow circle and the word `Offline`.
- Confirmed chain state uses a green check, the word `Confirmed` and a confirmation count.
- Errors use navy text on white, an amber triangle and a specific recovery message.
- Disabled controls keep full-opacity navy labels, use a dashed boundary and expose the disabled
  state.

Status dots in the white status bar meet the green and amber contrast ratios. No green or amber
status dot appears directly on the navy rail without a white backing.

### Text

The wallet scales its bundled font with the desktop reading size where available. It lays text
out again after a size change so glyphs stay sharp and controls have room to grow.

- On macOS, [Text Size](https://support.apple.com/en-lk/guide/mac-help/mchld786f2cd/mac)
  applies to the desktop, sidebars and listed apps. AppKit documents
  [font styles](https://developer.apple.com/documentation/appkit/nsfont) and
  [workspace display preferences](https://developer.apple.com/documentation/appkit/nsworkspace).
  Neither provides a public reading scale for the wallet's custom renderer. View offers Bigger
  (⌘+ or ⌘=), Smaller (⌘−) and Actual Size (⌘0). The first two change the size by ten percentage points
  from 100% through 200%. Actual Size restores 100%. The caller saves the factor for next launch.
- On Linux, the toolkit reads the XSETTINGS `Gtk/FontName` size and the X resource `Xft/DPI`. The
  toolkit watches both values for changes and keeps text scale separate from window HiDPI scale.
- A wallet text-size setting provides a fallback where the desktop publishes no usable value. The
  setting never overrides an available OS preference.
- The supported range includes at least 100 through 200 percent. The wallet app accepts larger OS
  values where layout permits.
- At 200 percent, controls remain available, labels wrap, dialogs scroll and focused content stays
  visible. Data tables may scroll horizontally, while ordinary content reflows.
- The transaction diagram switches to its linear details view where the horizontal space is too
  small.
- Text-size changes preserve the wallet selection, the table position, the caret and the focused
  control.

### Motion

On macOS, the wallet app reads `NSWorkspace.accessibilityDisplayShouldReduceMotion` for reduced
motion. It observes `NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification` through the
workspace notification center. On Linux, the wallet app follows `Gtk/EnableAnimations` where the
desktop publishes the setting. Under GNOME, it reads `org.gnome.desktop.interface
enable-animations` through the existing D-Bus client. An explicit wallet setting covers desktops
without a published preference.

Reduced motion removes diagram animation, progress shimmer, sliding panels and animated focus
movement. QR export defaults to manually stepped frames under reduced motion. No screen flashes more
than three times per second under either preference.

### Semantics

Every interactive control has a stable accessible name that matches its visible label. Icon-only
buttons use specific names such as `Copy full receiving address` or `Show QR for signer 2`. Tooltips
add to names and never replace visible labels.

Headings, landmarks, tables, signer groups and status regions expose their structure. Every status
change updates the node value, but only useful transitions generate live speech. A keyboard and
screen-reader user can review the same complete transaction model that the visual diagram shows.

## 2. Accessibility tree API

**Model.** The toolkit owns a retained semantic tree on the UI thread. The tree follows wallet
structure and reading order instead of paint order. OS bridges never infer semantics from pixels.

Every widget implements `fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId>`.
Paint-only decoration returns `None`. Containers may add several semantic descendants.

Every actionable widget also implements `fn perform_a11y(&mut self, id: NodeId, action: A11yAction,
value: Option<A11yValue>) -> A11yResult`. Actions enter the same command dispatcher and validation
path as keyboard and pointer input.

Tests use `fn a11y_snapshot(&self) -> A11ySnapshot`. A snapshot contains a revision, a root ID, the
ordered nodes, the keyboard focus, the active descendant and the pending accessibility events.

The `A11yNode` selector list is `id`, `parent`, `children`, `role`, `name`, `description`, `value`,
`states`, `actions`, `relations`, `bounds`, `clip`, `text`, `set_info`, `table_info` and `live`.

A `NodeId` derives from a persistent widget or wallet-model key. Memory addresses, vector offsets
and paint indices cannot supply IDs. Sorting, scrolling and text scaling preserve node identity. The
toolkit never reuses an ID before its destroy event and bridge release.

The UI thread publishes an immutable snapshot with a monotonically increasing revision. Bridges
query that snapshot and return actions to the UI thread. A semantic change increments the revision
even where no pixels change.

**Geometry.** Bounds and clips use logical points. Each bridge converts through the window transform
into the coordinate system that the OS expects. A hit test returns the deepest semantic node, never a
painted decoration.

During a modal signer prompt, bridges hide background actions and expose only the active dialog and
the required window chrome. Bridges restore the previous exposed forest and focus after the dialog
closes.

### Roles

The structural role selectors are `Window`, `Navigation`, `Main`, `Header`, `StatusBar`, `Group`,
`Dialog`, `AlertDialog`, `Heading`, `Text`, `Link`, `Image` and `Separator`.

The control role selectors are `Button`, `CheckBox`, `RadioButton`, `ComboBox`, `TextField`,
`SecureTextField`, `SearchField`, `Slider`, `SpinButton`, `ProgressBar`, `Menu`, `MenuItem`,
`CheckMenuItem` and `RadioMenuItem`.

The data role selectors are `List`, `ListItem`, `Table`, `Row`, `ColumnHeader`, `RowHeader` and
`Cell`. The toolkit uses standard roles for signer tiles, transaction diagrams and QR views. It
invents no roles that an OS bridge cannot map.

The side rail is a named `Navigation`. Its open page button has both `current` and `selected` state.
Arrow keys move the active descendant independently. The content area has one named `Main`.
The status bar is a named `StatusBar` that contains ordinary text and signer status groups.

### Names

Interactive controls, headings, landmarks, tables, rows and meaningful groups require names. Static
text uses its complete rendered text as the accessible value. Decorative images and separators have
no semantic node unless they convey state.

A name excludes transient status where a separate value or state can carry the changing information.
This rule stops a focused signer tile from getting a new name after every transport update.

Descriptions carry transport, instructions and limitations. A signer tile can keep the name
`Signer 2, Office Phone` while its value changes from `Waiting` to `Signed`.

### Values

`A11yValue` supports text, integer, Boolean and bounded numeric range values. Range values include a
minimum, a maximum, a step and a human-readable value. Progress always has a textual equivalent.

Bitcoin amounts expose integer satoshis and exact BTC text, never floating-point values. Block
heights and signature counts expose integers with explicit units in their readable text.

Unknown data exposes an empty numeric value and the text `Unknown`. A missing input amount cannot
produce a zero fee.

### States

The state selectors are `focusable`, `focused`, `selected`, `current`, `checked`, `mixed`,
`expanded`, `collapsed`, `disabled`, `read_only`, `required`, `editable`, `invalid`, `busy`,
`pressed`, `modal`, `multiselectable` and `inaccessible`.

Composite widgets keep keyboard focus on the container and identify the active child through
`active_descendant`. Selection and focus remain separate states. A selected signer need not hold
keyboard focus.

### Actions

The standard action selectors are `press`, `toggle`, `focus`, `select`, `set_text`, `set_value`,
`increment`, `decrement`, `expand`, `collapse`, `show_menu`, `scroll_to` and `cancel`.

Fixed custom actions cover operations such as `copy_full_address`, `show_qr`, `previous_qr_frame`,
`following_qr_frame` and `show_code_points`. Each custom action has a stable identifier and a
visible spoken name.

Disabled actions are absent from the exposed action set. An OS accessibility action cannot bypass
recipient validation, transaction review, threshold selection or broadcast confirmation.

A change of screen-reader focus never selects a signer or changes wallet state. Activation may move
keyboard focus where the platform convention requires focused activation.

### Relations

The relation selectors are `labelled_by`, `described_by`, `controls`, `owns`, `active_descendant`,
`flows_to`, `headers`, `error_message` and `details`.

Relations reference stable node IDs and survive snapshot revisions. The linear text representation
contains every essential fact even where an OS lacks support for `flows_to` or a complex table
relation.

Set metadata includes the one-based position and the total set size. Table metadata includes
logical row and column counts, zero-based internal indices, one-based spoken indices, spans and sort
direction.

### Text

Editable text nodes expose the complete string, caret, selection, range contents, range bounds, text
attributes and editing actions. IME composition exposes the marked range and composition events.
Text-change events identify inserted, replaced and deleted ranges.

Core offsets use Unicode scalar indices. Bridges convert offsets into OS units and never split a
grapheme during caret or selection conversion.

Read-only addresses, transaction IDs and digests support character and word navigation. Visual
ellipsis never truncates their accessible values.

A secure password field exposes its role, name, focus, required state and invalid state. It posts no
caret or selection-offset notices, because a caret or selection position gives away the password's
length. The field never exposes its plaintext value or the password contents in announcements.

### Tables

A virtualized table exposes its full logical row and column counts. It creates lightweight cell
proxies on request. Row IDs derive from durable wallet record keys, so a sort cannot silently rename
a row.

Cells expose their column header through `headers`. Column headers expose `sort_ascending`,
`sort_descending` or no sorting state through their values and actions. Selection changes identify
the affected rows and never announce the entire table.

An AT request for an offscreen row invokes `scroll_to`, waits for layout and then returns the
current geometry. Screen-reader table navigation and keyboard navigation therefore reach the same
logical cells.

Empty, loading, failed and filtered tables expose a named status row or a linked status
description. An empty pixel region never substitutes for a table state.

### Widgets

A signer tile is a `Group` that contains a signer selection check box, transport text, state text
and any genuine action buttons. `Plug in` and `Waiting` are status text, not disabled buttons.
`Show QR for Office Phone` is a button where QR export is available.

The tile's Signed description states that the wallet app received a signature response. The
description never claims that the wallet app observed the signer's screen or the signer's
intention.

The transaction diagram is a named `Group` that contains input, transaction and output groups.
`flows_to` records visual connections. A linked linear details view lists every input, output,
amount, address or script, fee and warning in reading order.

A QR view is an `Image` with the name `PSBT QR for signer 2, frame 3 of 12`. Its description
explains the available file and clipboard alternatives. The QR payload never becomes the image name
or a live announcement.

### Events

The event selectors are `focus_changed`, `active_descendant_changed`, `name_changed`,
`value_changed`, `state_changed`, `selection_changed`, `created`, `destroyed`, `reordered`,
`text_changed`, `caret_changed`, `selection_text_changed`, `row_expanded`, `row_collapsed` and
`announcement`.

Each live node has `politeness`, `atomic` and `relevant` properties. Politeness is `off`, `polite`
or `assertive`. Signer and connection updates default to polite. The toolkit uses assertive speech
only for blocking errors, wrong-network data and security warnings.

Announcements use fixed wallet templates with sanitized arguments. Transport code, Nostr events and
imported files cannot supply an arbitrary announcement string.

A signer transition produces speech such as `Signer 2 is now Signed. Three of five selected signers
have returned signature responses. Two more responses are required.` The speech names the signer by
its slot only, as the live announcement rules below require. The same transition updates the tile
value and the status history and does not move focus.

Repeated connection updates coalesce by node and transition. Signed and threshold transitions stay
in the queue while superseded Waiting updates collapse. A queue overflow produces a concise summary
and a diagnostic record and never drops the threshold transition.

## 3. macOS bridge

The bridge lives in the toolkit's `a11y/macos.rs` module and talks to AppKit only through
handwritten `libobjc` FFI (`objc_msgSend`, `objc_allocateClassPair`, `sel_registerName`). VoiceOver
sees a tree of lightweight element objects that mirror the toolkit's accessibility tree. To answer a
query, each object finds its node id in the tree snapshot on the main thread.

**Classes.** The bridge registers one element class at startup and extends the canvas view class.

- Startup creates the element class with
  `objc_allocateClassPair(NSObject, "OFAccessibilityElement", 0)`. Then `class_addIvar` adds one
  `usize` ivar that holds the stable node id, and `class_addMethod` installs the element selectors.
  `class_addProtocol` attaches `objc_getProtocol("NSAccessibility")`, and `objc_registerClassPair`
  finishes the class. The element class subclasses `NSObject`, so it implements
  `accessibilityNotifiesWhenDestroyed` and returns `YES` to satisfy AppKit's destruction lifetime
  contract. Each IMP is a plain Rust function with the signature `extern "C" fn(id, Sel,
  ...)`, and each IMP resolves the node id before it reads the tree.
- The canvas `NSView` subclass gets the window-level methods through `class_addMethod`. It reports
  `isAccessibilityElement` as `NO` and returns the element array from `accessibilityChildren`.
  Elements report `isAccessibilityElement` as `YES`.
- Each method has an explicit type encoding string. For example, `accessibilityLabel` uses `"@@:"`,
  `accessibilityFrame` uses `"{CGRect={CGPoint=dd}{CGSize=dd}}@:"`, `accessibilityHitTest:` uses
  `"@@:{CGPoint=dd}"` and `isAccessibilityFocused` uses `"B@:"`. Each `objc_msgSend` call site
  casts the function pointer to the exact argument and return types, as arm64 requires.
- An IMP that resolves a dead node id returns `nil` or an empty value and never panics across the
  FFI boundary.

**Selectors.** Every element implements the common set, and each widget kind adds role-specific
selectors.

- **All elements.** Every element implements `accessibilityRole`, `accessibilitySubrole`,
  `accessibilityLabel`, `accessibilityValue`, `accessibilityHelp`, `isAccessibilityEnabled`,
  `accessibilityChildren`, `accessibilityParent`, `accessibilityFrame`, `accessibilityWindow`,
  `accessibilityTopLevelUIElement`, `isAccessibilityFocused`, `setAccessibilityFocused:` and
  `accessibilityNotifiesWhenDestroyed`. Some Boolean getters specify `is`-prefixed Objective-C
  selectors, such as `isAccessibilityEnabled` and `isAccessibilitySelected`. The bridge must
  register these getters under their `is`-prefixed names when it installs methods through
  `class_addMethod`.
- **Canvas and window.** The canvas view and window implement `accessibilityFocusedUIElement`,
  `accessibilityHitTest:` and `accessibilityChildren`.
- **Controls and menu items.** Buttons, check boxes and menu items implement
  `accessibilityPerformPress`, `accessibilityPerformShowMenu`, `accessibilityPerformPick` for
  selection, and `accessibilityTitle` on menu items. `accessibilityPerformCancel` and
  `accessibilityPerformConfirm` cover the signer dialog buttons.
- **Side rail.** The navigation group reports the open page through
  `accessibilitySelectedChildren`. Each rail button answers `isAccessibilitySelected`.
  Opening a different page posts `AXSelectedChildrenChanged` on the group.
- **Tables.** Tables implement `accessibilityRows`, `accessibilityColumns`,
  `accessibilityVisibleRows`, `accessibilityVisibleColumns`, `accessibilityRowCount`,
  `accessibilityColumnCount`, `accessibilitySelectedRows`, `accessibilityColumnHeaderUIElements`,
  `accessibilityRowHeaderUIElements`, `accessibilityHeader` where appropriate and
  `accessibilityCellForColumn:row:`. Rows implement `accessibilityIndex` and
  `isAccessibilitySelected`. Cells expose coordinates and spans through `accessibilityRowIndexRange`
  and `accessibilityColumnIndexRange`. Cells use `accessibilityHelp` only to clarify an ambiguous
  header name. A virtualized table keeps element proxies for visible rows plus a small margin. It
  creates lightweight proxies on demand for logical offscreen rows and cells, so
  `accessibilityCellForColumn:row:` and full logical navigation satisfy section 2. The table posts
  row-count notifications when the model grows.
- **Text fields.** Text fields implement `accessibilityNumberOfCharacters`,
  `accessibilitySelectedText`, `accessibilitySelectedTextRange`,
  `accessibilityVisibleCharacterRange`, `accessibilityInsertionPointLineNumber`,
  `setAccessibilitySelectedTextRange:`, `accessibilityStringForRange:`,
  `accessibilityRangeForPosition:` and `accessibilityLineForIndex:`. These modern `NSAccessibility`
  protocol methods pass and return unboxed structs and scalars directly. `NSValue` wrappers belong
  only to the older attribute API. Read-only address fields expose the same selectors without the
  setter. The matching `extern "C"` Rust IMP signatures use `NSRange`, `NSPoint` and `isize`.
  - `accessibilityStringForRange:` takes an unboxed `NSRange`, with encoding `"@@:{_NSRange=QQ}"`.
  - `accessibilityRangeForPosition:` takes `NSPoint` and returns `NSRange`, with encoding
    `"{_NSRange=QQ}@:{CGPoint=dd}"`.
  - `accessibilityLineForIndex:` takes and returns `NSInteger`, with encoding `"q@:q"`.
  - `setAccessibilitySelectedTextRange:` takes an unboxed `NSRange`, with encoding
    `"v@:{_NSRange=QQ}"`.
- **Menus.** AppKit already makes the native `NSMenu` menu bar accessible. The selector work
  therefore covers the drawn context menus. These menus expose `NSAccessibilityMenuRole` with menu
  item children and the press action.

**Geometry and hit testing.** `accessibilityFrame` returns screen coordinates in points with a
bottom-left origin. The bridge flips the y axis and converts through `convertRect:toView:` with a
`nil` view and `NSWindow` `convertRectToScreen:`. The bridge works in points, so HiDPI needs no
extra scaling. For `accessibilityHitTest:`, the canvas converts the screen point into canvas
coordinates and walks the tree deepest-first. The canvas returns the smallest element whose frame
contains the point. It returns the canvas view itself where only background lies under the point.

**Focus and notifications.** The toolkit owns one keyboard focus. `accessibilityFocusedUIElement`
returns the element for the focused node. On every focus move, the bridge posts
`NSAccessibilityFocusedUIElementChangedNotification` with `NSAccessibilityPostNotification` on the
newly focused element. `isAccessibilityFocused` answers `YES` only for that element.

Announcements use `NSAccessibilityPostNotificationWithUserInfo` with
`NSAccessibilityAnnouncementRequestedNotification`. The bridge puts the text under
`NSAccessibilityAnnouncementKey`. It puts the `NSAccessibilityPriorityLevel` enum, boxed in an
`NSNumber`, under `NSAccessibilityPriorityKey`. Politeness from section 2 maps directly onto
priority.

- Routine signer and connection updates (`polite`) use `NSAccessibilityPriorityMedium`.
- Only `assertive` announcements use `NSAccessibilityPriorityHigh`. These announcements cover
  blocking errors, wrong-network data and security warnings.
- The `off` level emits no notification.

The remaining notifications map one-to-one onto tree events.

- `NSAccessibilityValueChangedNotification` fires on a signer group, its selection check box or its
  status text when signer selection or state changes.
- `NSAccessibilitySelectedRowsChangedNotification` and `NSAccessibilityRowCountChangedNotification`
  fire on tables.
- `NSAccessibilityLayoutChangedNotification` fires when the transaction diagram or a whole screen
  rebuilds.
- `NSAccessibilityUIElementDestroyedNotification` fires before an element's node disappears. The
  element also returns `YES` from `accessibilityNotifiesWhenDestroyed`, so VoiceOver moves its
  cursor and does not read a dead object.

**Memory.** The FFI compiles without ARC, so the bridge follows Cocoa's ownership rules by hand.
Each main-loop iteration opens an autorelease pool with `objc_autoreleasePoolPush` and closes the
pool with `objc_autoreleasePoolPop`. The bridge autoreleases objects from attribute methods before
each method returns, as Cocoa expects for non-alloc methods. The Rust side keeps one retained
reference per live element in a map from node id to object pointer. It reuses the same object
across tree rebuilds, so VoiceOver focus survives relayout. It sends `release` when the node dies.

The bridge builds strings and arrays with the standard `stringWithUTF8String:` and
`arrayWithObjects:count:` conveniences, which return autoreleased objects.

**Threading.** Every runtime call, tree read and notification happens on the main thread. AppKit
requires the main thread, and VoiceOver queries arrive through the main run loop. The USB, Nostr and
backend threads never touch the bridge directly. They enqueue tree diffs on the main loop. The
bridge applies each diff and posts its notifications after the redraw of the same frame.

## 4. Linux bridge

The Linux bridge reuses the handwritten D-Bus client that the wallet app already needs for the
Secret Service. The bridge serves the AT-SPI2 interfaces on the accessibility bus. Orca and other
assistive clients then read the same toolkit tree that the macOS bridge reads.

**Buses.** The client keeps its session bus connection. It asks `org.a11y.Bus` for the
accessibility bus with the `GetAddress` method on `/org/a11y/bus`. This method returns a private bus
address string. The bridge opens a second connection to that address.

The `org.a11y.Status` properties `IsEnabled` and `ScreenReaderEnabled` on the same object report
whether any assistive client is active. The client watches `PropertiesChanged`, so the bridge stays
idle while accessibility is off. A missing `org.a11y.Bus` service means that accessibility is
unavailable in the session. The wallet app then keeps running without the second connection.

**Handshake.** The Application object lives at `/org/a11y/atspi/accessible/root` on the
accessibility-bus connection. Every other node gets a stable path
`/org/a11y/atspi/accessible/<id>`, which uses the same node id as the macOS bridge. References
between nodes travel as `(so)` structs that pair the unique bus name with the object path.

To register, the bridge calls `Embed` on the `org.a11y.atspi.Socket` interface of the registry
(`org.a11y.atspi.Registry` at `/org/a11y/atspi/accessible/root`). The call passes one `(so)` struct
with the accessibility-bus unique name and the root object path `/org/a11y/atspi/accessible/root`.
The reply carries another `(so)` reference for the desktop root. The desktop root becomes the parent
of the Application object. The registry then lists the application among the children of the
desktop root.

**Interfaces.** Each node serves the interfaces that its role needs. Every path also serves
`org.freedesktop.DBus.Properties` (`Get`, `GetAll`, `Set`) and `org.freedesktop.DBus.Introspectable`
(`Introspect`). These two interfaces are necessary because Orca introspects before it queries and
the registry writes properties during embedding.

- `org.a11y.atspi.Accessible` runs on every node. Its methods are `GetRole() -> u` (the numeric
  `ATSPI_ROLE_*` value), `GetRoleName`, `GetChildren() -> a(so)`, `GetChildAtIndex`,
  `GetIndexInParent`, `GetState`, `GetAttributes` (`a{ss}`), `GetInterfaces() -> as`,
  `GetRelationSet() -> a(ua(so))` and `GetApplication`. `GetState` returns an `au` bitset over
  `ATSPI_STATE_*` values, including focused, enabled, showing, visible, selected, checked and
  modal. Introspection XML does not replace interface discovery or relation queries, so the bridge
  implements all these methods. The properties are `Name`, `Description`, `Parent` and the `i`
  property `ChildCount`.
- `org.a11y.atspi.Component` runs on every visible node. Its methods are `GetExtents` (which returns
  `(iiii)`), `Contains`, `GrabFocus` and `GetLayer`. The coordinate-type argument selects screen,
  window or parent coordinates. Xlib uses a top-left origin, so the bridge needs no axis flip.
- `org.a11y.atspi.Action` runs on buttons, check boxes and menu items. It exposes the `NActions`
  property and the methods `GetName`, `GetDescription`, `GetKeyBinding` and `DoAction`. It offers
  actions such as `"press"`, `"toggle"` on check boxes and `"show-menu"` where a context menu
  exists.
- `org.a11y.atspi.Text` runs on text fields and selectable static text. It exposes the readable `i`
  properties `CharacterCount` and `CaretOffset`. Its methods are `GetText`, `SetCaretOffset(i) ->
  b`, `GetNSelections`, `GetSelection`, `SetSelection`, `GetStringAtOffset` and
  `GetCharacterExtents`. Together these members let Orca read an address character by character.
- `org.a11y.atspi.EditableText` runs on editable text fields. It changes text through
  `SetTextContents`, `InsertText`, `CopyText`, `CutText`, `DeleteText` and `PasteText`. This set
  matches the phase 6 contract.
- `org.a11y.atspi.Table` runs on tables. It exposes the `NRows` and `NColumns` properties and the
  methods `GetAccessibleAt`, `GetIndexAt`, `GetRowColumnExtentsAtIndex`, `IsRowSelected`,
  `GetSelectedRows` and `GetSelectedColumns`. `GetAccessibleAt` maps a row and column to a cell
  reference.
- `org.a11y.atspi.TableCell` runs on table cells. It exposes the cell position, the row and column
  spans, the containing table reference and the header references. Its members are `Position`,
  `RowSpan`, `ColumnSpan`, `Table`, `GetRowColumnSpan`, `GetColumnHeaderCells` and
  `GetRowHeaderCells`.
- `org.a11y.atspi.Selection` runs on tables for row selection. It exposes the `NSelectedChildren`
  property and the methods `GetSelectedChild`, `SelectChild`, `DeselectChild`, `IsChildSelected`,
  `ClearSelection` and `SelectAll` for coin control.
- `org.a11y.atspi.Value` runs on numeric range controls and progress indicators. It exposes the
  double properties `MinimumValue`, `MaximumValue`, `MinimumIncrement` and `CurrentValue`. The
  AT-SPI protocol defines `CurrentValue` as read-write. Sync progress indicators expose read-only
  semantics and reject writes from assistive clients. The bridge accepts `Properties.Set` writes
  only on user-editable range controls such as sliders and spin buttons.
- `org.a11y.atspi.Application` runs on the root object. It exposes the read-write `Id` (`i`)
  property, which the registry writes through `org.freedesktop.DBus.Properties.Set` during
  embedding. `ToolkitName` holds `"openfrost"`, and `Version` holds the wallet version.
- `org.a11y.atspi.Cache` is a later optimization. It provides `GetItems` plus the `AddAccessible`
  and `RemoveAccessible` signals. Any cache implementation lives at `/org/a11y/atspi/cache`, not on
  the Application root object. The cache stays deferred until Orca profiling shows a need for the
  speedup.

**Signals.** Events use the standard AT-SPI wire signature `siiva{sv}`. Its five top-level
arguments carry the detail string, two integers, a variant payload and a property dictionary.

- Focus travels as `StateChanged` on `org.a11y.atspi.Event.Object` with detail `"focused"`. The
  bridge sends value 1 on the new node and value 0 on the old node, and Orca watches this pair.
- `StateChanged` with details `"checked"`, `"selected"` and `"showing"` covers signer check-box
  state, row selection and dialog visibility.
- `ChildrenChanged` on the same interface reports `"add"` and `"remove"` with the child index and
  reference.
- `PropertyChange` reports name, value and description edits.
- `TextCaretMoved` reports caret motion in fields.
- Window activation and creation use `org.a11y.atspi.Event.Window` with members `Activate` and
  `Create`.
- Announcements use the `Announcement` member of `org.a11y.atspi.Event.Object`. The first integer
  argument carries the AT-SPI politeness value, and the variant payload carries the text.

A `live=polite` setting with property updates does not produce live-region speech in Orca. Orca's
live-region presenter relies on text-insertion events and inherited attributes such as
`container-live`. The Linux bridge therefore targets AT-SPI and Orca releases that support
`Announcement`. Any fallback for older releases in the support matrix must emit text-insertion
events with inherited live attributes. Such a fallback must pass live tests against those named
versions.

**Client.** The accessibility bridge extends the Secret Service client's D-Bus subset with
server-side dispatch and AT-SPI marshalling.

- The client handles the message types `METHOD_CALL`, `METHOD_RETURN`, `ERROR` and `SIGNAL`. It
  matches replies by serial and accepts both endianness flags on parse.
- The client encodes and decodes header fields for path, interface, member, error name, reply
  serial, destination, sender and signature. It calls `Hello` to get the connection's unique name.
  The bridge needs no well-known name on either bus.
- The marshaller supports `y b n q i u x d s o g v`, arrays, structs and dict entries. These include
  `(so)` references, `a(so)` child lists, `au` state sets, `ai` selection lists, `a{ss}` attributes
  and `a{sv}` event properties. The marshaller follows the alignment and padding rules of the D-Bus
  specification. The unmarshaller gets a fuzz target, like every other parser in this repository.
- Both connections authenticate with SASL `EXTERNAL` and send the hex-encoded uid over the unix
  socket. Each connection then sends `BEGIN`.
- `AddMatch` watches `PropertiesChanged` on the session bus. The bridge broadcasts its event
  signals directly on the accessibility bus. Assistive clients install their own D-Bus signal
  matches on that bus. Registry `RegisterEvent` only records client interest. It does not make the
  registry subscribe to or relay application events.
- The bridge generates introspection XML per object path from the role's interface list. It does
  not store XML per node.

**Threading.** Both D-Bus connections dispatch inside the toolkit's main loop alongside the Xlib
socket. Tree reads, `GrabFocus` calls and `DoAction` calls therefore run on the same thread as
rendering. The node map needs no locks.

### Roles

| Tree role | macOS | AT-SPI |
|---|---|---|
| button | `NSAccessibilityButtonRole` | `ATSPI_ROLE_PUSH_BUTTON` |
| table | `NSAccessibilityTableRole` | `ATSPI_ROLE_TABLE` |
| row | `NSAccessibilityRowRole` | `ATSPI_ROLE_TABLE_ROW` |
| cell | `NSAccessibilityCellRole` | `ATSPI_ROLE_TABLE_CELL` |
| text field | `NSAccessibilityTextFieldRole` | `ATSPI_ROLE_TEXT` |
| text | `NSAccessibilityStaticTextRole` | `ATSPI_ROLE_LABEL` |
| group | `NSAccessibilityGroupRole` | `ATSPI_ROLE_PANEL` |
| check box | `NSAccessibilityCheckBoxRole` | `ATSPI_ROLE_CHECK_BOX` |
| status bar | `NSAccessibilityGroupRole` with announcement support | `ATSPI_ROLE_STATUSBAR` |
| menu | `NSAccessibilityMenuRole` | `ATSPI_ROLE_MENU` |
| menu item | `NSAccessibilityMenuItemRole` | `ATSPI_ROLE_MENU_ITEM` |
| dialog | `NSAccessibilityWindowRole` with `NSAccessibilityDialogSubrole` | `ATSPI_ROLE_DIALOG` |
| alert dialog | `NSAccessibilityWindowRole` with `NSAccessibilitySystemDialogSubrole` | `ATSPI_ROLE_ALERT` |

Both bridges keep the signer group structure from section 2. Neither bridge remaps a signer
container to a button or toggle button. Each signer tile remains a `Group`
(`NSAccessibilityGroupRole` on macOS and `ATSPI_ROLE_PANEL` on AT-SPI) with three kinds of children.

- A native `CheckBox` (`NSAccessibilityCheckBoxRole` and `ATSPI_ROLE_CHECK_BOX`) controls threshold
  selection.
- Readable text gives the transport and the status, such as `Plug in`, `Waiting`,
  `Asked over Nostr` or `Signed`.
- Separate action buttons, such as `Show QR`, perform signer actions.

The check box exposes its checked state in `accessibilityValue` on macOS and through the
`ATSPI_STATE_CHECKED` state bit on AT-SPI. Status text and action buttons remain ordinary children
for cursor navigation.

## 5. Signer prompts and security

**Authority.** The wallet app can describe the transaction request that it sent. It cannot
truthfully announce what a signer will sign or what appears on the signer's screen.

The prompt has the name `Review transaction request for signer 2`. Its persistent description reads
`These details come from OpenFROST Wallet and have not been confirmed by the signer. Compare the
network, every output and the fee with the signer screen.`

The wallet app never uses `safe to sign`, `verified recipient`, `approved transaction` or similar
authority claims. Signed means that the wallet app received a signature response from the selected
transport. Signature validation and signer-screen comparison remain separate concepts.

### Review

The accessible review and the visual diagram derive from the same validated PSBT model. A parsing
disagreement aborts signing before the wallet app sends any signer request.

- The summary names the wallet, the Bitcoin network, the request origin, the selected signers, the
  threshold and the transport for each signer.
- The request identity includes the raw PSBT length and SHA-256 digest. A determined signature hash
  includes its algorithm, input index and full hexadecimal value.
- The transaction data includes the version, lock time, input count, output count and
  replace-by-fee signalling.
- Each input includes its outpoint, previous output value when known, previous script or address,
  sequence and sighash type.
- Each output includes its index, exact amount, full address when representable and complete script
  hex.
- Change uses wording such as `OpenFROST Wallet believes output 2 is change`. Imported labels cannot
  upgrade an inference into a fact.
- The fee equals known input values minus output values. Missing previous values produce `Fee
  unknown`, never an estimate presented as fact.
- The review exposes the fee rate only when the wallet app knows the required amounts and the
  transaction weight.
- File and clipboard actions keep full raw PSBT export available. These actions never place the
  entire encoding in a live region.

The initial focus lands on the review heading, not on an approval button. The user moves through
the details at a chosen pace and then invokes `Ask selected signers to sign`. Signer responses never
advance focus or start a broadcast automatically.

Enough responses produce the announcement `The selected threshold has enough signature
responses. Review the transaction on each signer before broadcast.` Broadcast remains a separate
explicit command.

### Speech

A concise prompt can say `OpenFROST Wallet sent this transaction request to signer 2. Compare every
output, the network and the fee with the signer screen. The wallet cannot observe the signer
display.` Full details remain navigable instead of becoming one long announcement.

Addresses and digests keep their complete accessible values. A `Read as character groups` action
gives groups of four characters for speech and does not change copied data. Character navigation
remains available for exact comparison.

Imported names never replace addresses, scripts, device IDs or request digests in the security
review. The review always identifies a label as wallet metadata, not as signer confirmation.

### Sanitization

All labels from users, files, USB and Nostr pass through one presentation sanitizer before
rasterization or accessibility exposure. Protocol and export code keep the original valid data. The
tree receives only sanitized text.

- C0 and C1 controls, DEL, NUL, line and paragraph separators become visible ASCII tokens such as
  `[U+0007]` or `[LF]`.
- Bidi controls `U+200E`, `U+200F`, `U+202A` through `U+202E`, and `U+2066` through `U+2069` become
  named tokens such as `[U+202E RLO]`.
- Zero-width and invisible formatting characters, including `U+200B` through `U+200D`, `U+2060` and
  `U+FEFF`, become visible tokens.
- The accessibility bridge speaks a fixed expansion such as `right-to-left override` and never
  forwards the raw formatting character. Only substitutions recorded by the sanitizer get
  expanded. Literal bracket text stays distinguishable. Editable text and range queries use
  one visible replacement per hidden scalar to preserve character positions.
- The sanitizer runs before length truncation, so an escape token cannot lose its closing bracket.
- A raw imported label has a 64 KiB parser limit. Larger records fail import with a precise error
  and never exhaust speech or layout.
- Accessible names contain at most 160 Unicode scalar values after escaping. Live arguments contain
  at most 80. Truncation adds the wording `label truncated, full sanitized label available`.
- A details dialog pages the full sanitized label in chunks of 1,000 scalar values. A code-point
  view exposes each scalar in `U+` notation.
- Accessibility strings contain no HTML, Markdown, SSML or attacker-controlled text attributes. The
  toolkit alone supplies attributes and speech structure.

Live announcements use signer slot numbers and fixed state templates. Untrusted labels remain
separate navigable fields where confusion with system wording could cause harm. Repeated Nostr
events cannot flood the announcement queue.

Control escapes do not solve lookalike Unicode labels. Critical prompts therefore keep stable signer
slots, complete device identifiers and full addresses. Unsupported font glyphs receive a visible
replacement and remain inspectable through the code-point view.

## 6. Testing

### Snapshots

Every screen has a headless accessibility snapshot alongside its reviewed PNG. The toolkit's own
JSON writer emits a canonical snapshot with stable IDs, roles, names, values, states, actions,
relations, geometry, focus, text ranges and live properties.

Fixtures cover Transactions, Send, Receive, Addresses, Coins, Signers and Settings, plus wallet
unlock, empty, loading, backend failure and wrong-network states.

Signing fixtures cover every signer tile state, mixed transports and threshold selection. They also
cover insufficient responses, threshold completion, malformed PSBT data, unknown input values,
multiple recipients and inferred change.

Further fixtures cover key generation, restore, coin freezing, RBF, CPFP and BIP-329 labels. Others
cover file and clipboard PSBT transfer, QR frames, broadcast results, sorted tables and scrolled
virtual tables.

Each screen runs at 100 and 200 percent text scale, both with and without reduced motion. Focus
fixtures cover the rail, table cells, dialogs, signer actions and the final focusable control.

Structural assertions reject duplicate IDs, cycles, broken parent links, dangling relations, unnamed
actions, invalid table indices, hidden focused nodes and actions on inaccessible modal backgrounds.

Sanitization fixtures include embedded newlines, NUL, every bidi override, isolates, zero-width
characters and invalid font glyphs. They also include labels at each length boundary and labels that
contain phrases such as `Signed` or `safe to sign`.

Event tests prove that one real transition emits one useful announcement. They prove that a rebuild
of an unchanged tree emits no speech and that signer responses never move focus. Queue tests include
Nostr floods and simultaneous signer completion.

A theme unit test recomputes every documented luminance and contrast ratio. Pixel tests verify focus
rings, state shapes, glacier boundaries and text clipping at each supported display scale.

### Keyboard

Automated walkthroughs send synthetic key events through the real input pipeline. Only separate
bridge-action tests use direct action dispatch.

The main walkthrough unlocks a wallet, visits every rail page, and receives and copies an address.
It searches and sorts transactions, selects and freezes coins, creates a multi-recipient send and
changes fees. It then reviews outputs, chooses a threshold, simulates signer responses, exports a
PSBT and broadcasts a signed transaction.

Secondary walks cover key generation, restoration, RBF, CPFP, label import and export, QR frame
changes, context menus, column resizing, error recovery and signer hotplug.

Every walk asserts a visible focused node, readable focus order, complete keyboard access, correct
modal containment and deterministic focus restoration. A virtual-table walk visits the first, middle
and final logical rows without pointer input.

The complete suite runs at the minimum window size, 200 percent text scale and reduced motion.
Screenshot assertions confirm that focused controls and dialog actions remain visible.

### Bridges

Platform integration tests query real NSAccessibility and AT-SPI objects. They never treat a tree
snapshot as proof of OS support. They compare roles, names, values, focus, text offsets, table
navigation, action results and event delivery.

The macOS tests exercise custom `NSAccessibilityElement` proxies, hit testing, table rows, text
ranges and announcement delivery. The Linux tests exercise registration, object paths, text
interfaces, table interfaces, state events and live-region attributes.

### Manual

Each release records the commit, OS, desktop, display scale, text scale, VoiceOver or Orca version,
wallet network and hardware signers. Every transport enabled in that release enters the checklist.

- VoiceOver and Orca each complete wallet unlock, all rail destinations, receive, table navigation,
  coin control, multi-recipient review, signer selection, PSBT transfer and broadcast.
- Rotor or object navigation finds headings, landmarks, tables, signer groups and dialogs in the
  same order as visual reading.
- Character and word navigation reads complete addresses, scripts, transaction IDs and request
  digests.
- Key generation and signing announce every signer transition once, keep status text and never
  imply signer-screen verification.
- File, clipboard and manually stepped QR flows remain operable under reduced motion.
- Hotplug, disconnect, backend failure and Nostr reconnection preserve a sensible focus target and
  provide useful recovery speech.
- Hostile labels produce visible tokens and fixed speech without reordered sentences, hidden
  characters or unbounded announcements.
- A 200 percent text scale preserves every command and keeps focus unobscured.
- VoiceOver testing includes table interaction, text editing, secure password entry, IME composition
  and announcement behaviour on the oldest and newest supported macOS releases.
- Orca testing includes object navigation, flat review, table cell commands, live regions and laptop
  and desktop keyboard layouts on supported Linux desktops, including XWayland sessions.
- A braille display check covers names, values, focus and signer states when release hardware
  includes a display.

A failure that blocks a core flow, hides transaction data, loses a signer state or creates
misleading security speech blocks the release. At least one regular VoiceOver user and one regular
Orca user complete the core flows before 1.0.

## 7. Phases

**Phase 1.** The toolkit lands the retained tree, stable IDs, keyboard commands, focus rendering,
text scaling and reduced-motion inputs. On macOS it follows Reduce Motion at launch and on change.
The View menu controls reading size because AppKit publishes no scale for custom text. The caller
saves and restores the choice. Phase 1 also covers text interfaces, virtual tables, live events
and headless tests.

The macOS NSAccessibility bridge lands with the phase 1 widgets and does not wait for a later phase.
It covers custom elements, focus, hit testing, actions, text, tables, geometry conversion, value
notifications and announcements. A VoiceOver walkthrough of the fake-data signing demo gates phase 1
completion.

**Phases 2 to 5.** Each new wallet screen extends the tree, the macOS bridge and the tests in the
same change. Signer transports add fixed announcement templates and security-review fixtures when
their real protocol lands. An inaccessible widget cannot merge with a deferred accessibility ticket.

A small AT-SPI registration and object-navigation spike validates the Linux design before phase 2.
The spike does not replace the complete Linux bridge.

**Phase 6.** The full Linux bridge lands with the X11 port. It registers on the accessibility bus
and implements the required Accessible, Component, Action, Value, Text, EditableText, Table,
TableCell and Selection interfaces.

The Linux bridge maps live properties and text changes for Orca, including the announcement
mechanism available on each supported AT-SPI version. All saved screen fixtures and keyboard walks
run against the bridge before phase 6 completion.

**Phase 7.** Accessibility work consists of cross-platform hardening, external user testing and
dark-mode contrast review. Search, CSV and any other new widgets ship with complete semantics in
their own changes.

**Release.** macOS and Linux 1.0 require passing snapshot, keyboard and bridge suites and passing
manual VoiceOver and Orca checklists. They also require accessible transaction review, compliant
contrast and no unresolved core-flow accessibility defect.

The later Win32 release requires its own UI Automation bridge before Windows support ships. Windows
accessibility does not delay the macOS and Linux 1.0 release unless the platform scope changes.

## 8. Open questions

1. **Bridge scope.** Custom NSAccessibility and AT-SPI support carries the largest schedule risk,
   especially for virtual tables, editable text and live speech. Early thin bridges reduce
   uncertainty. The project needs to confirm the release policy that 1.0 slips instead of shipping
   inaccessible signing or transaction review.
2. **Trust.** Manufacturers may expose different transaction details and signing responses. The
   wallet app must keep request data separate from signer-confirmed facts. The project needs to
   settle the exact `Signed` definition and the minimum signer-screen detail for supported devices.
3. **Text.** The custom rasterizer, IME and accessibility text offsets create a large correctness
   risk. Complex-script rendering and grapheme navigation need early fixtures. Version 1.0 needs a
   fixed list of supported scripts and languages, and a minimum macOS version.
4. **Linux.** AT-SPI and Orca behaviour varies across distributions, desktops and XWayland sessions.
   A single generic Linux claim would hide failures. The project needs a small support matrix that
   names specific distributions, desktop versions and XWayland sessions.
5. **Unicode.** Control escapes cannot prevent lookalike signer names or labels. Full identifiers and
   code-point inspection reduce ambiguity but do not stop every spoof. The project has not decided
   whether signer nicknames stay arbitrary Unicode or pair with a restricted local alias beside the
   original label.
6. **Fallbacks.** X11 has no consistent desktop API for text scaling and reduced motion. Automatic
   behaviour can therefore differ between desktops. The plan to use the documented wallet settings
   as Linux fallbacks, without weakening macOS behaviour, needs final approval.
7. **Testing.** Snapshot tests cannot reveal bridge timing, speech order or screen-reader
   interaction defects. Regular users can find problems that developer checklists miss. The project
   needs to schedule external VoiceOver and Orca testing before the release candidate.
8. **Palette.** Glacier requires navy boundaries on white. The selected green and amber values
   change the unfinished visual palette. The measured ratios make these changes necessary. The exact
   colours, the selection border and the status-symbol treatment need final approval.
