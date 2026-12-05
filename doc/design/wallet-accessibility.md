# Wallet accessibility

This note is the accessibility design for OpenFROST Wallet ([wallet.md](wallet.md)). Accessibility
is required before 1.0, and phase 1 of the toolkit builds from section 2's tree schema.

## 1. Requirements

**Scope.** OpenFROST Wallet uses WCAG 2.2 AA as its desktop acceptance baseline. A CSS pixel maps to
one logical toolkit point at 100 percent display scale. The baseline covers every shipping flow on
macOS and Linux, including key generation, receive, coin control, PSBT transfer, signing and
broadcast.

Accessibility is part of every feature's acceptance criteria. The implementation uses handwritten OS
FFI and the toolkit's own D-Bus code, with no GUI or accessibility crate.

**Keyboard.** Every command is reachable with a keyboard alone, including menus, context actions,
column sorting and resizing, coin selection, QR frame changes, file transfer and signer selection.

- No command requires drag, hover, right-click, a timed gesture or pointer precision. Every drag
  operation has button and menu alternatives.
- Tab and Shift+Tab move between controls in reading order. Arrow keys move within the rail, menus,
  tables and signer picker.
- Enter activates buttons and Space toggles check boxes. Platform conventions take precedence where
  a standard convention differs.
- F6 and Shift+F6 cycle among the rail, header, content and status bar. Platform-standard menu
  shortcuts invoke the same wallet commands.
- Signer dialogs contain focus while open. Escape cancels only the active dialog, and closing
  restores focus to the invoking control.
- Scrolling keeps the focused control or active table cell fully visible. Sticky headers and status
  bars never cover the focus indicator.
- Table headers expose sorting through buttons. Column resizing has arrow-key commands and a numeric
  width dialog.
- Tables support Home, End, Page Up, Page Down and platform-standard selection commands.
  Virtualization never changes the logical keyboard order.
- QR import and export have file and clipboard alternatives. Animated QR sequences have Previous
  frame and Following frame buttons.

The default focus indicator has a 2 logical px navy outer ring and a 1 px white separation ring. The
navy rail uses a 2 px glacier ring with navy separation. These combinations provide at least 8.42:1
against their adjacent backgrounds. The ring surrounds the whole control and remains visible at 200
percent text scale.

Interactive targets measure at least 24 by 24 logical px, with 32 by 32 px as the default. Focus
never moves merely because a signer, backend or Nostr event changes wallet state.

### Contrast

Normal text requires 4.5:1, large text requires 3:1, and meaningful graphics, state boundaries and
focus indicators require 3:1. Essential wallet text meets 4.5:1 even when the text qualifies as
large.

The light theme fixes muted green at `#2F6B4F` and amber at `#8A5200`. Any colour replacement
requires a fresh calculation and reviewed test update.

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

A glacier selection fill on white has a 2 px navy border, a navy check mark and exposed selected
state. A glacier progress bar sits on a navy track and includes numeric text such as `2 of 3
signature responses`. White text never appears on glacier.

### States

Every coloured state also has a word and a distinct shape. Status text remains in the accessibility
tree after any live announcement expires.

- The Signed state uses a green check and the word `Signed`.
- The Waiting state uses an amber clock and the word `Waiting`.
- The Show QR state uses a QR symbol and a button named for the signer.
- The Plug in state uses a USB symbol and an explicit connection instruction.
- The Asked over Nostr state uses a message symbol, the complete state wording and the request age.
- Offline status uses a hollow circle and the word `Offline`.
- Confirmed chain state uses a green check, the word `Confirmed` and a confirmation count.
- Errors use navy text on white, an amber triangle and a specific recovery message.
- Disabled controls retain full-opacity navy labels, use a dashed boundary and expose disabled
  state.

Status dots in the white status bar meet the green and amber contrast ratios. No green or amber
status dot appears directly on the navy rail without a white backing.

### Text

The bundled font follows the OS text size without substituting the OS font. Text layout runs again
after a size change, since magnifying the pixel buffer would blur text and clip controls.

- On macOS versions with preferred text styles, AppKit's preferred body-font point size supplies the
  scale. The app checks the size at launch and after relevant defaults or accessibility
  notifications.
- Older supported macOS versions use the AppKit system font size and the wallet text-size setting.
- Linux reads the XSETTINGS `Gtk/FontName` size and the X resource `Xft/DPI`. The toolkit listens
  for changes and keeps text scale separate from window HiDPI scale.
- A wallet text-size setting provides a fallback where the desktop publishes no usable value. The
  setting never overrides an available OS preference.
- The supported range includes at least 100 through 200 percent, with larger OS values accepted
  where layout permits.
- At 200 percent, controls remain available, labels wrap, dialogs scroll and focused content stays
  visible. Data tables may scroll horizontally, while ordinary content reflows.
- The transaction diagram switches to its linear details view when horizontal space becomes
  insufficient.
- Text-size changes preserve wallet selection, table position, caret and focused control.

### Motion

macOS reduced motion reads `NSWorkspace.accessibilityDisplayShouldReduceMotion` and observes
`NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification` through the workspace notification
center. Linux follows `Gtk/EnableAnimations` where published, plus `org.gnome.desktop.interface
enable-animations` through the existing D-Bus client under GNOME. An explicit wallet setting covers
desktops without a published preference.

Reduced motion removes diagram animation, progress shimmer, sliding panels and animated focus
movement. QR export defaults to manually stepped frames under reduced motion. No screen flashes more
than three times per second under either preference.

### Semantics

Every interactive control has a stable accessible name that matches its visible label. Icon-only
buttons use specific names such as `Copy full receiving address` or `Show QR for signer 2`. Tooltips
supplement names without replacing visible labels.

Headings, landmarks, tables, signer groups and status regions expose their structure. Every status
change updates its node value, while only useful transitions generate live speech. A keyboard and
screen-reader user can review the same complete transaction model shown in the visual diagram.

## 2. Accessibility tree API

**Model.** The toolkit owns a retained semantic tree on the UI thread. The tree follows wallet
structure and reading order rather than paint order, and OS bridges never infer semantics from
pixels.

Every widget implements `fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId>`.
Paint-only decoration returns `None`, while containers may add several semantic descendants.

Every actionable widget also implements `fn perform_a11y(&mut self, id: NodeId, action: A11yAction,
value: Option<A11yValue>) -> A11yResult`. Actions enter the same command dispatcher and validation
path as keyboard and pointer input.

Tests use `fn a11y_snapshot(&self) -> A11ySnapshot`. A snapshot contains a revision, root ID,
ordered nodes, keyboard focus, active descendant and pending accessibility events.

The `A11yNode` selector list is `id`, `parent`, `children`, `role`, `name`, `description`, `value`,
`states`, `actions`, `relations`, `bounds`, `clip`, `text`, `set_info`, `table_info` and `live`.

A `NodeId` derives from a persistent widget or wallet-model key. Memory addresses, vector offsets
and paint indices cannot supply IDs. Sorting, scrolling and text scaling preserve node identity. An
ID cannot be recycled until after a destroy event and bridge release.

The UI thread publishes an immutable snapshot with a monotonically increasing revision. Bridges
query that snapshot and return actions to the UI thread. A semantic change increments the revision
even when no pixels change.

**Geometry.** Bounds and clips use logical points. Each bridge converts through the window transform
into the coordinate system expected by the OS. Hit testing returns the deepest semantic node rather
than a painted decoration.

During a modal signer prompt, bridges hide background actions and expose only the active dialog and
required window chrome. Closing the dialog restores the previous exposed forest and focus.

### Roles

The structural role selectors are `Window`, `Navigation`, `Main`, `Header`, `StatusBar`, `Group`,
`Dialog`, `AlertDialog`, `Heading`, `Text`, `Link`, `Image` and `Separator`.

The control role selectors are `Button`, `CheckBox`, `RadioButton`, `ComboBox`, `TextField`,
`SecureTextField`, `SearchField`, `Slider`, `SpinButton`, `ProgressBar`, `Menu`, `MenuItem`,
`CheckMenuItem` and `RadioMenuItem`.

The data role selectors are `List`, `ListItem`, `Table`, `Row`, `ColumnHeader`, `RowHeader` and
`Cell`. The toolkit uses standard roles for signer tiles, transaction diagrams and QR views rather
than inventing roles that an OS bridge cannot map.

The side rail is a named `Navigation` containing page buttons with `current` state. The content area
has one named `Main`. The status bar is a named `StatusBar` containing ordinary text and signer
status groups.

### Names

Interactive controls, headings, landmarks, tables, rows and meaningful groups require names. Static
text uses its complete rendered text as the accessible value. Decorative images and separators have
no semantic node unless they convey state.

A name excludes transient status when a separate value or state can carry the changing information.
This rule prevents a focused signer tile from acquiring a new name after every transport update.

Descriptions carry transport, instructions and limitations. A signer tile can retain the name
`Signer 2, Office Pi` while its value changes from `Waiting` to `Signed`.

### Values

`A11yValue` supports text, integer, Boolean and bounded numeric range values. Range values include
minimum, maximum, step and a human-readable value. Progress always has a textual equivalent.

Bitcoin amounts expose integer satoshis and exact BTC text, never floating-point values. Block
heights and signature counts expose integers with explicit units in their readable text.

Unknown data exposes an empty numeric value and the text `Unknown`. A missing input amount cannot
produce a zero fee.

### States

The state selectors are `focusable`, `focused`, `selected`, `current`, `checked`, `mixed`,
`expanded`, `collapsed`, `disabled`, `read_only`, `required`, `editable`, `invalid`, `busy`,
`pressed`, `modal`, `multiselectable` and `inaccessible`.

Composite widgets retain keyboard focus on the container and identify the active child through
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

Moving screen-reader focus never selects a signer or changes wallet state. Activation may move
keyboard focus when the platform convention requires focused activation.

### Relations

The relation selectors are `labelled_by`, `described_by`, `controls`, `owns`, `active_descendant`,
`flows_to`, `headers`, `error_message` and `details`.

Relations reference stable node IDs and survive snapshot revisions. The linear text representation
contains every essential fact even where an OS lacks support for `flows_to` or a complex table
relation.

Set metadata includes one-based position and total set size. Table metadata includes logical row and
column counts, zero-based internal indices, one-based spoken indices, spans and sort direction.

### Text

Editable text nodes expose the complete string, caret, selection, range contents, range bounds, text
attributes and editing actions. IME composition exposes the marked range and composition events.
Text-change events identify inserted, replaced and deleted ranges.

Core offsets use Unicode scalar indices. Bridges convert offsets into OS units without splitting a
grapheme during caret or selection conversion.

Read-only addresses, transaction IDs and digests support character and word navigation. Visual
ellipsis never truncates their accessible values.

A secure password field exposes role, name, required state, invalid state and caret events without
exposing its plaintext value or password contents in announcements.

### Tables

A virtualized table exposes its full logical row and column counts while creating lightweight cell
proxies on request. Row IDs derive from durable wallet record keys, so sorting cannot silently
rename a row.

Cells expose their column header through `headers`. Column headers expose `sort_ascending`,
`sort_descending` or no sorting state through their values and actions. Selection changes identify
the affected rows without announcing an entire table.

An AT request for an offscreen row invokes `scroll_to`, waits for layout and then returns current
geometry. Screen-reader table navigation and keyboard navigation therefore reach the same logical
cells.

Empty, loading, failed and filtered tables expose a named status row or linked status description.
No empty pixel region substitutes for a table state.

### Widgets

A signer tile is a `Group` containing a signer selection check box, transport text, state text and
any genuine action buttons. `Plug in` and `Waiting` are status text rather than disabled buttons.
`Show QR for Office Pi` is a button when QR export is available.

The tile's Signed description states that the wallet received a signature response. The description
never claims that the wallet observed the signer's screen or the signer's intention.

The transaction diagram is a named `Group` containing input, transaction and output groups.
`flows_to` records visual connections. A linked linear details view lists every input, output,
amount, address or script, fee and warning in reading order.

A QR view is an `Image` named `PSBT QR for signer 2, frame 3 of 12`. Its description explains the
available file and clipboard alternatives. The QR payload never becomes the image name or a live
announcement.

### Events

The event selectors are `focus_changed`, `active_descendant_changed`, `name_changed`,
`value_changed`, `state_changed`, `selection_changed`, `created`, `destroyed`, `reordered`,
`text_changed`, `caret_changed`, `selection_text_changed`, `row_expanded`, `row_collapsed` and
`announcement`.

Each live node has `politeness`, `atomic` and `relevant` properties. Politeness is `off`, `polite`
or `assertive`. Signer and connection updates default to polite. Assertive speech is reserved for
blocking errors, wrong-network data and security warnings.

Announcements use fixed wallet templates with sanitized arguments. Transport code, Nostr events and
imported files cannot supply an arbitrary announcement string.

A signer transition produces speech such as `Signer 2, Office Pi, is now Signed. Three of five
selected signers have returned signature responses. Two more responses are required.` The same
transition updates the tile value and status history without moving focus.

Repeated connection updates coalesce by node and transition. Signed and threshold transitions remain
queued while superseded Waiting updates collapse. A queue overflow produces a concise summary and a
diagnostic record rather than losing the threshold transition.

## 3. macOS bridge

The bridge lives in the toolkit's `a11y/macos.rs` module and talks to AppKit only through
handwritten `libobjc` FFI (`objc_msgSend`, `objc_allocateClassPair`, `sel_registerName`). VoiceOver
sees a tree of lightweight element objects that mirror the toolkit's accessibility tree, and every
object answers by looking up its node id in the tree snapshot on the main thread.

**Classes.** The bridge registers one element class at startup and extends the canvas view class.

- Startup calls `objc_allocateClassPair(NSObject, "OFAccessibilityElement", 0)`, adds one `usize`
  ivar holding the stable node id with `class_addIvar`, installs the element selectors with
  `class_addMethod`, attaches `objc_getProtocol("NSAccessibility")` with `class_addProtocol`, and
  finishes with `objc_registerClassPair`. Because the element class subclasses `NSObject`, it also
  implements `accessibilityNotifiesWhenDestroyed` returning `YES` to satisfy AppKit's destruction
  lifetime contract. Each IMP is a plain Rust function with the signature `extern "C" fn(id, Sel,
  ...)` that resolves the node id before reading the tree.
- The canvas `NSView` subclass gets the window-level methods by `class_addMethod`, reports
  `isAccessibilityElement` as `NO`, and returns the element array from `accessibilityChildren`.
  Elements report `isAccessibilityElement` as `YES`.
- Type encodings are explicit strings per method, for example `"@@:"` for `accessibilityLabel`,
  `"{CGRect={CGPoint=dd}{CGSize=dd}}@:"` for `accessibilityFrame`, `"@@:{CGPoint=dd}"` for
  `accessibilityHitTest:`, and `"B@:"` for `isAccessibilityFocused`. Each `objc_msgSend` call site
  casts the function pointer to the exact argument and return types, which arm64 requires.
- An IMP that resolves a dead node id returns `nil` or an empty value and never panics across the
  FFI boundary.

**Selectors.** Every element implements the common set, and each widget kind adds role-specific
selectors.

- **All elements.** Every element implements `accessibilityRole`, `accessibilitySubrole`,
  `accessibilityLabel`, `accessibilityValue`, `accessibilityHelp`, `isAccessibilityEnabled`,
  `accessibilityChildren`, `accessibilityParent`, `accessibilityFrame`, `accessibilityWindow`,
  `accessibilityTopLevelUIElement`, `isAccessibilityFocused`, `setAccessibilityFocused:` and
  `accessibilityNotifiesWhenDestroyed`. Boolean getters that specify `is`-prefixed Objective-C
  selectors, including `isAccessibilityEnabled` and `isAccessibilitySelected`, must be registered
  under those `is`-prefixed names when installing methods through `class_addMethod`.
- **Canvas and window.** The canvas view and window implement `accessibilityFocusedUIElement`,
  `accessibilityHitTest:` and `accessibilityChildren`.
- **Controls and menu items.** Buttons, check boxes and menu items implement
  `accessibilityPerformPress`, `accessibilityPerformShowMenu`, `accessibilityPerformPick` for
  selection, and `accessibilityTitle` on menu items. `accessibilityPerformCancel` and
  `accessibilityPerformConfirm` cover the signer dialog buttons.
- **Tables.** Tables implement `accessibilityRows`, `accessibilityColumns`,
  `accessibilityVisibleRows`, `accessibilityVisibleColumns`, `accessibilityRowCount`,
  `accessibilityColumnCount`, `accessibilitySelectedRows`, `accessibilityColumnHeaderUIElements`,
  `accessibilityRowHeaderUIElements`, `accessibilityHeader` where appropriate and
  `accessibilityCellForColumn:row:`. Rows implement `accessibilityIndex` and
  `isAccessibilitySelected`. Cells expose coordinates and spans through `accessibilityRowIndexRange`
  and `accessibilityColumnIndexRange`, using `accessibilityHelp` only to clarify an ambiguous header
  name. Virtualized tables keep element proxies for visible rows plus a small margin, materialize
  lightweight proxies on demand for logical offscreen rows and cells so
  `accessibilityCellForColumn:row:` and full logical navigation satisfy section 2, and post
  row-count notifications when the model grows.
- **Text fields.** Text fields implement `accessibilityNumberOfCharacters`,
  `accessibilitySelectedText`, `accessibilitySelectedTextRange`,
  `accessibilityVisibleCharacterRange`, `accessibilityInsertionPointLineNumber`,
  `setAccessibilitySelectedTextRange:`, `accessibilityStringForRange:`,
  `accessibilityRangeForPosition:` and `accessibilityLineForIndex:`. These modern `NSAccessibility`
  protocol methods pass and return unboxed structs and scalars directly rather than `NSValue`
  wrappers, which belong only to the older attribute API. `accessibilityStringForRange:` takes an
  unboxed `NSRange` with encoding `"@@:{_NSRange=QQ}"`, `accessibilityRangeForPosition:` takes
  `NSPoint` and returns `NSRange` with encoding `"{_NSRange=QQ}@:{CGPoint=dd}"`,
  `accessibilityLineForIndex:` takes and returns `NSInteger` with encoding `"q@:q"`, and
  `setAccessibilitySelectedTextRange:` takes an unboxed `NSRange` with encoding
  `"v@:{_NSRange=QQ}"`, with matching `extern "C"` Rust IMP signatures using `NSRange`, `NSPoint`
  and `isize`. Read-only address fields expose the same selectors without the setter.
- **Menus.** The native `NSMenu` menu bar is accessible already, so the selector work covers drawn
  context menus, which expose `NSAccessibilityMenuRole` with menu item children and the press
  action.

**Geometry and hit testing.** `accessibilityFrame` returns screen coordinates in points with a
bottom-left origin, so the bridge flips the y axis and converts through `convertRect:toView:` with a
`nil` view and `NSWindow` `convertRectToScreen:`. The bridge works in points, so HiDPI needs no
extra scaling. The canvas implements `accessibilityHitTest:` by converting the screen point into
canvas coordinates, walking the tree deepest-first, and returning the smallest element whose frame
contains the point, or the canvas view itself when only background is under the point.

**Focus and notifications.** The toolkit owns one keyboard focus, and
`accessibilityFocusedUIElement` returns the element for the focused node. On every focus move the
bridge posts `NSAccessibilityFocusedUIElementChangedNotification` with
`NSAccessibilityPostNotification` on the newly focused element, and `isAccessibilityFocused` answers
`YES` only for that element. Announcements use `NSAccessibilityPostNotificationWithUserInfo` with
`NSAccessibilityAnnouncementRequestedNotification`, placing the text under
`NSAccessibilityAnnouncementKey` and the `NSAccessibilityPriorityLevel` enum boxed in an `NSNumber`
under `NSAccessibilityPriorityKey`. Politeness from section 2 maps directly onto priority so routine
signer and connection updates (`polite`) use `NSAccessibilityPriorityMedium`,
`NSAccessibilityPriorityHigh` is reserved for `assertive` announcements covering blocking errors,
wrong-network data and security warnings, and `off` emits no notification. The remaining
notifications map one-to-one onto tree events.

- `NSAccessibilityValueChangedNotification` fires on a signer group, its selection check box or its
  status text when signer selection or state changes.
- `NSAccessibilitySelectedRowsChangedNotification` and `NSAccessibilityRowCountChangedNotification`
  fire on tables.
- `NSAccessibilityLayoutChangedNotification` fires when the transaction diagram or a whole screen
  rebuilds.
- `NSAccessibilityUIElementDestroyedNotification` fires before an element's node disappears, paired
  with `accessibilityNotifiesWhenDestroyed` returning `YES`, so VoiceOver moves its cursor instead
  of reading a dead object.

**Memory.** The FFI compiles without ARC, so the bridge follows Cocoa's ownership rules by hand.
Each main-loop iteration opens an autorelease pool with `objc_autoreleasePoolPush` and closes it
with `objc_autoreleasePoolPop`. Objects returned from attribute methods are autoreleased before
return, as Cocoa expects for non-alloc methods. The Rust side keeps one retained reference per live
element in a map from node id to object pointer, reuses the same object across tree rebuilds so
VoiceOver focus survives relayout, and sends `release` when the node dies. Strings and arrays are
built with the standard `stringWithUTF8String:` and `arrayWithObjects:count:` conveniences, which
return autoreleased objects.

**Threading.** Every runtime call, tree read and notification happens on the main thread, because
AppKit requires the main thread and VoiceOver queries arrive through the main run loop. The USB,
Nostr and backend threads never touch the bridge directly. They enqueue tree diffs on the main loop,
and the bridge applies each diff and posts its notifications after the redraw of the same frame.

## 4. Linux bridge

The Linux bridge reuses the handwritten D-Bus client the wallet already needs for the Secret
Service, and serves the AT-SPI2 interfaces on the accessibility bus. Orca and other assistive
clients then read the same toolkit tree the macOS bridge reads.

**Buses.** The client keeps its session bus connection and asks `org.a11y.Bus` for the accessibility
bus with the `GetAddress` method on `/org/a11y/bus`, which returns a private bus address string. The
bridge opens a second connection to that address. The `org.a11y.Status` properties `IsEnabled` and
`ScreenReaderEnabled` on the same object report whether any assistive client is active, and the
client watches `PropertiesChanged` so the bridge stays idle while accessibility is disabled. A
missing `org.a11y.Bus` service means accessibility is unavailable on the session, and the wallet
keeps running without the second connection.

**Handshake.** The Application object lives at `/org/a11y/atspi/accessible/root` on the
accessibility-bus connection, and every other node gets a stable path
`/org/a11y/atspi/accessible/<id>` derived from the same node id macOS uses. References between nodes
travel as `(so)` structs pairing the unique bus name with the object path. Registration calls
`Embed` on the `org.a11y.atspi.Socket` interface of the registry (`org.a11y.atspi.Registry` at
`/org/a11y/atspi/accessible/root`), passing one `(so)` struct containing the accessibility-bus
unique name and the root object path `/org/a11y/atspi/accessible/root`. The reply carries another
`(so)` reference for the desktop root, which becomes the Application object's parent, and the
registry then lists the application among the desktop root's children.

**Interfaces.** Each node serves the interfaces its role needs, plus
`org.freedesktop.DBus.Properties` (`Get`, `GetAll`, `Set`) and `org.freedesktop.DBus.Introspectable`
(`Introspect`) on every path, since Orca introspects before querying and the registry writes
properties during embedding.

- `org.a11y.atspi.Accessible` runs on every node. Its methods are `GetRole() -> u` (the numeric
  `ATSPI_ROLE_*` value), `GetRoleName`, `GetChildren() -> a(so)`, `GetChildAtIndex`,
  `GetIndexInParent`, `GetState` (an `au` bitset over `ATSPI_STATE_*` values, including focused,
  enabled, showing, visible, selected, checked and modal), `GetAttributes` (`a{ss}`),
  `GetInterfaces() -> as`, `GetRelationSet() -> a(ua(so))` and `GetApplication`, because
  introspection XML does not replace interface discovery or relation queries. Its properties are
  `Name`, `Description`, `Parent` and the `i` property `ChildCount`.
- `org.a11y.atspi.Component` runs on every visible node. Its methods are `GetExtents` (returning
  `(iiii)`), `Contains`, `GrabFocus` and `GetLayer`. The coordinate-type argument selects screen,
  window or parent coordinates, and Xlib's top-left origin avoids any axis flip.
- `org.a11y.atspi.Action` runs on buttons, check boxes and menu items. It exposes the `NActions`
  property and the methods `GetName`, `GetDescription`, `GetKeyBinding` and `DoAction`, offering
  actions such as `"press"`, `"toggle"` on check boxes and `"show-menu"` where a context menu
  exists.
- `org.a11y.atspi.Text` runs on text fields and selectable static text. It exposes readable `i`
  properties `CharacterCount` and `CaretOffset`, along with methods `GetText`, `SetCaretOffset(i) ->
  b`, `GetNSelections`, `GetSelection`, `SetSelection`, `GetStringAtOffset` and
  `GetCharacterExtents`, which together let Orca read an address character by character.
- `org.a11y.atspi.EditableText` runs on editable text fields for text modification through
  `SetTextContents`, `InsertText`, `CopyText`, `CutText`, `DeleteText` and `PasteText`, matching the
  phase 6 contract.
- `org.a11y.atspi.Table` runs on tables. It exposes the `NRows` and `NColumns` properties and the
  methods `GetAccessibleAt` (mapping row and column to a cell reference), `GetIndexAt`,
  `GetRowColumnExtentsAtIndex`, `IsRowSelected`, `GetSelectedRows` and `GetSelectedColumns`.
- `org.a11y.atspi.TableCell` runs on table cells. It exposes cell position, row and column spans,
  the containing table reference and header references through `Position`, `RowSpan`, `ColumnSpan`,
  `Table`, `GetRowColumnSpan`, `GetColumnHeaderCells` and `GetRowHeaderCells`.
- `org.a11y.atspi.Selection` runs on tables for row selection. It exposes the `NSelectedChildren`
  property and the methods `GetSelectedChild`, `SelectChild`, `DeselectChild`, `IsChildSelected`,
  `ClearSelection` and `SelectAll` for coin control.
- `org.a11y.atspi.Value` runs on numeric range controls and progress indicators, exposing the double
  properties `MinimumValue`, `MaximumValue`, `MinimumIncrement` and `CurrentValue`. Although the
  AT-SPI protocol defines `CurrentValue` as read-write, sync progress indicators expose read-only
  semantics and reject writes from assistive clients, accepting `Properties.Set` writes only on
  user-editable range controls such as sliders and spin buttons.
- `org.a11y.atspi.Application` runs on the root object, exposing the read-write `Id` (`i`) property
  that the registry writes through `org.freedesktop.DBus.Properties.Set` during embedding, along
  with `ToolkitName` set to `"openfrost"` and `Version` set to the wallet version.
- `org.a11y.atspi.Cache` is a later optimization providing `GetItems` plus `AddAccessible` and
  `RemoveAccessible` signals, and when implemented it is exported at `/org/a11y/atspi/cache` rather
  than on the Application root object. Caching remains deferred until Orca profiling asks for the
  speedup.

**Signals.** Events use the standard AT-SPI wire signature `siiva{sv}`, carrying five top-level
arguments for the detail string, two integers, a variant payload and a property dictionary. Focus
travels as `StateChanged` on `org.a11y.atspi.Event.Object` with detail `"focused"`, value 1 on the
new node and value 0 on the old node, which is the pair Orca watches. The same member with details
`"checked"`, `"selected"` and `"showing"` covers signer check-box state, row selection and dialog
visibility. `ChildrenChanged` on the same interface reports `"add"` and `"remove"` with the child
index and reference, `PropertyChange` reports name, value and description edits, and
`TextCaretMoved` reports caret motion in fields. Window activation and creation use
`org.a11y.atspi.Event.Window` with members `Activate` and `Create`. Announcements use the
`Announcement` member of `org.a11y.atspi.Event.Object`, populating the first integer argument with
the AT-SPI politeness value and placing the text in the variant payload. Setting `live=polite` and
emitting property updates does not establish live-region speech in Orca, because Orca's live-region
presenter relies on text-insertion events and inherited attributes such as `container-live`. The
Linux bridge therefore targets AT-SPI and Orca releases that support `Announcement`, and any
fallback for older releases in the support matrix must emit text-insertion events with inherited
live attributes and pass live tests against those named versions.

**Client.** The accessibility bridge extends the Secret Service client's D-Bus subset with
server-side dispatch and AT-SPI marshalling.

- The client handles message types `METHOD_CALL`, `METHOD_RETURN`, `ERROR` and `SIGNAL`, with
  serial-based reply matching and both endianness flags on parse.
- The client encodes and decodes header fields for path, interface, member, error name, reply
  serial, destination, sender and signature, and calls `Hello` to obtain the connection's unique
  name. No well-known name is needed on either bus.
- The marshaller supports `y b n q i u x d s o g v`, arrays, structs and dict entries, including
  `(so)` references, `a(so)` child lists, `au` state sets, `ai` selection lists, `a{ss}` attributes
  and `a{sv}` event properties, following the alignment and padding rules of the D-Bus
  specification. The unmarshaller gets a fuzz target like every other parser in this repository.
- Both connections authenticate with SASL `EXTERNAL` using the hex-encoded uid over the unix socket,
  followed by `BEGIN`.
- `AddMatch` watches `PropertiesChanged` on the session bus, while the bridge broadcasts its event
  signals directly on the accessibility bus. Assistive clients install their own D-Bus signal
  matches on that bus, whereas registry `RegisterEvent` only records client interest and does not
  cause the registry to subscribe to or relay application events.
- The bridge generates introspection XML per object path from the role's interface list rather than
  storing XML per node.

**Threading.** Both D-Bus connections dispatch inside the toolkit's main loop alongside the Xlib
socket, so tree reads, `GrabFocus` and `DoAction` calls run on the same thread as rendering and the
node map needs no locking.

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

Both bridges preserve section 2's signer group structure rather than remapping a signer container to
a button or toggle button. Each signer tile remains a `Group` (`NSAccessibilityGroupRole` on macOS
and `ATSPI_ROLE_PANEL` on AT-SPI) containing a native `CheckBox` (`NSAccessibilityCheckBoxRole` and
`ATSPI_ROLE_CHECK_BOX`) for threshold selection, readable transport and status text (`Plug in`,
`Waiting`, `Asked over Nostr`, `Signed`), and separate action buttons such as `Show QR`. The check
box exposes its checked state in `accessibilityValue` on macOS and through the `ATSPI_STATE_CHECKED`
state bit on AT-SPI, while status text and action buttons remain ordinary children for cursor
navigation.

## 5. Signer prompts and security

**Authority.** The wallet can describe the transaction request it sent. It cannot truthfully
announce what a signer will sign or what appears on the signer's screen.

The prompt is named `Review transaction request for signer 2`. Its persistent description reads
`These details come from OpenFROST Wallet and have not been confirmed by the signer. Compare the
network, every output and the fee with the signer screen.`

The wallet never uses `safe to sign`, `verified recipient`, `approved transaction` or similar
authority claims. Signed means that the wallet received a signature response from the selected
transport. Signature validation and signer-screen comparison remain separate concepts.

### Review

The accessible review and visual diagram derive from the same validated PSBT model. A parsing
disagreement aborts signing before any signer request.

- The summary names the wallet, Bitcoin network, request origin, selected signers, threshold and
  transport for each signer.
- The request identity includes the raw PSBT length and SHA-256 digest. A determined signature hash
  includes its algorithm, input index and full hexadecimal value.
- Transaction data includes version, lock time, input count, output count and replace-by-fee
  signalling.
- Each input includes its outpoint, previous output value when known, previous script or address,
  sequence and sighash type.
- Each output includes its index, exact amount, full address when representable and complete script
  hex.
- Change uses wording such as `OpenFROST Wallet believes output 2 is change`. Imported labels cannot
  upgrade an inference into a fact.
- The fee equals known input values minus output values. Missing previous values produce `Fee
  unknown` rather than an estimate presented as fact.
- The review exposes fee rate only when the required amounts and transaction weight are known.
- Full raw PSBT export remains available through file and clipboard actions without placing the
  entire encoding in a live region.

The initial focus lands on the review heading rather than an approval button. The user navigates
details at a chosen pace, then invokes `Ask selected signers to sign`. Signer responses never
advance focus or initiate broadcast automatically.

After enough responses arrive, the announcement states `The selected threshold has enough signature
responses. Review the transaction on each signer before broadcast.` Broadcast remains a separate
explicit command.

### Speech

A concise prompt can say `OpenFROST Wallet sent this transaction request to signer 2. Compare every
output, the network and the fee with the signer screen. The wallet cannot observe the signer
display.` Full details remain navigable instead of becoming one long announcement.

Addresses and digests retain their complete accessible values. A `Read as character groups` action
provides groups of four characters for speech without changing copied data. Character navigation
remains available for exact comparison.

Imported names never replace addresses, scripts, device IDs or request digests in the security
review. A label is always identified as wallet metadata rather than signer confirmation.

### Sanitization

All labels from users, files, USB and Nostr pass through one presentation sanitizer before
rasterization or accessibility exposure. Protocol and export code retain the original valid data,
while the tree receives only sanitized text.

- C0 and C1 controls, DEL, NUL, line and paragraph separators become visible ASCII tokens such as
  `[U+0007]` or `[LF]`.
- Bidi controls `U+200E`, `U+200F`, `U+202A` through `U+202E`, and `U+2066` through `U+2069` become
  named tokens such as `[U+202E RLO]`.
- Zero-width and invisible formatting characters, including `U+200B` through `U+200D`, `U+2060` and
  `U+FEFF`, become visible tokens.
- The accessibility bridge speaks a fixed expansion such as `right-to-left override` and never
  forwards the raw formatting character.
- The sanitizer runs before length truncation, so an escape token cannot lose its closing bracket.
- A raw imported label has a 64 KiB parser limit. Larger records fail import with a precise error
  rather than exhausting speech or layout.
- Accessible names contain at most 160 Unicode scalar values after escaping, and live arguments
  contain at most 80. Truncation adds the wording `label truncated, full sanitized label available`.
- A details dialog pages the full sanitized label in chunks of 1,000 scalar values. A code-point
  view exposes each scalar as `U+` notation.
- Accessibility strings contain no HTML, Markdown, SSML or attacker-controlled text attributes. The
  toolkit alone supplies attributes and speech structure.

Live announcements use signer slot numbers and fixed state templates. Untrusted labels remain
separate navigable fields where confusion with system wording could cause harm. Repeated Nostr
events cannot flood the announcement queue.

Escaping controls does not solve lookalike Unicode labels. Critical prompts therefore retain stable
signer slots, complete device identifiers and full addresses. Unsupported font glyphs receive a
visible replacement and remain inspectable through the code-point view.

## 6. Testing

### Snapshots

Every screen has a headless accessibility snapshot alongside its reviewed PNG. The toolkit's own
JSON writer emits a canonical snapshot with stable IDs, roles, names, values, states, actions,
relations, geometry, focus, text ranges and live properties.

Fixtures cover Transactions, Send, Receive, Addresses, Coins, Signers and Settings, plus wallet
unlock, empty, loading, backend failure and wrong-network states.

Signing fixtures cover every signer tile state, mixed transports, threshold selection, insufficient
responses, threshold completion, malformed PSBT data, unknown input values, multiple recipients and
inferred change.

Further fixtures cover key generation, restore, coin freezing, RBF, CPFP, BIP-329 labels, file and
clipboard PSBT transfer, QR frames, broadcast results, sorted tables and scrolled virtual tables.

Each screen runs at 100 and 200 percent text scale, with reduced motion both disabled and enabled.
Focus fixtures cover the rail, table cells, dialogs, signer actions and the final focusable control.

Structural assertions reject duplicate IDs, cycles, broken parent links, dangling relations, unnamed
actions, invalid table indices, hidden focused nodes and actions on inaccessible modal backgrounds.

Sanitization fixtures include embedded newlines, NUL, every bidi override, isolates, zero-width
characters, invalid font glyphs, labels at each length boundary and labels containing phrases such
as `Signed` or `safe to sign`.

Event tests prove that one real transition emits one useful announcement, rebuilding an unchanged
tree emits no speech, and signer responses never move focus. Queue tests include Nostr floods and
simultaneous signer completion.

A theme unit test recomputes every documented luminance and contrast ratio. Pixel tests verify focus
rings, state shapes, glacier boundaries and text clipping at each supported display scale.

### Keyboard

Automated walkthroughs send synthetic key events through the real input pipeline. Direct action
dispatch is limited to separate bridge-action tests.

The main walkthrough unlocks a wallet, visits every rail page, receives and copies an address,
searches and sorts transactions, selects and freezes coins, creates a multi-recipient send, changes
fees, reviews outputs, chooses a threshold, simulates signer responses, exports a PSBT and
broadcasts a signed transaction.

Secondary walks cover key generation, restoration, RBF, CPFP, label import and export, QR frame
changes, context menus, column resizing, error recovery and signer hotplug.

Every walk asserts a visible focused node, readable focus order, complete keyboard access, correct
modal containment and deterministic focus restoration. A virtual-table walk visits the first, middle
and final logical rows without pointer input.

The complete suite runs at minimum window size, 200 percent text scale and reduced motion.
Screenshot assertions confirm that focused controls and dialog actions remain visible.

### Bridges

Platform integration tests query real NSAccessibility and AT-SPI objects rather than treating a tree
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
- Key generation and signing announce every signer transition once, retain status text and never
  imply signer-screen verification.
- File, clipboard and manually stepped QR flows remain operable with reduced motion enabled.
- Hotplug, disconnect, backend failure and Nostr reconnection preserve a sensible focus target and
  provide useful recovery speech.
- Hostile labels produce visible tokens and fixed speech without reordered sentences, hidden
  characters or unbounded announcements.
- Text scaling to 200 percent preserves every command and keeps focus unobscured.
- VoiceOver testing includes table interaction, text editing, secure password entry, IME composition
  and announcement behaviour on the oldest and newest supported macOS releases.
- Orca testing includes object navigation, flat review, table cell commands, live regions and laptop
  and desktop keyboard layouts on the supported Linux desktops and Raspberry Pi OS through XWayland.
- A braille display check covers names, values, focus and signer states when release hardware
  includes a display.

A failure that blocks a core flow, hides transaction data, loses a signer state or creates
misleading security speech blocks the release. At least one regular VoiceOver user and one regular
Orca user complete the core flows before 1.0.

## 7. Phases

**Phase 1.** The toolkit lands the retained tree, stable IDs, keyboard commands, focus rendering, OS
text scaling, reduced-motion inputs, text interfaces, virtual-table semantics, live events and
headless tests.

The macOS NSAccessibility bridge lands alongside the phase 1 widgets rather than waiting for a later
phase. It covers custom elements, focus, hit testing, actions, text, tables, geometry conversion,
value notifications and announcements. A VoiceOver walkthrough of the fake-data signing demo gates
phase 1 completion.

**Phases 2 to 5.** Each new wallet screen extends the tree, macOS bridge and tests in the same
change. Signer transports add fixed announcement templates and security-review fixtures when their
real protocol lands. An inaccessible widget cannot merge with a deferred accessibility ticket.

A small AT-SPI registration and object-navigation spike validates the Linux design before phase 2.
The spike does not replace the complete Linux bridge.

**Phase 6.** The full Linux bridge lands with the X11 port and Raspberry Pi build. It registers on
the accessibility bus and implements the required Accessible, Component, Action, Value, Text,
EditableText, Table, TableCell and Selection interfaces.

The Linux bridge maps live properties and text changes for Orca, including the announcement
mechanism available on each supported AT-SPI version. All saved screen fixtures and keyboard walks
run against the bridge before phase 6 completion.

**Phase 7.** Accessibility work consists of cross-platform hardening, external user testing and
dark-mode contrast review. Search, CSV and any other new widgets still ship with complete semantics
in their own changes.

**Release.** macOS and Linux 1.0 require passing snapshot, keyboard and bridge suites, passing
manual VoiceOver and Orca checklists, accessible transaction review, compliant contrast and no
unresolved core-flow accessibility defect.

The later Win32 release requires its own UI Automation bridge before Windows support ships. Windows
accessibility does not delay the macOS and Linux 1.0 release unless the platform scope changes.

## 8. Open questions

1. **Bridge scope.** Custom NSAccessibility and AT-SPI support carries the largest schedule risk,
   especially for virtual tables, editable text and live speech. Early thin bridges reduce
   uncertainty. The release policy needs confirmation that 1.0 slips rather than shipping
   inaccessible signing or transaction review.
2. **Trust.** Manufacturers may expose different transaction details and signing responses. The
   wallet must keep request data separate from signer-confirmed facts. The project still needs to
   settle the exact `Signed` definition and the minimum signer-screen detail required for supported
   devices.
3. **Text.** The custom rasterizer, IME and accessibility text offsets create a substantial
   correctness risk. Complex-script rendering and grapheme navigation need early fixtures. Version
   1.0 still needs a fixed list of supported scripts, languages and the minimum macOS version.
4. **Linux.** AT-SPI and Orca behaviour varies across distributions, desktops and XWayland sessions.
   A single generic Linux claim would hide failures. The project needs a small support matrix naming
   specific distributions, desktop versions and Raspberry Pi OS releases.
5. **Unicode.** Control escaping cannot prevent lookalike signer names or labels. Full identifiers
   and code-point inspection reduce ambiguity without solving every spoof. Whether signer nicknames
   remain arbitrary Unicode or pair with a restricted local alias alongside the original label
   remains undecided.
6. **Fallbacks.** X11 has no consistent desktop API for text scaling and reduced motion. Automatic
   behaviour can therefore differ between desktops. Whether the documented wallet settings serve as
   fallbacks on Linux without weakening macOS behaviour needs final approval.
7. **Testing.** Snapshot tests cannot reveal bridge timing, speech order or screen-reader
   interaction defects. Regular users can find problems that developer checklists miss. External
   VoiceOver and Orca testing needs to be scheduled before the release candidate.
8. **Palette.** Glacier requires navy boundaries on white, and the selected green and amber values
   change the unfinished visual palette. These changes are necessary for the measured ratios. The
   exact colours, selection border and status-symbol treatment still need final approval.
