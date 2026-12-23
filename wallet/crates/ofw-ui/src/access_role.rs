//! This module defines the 34 accessibility roles and structured [`A11yValue`] readings.

/// `Role` names the semantic kind of an accessibility node across all 34 toolkit roles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// This role marks the root application window.
    Window,
    /// This role marks a navigation landmark such as the side rail.
    Navigation,
    /// This role marks the primary content landmark.
    Main,
    /// This role marks the banner header landmark.
    Header,
    /// This role marks the status bar landmark.
    StatusBar,
    /// This role marks a named semantic group such as a signer tile or diagram section.
    Group,
    /// This role marks a modal or non-modal dialog container.
    Dialog,
    /// This role marks a blocking alert dialog container.
    AlertDialog,
    /// This role marks a section or page heading.
    Heading,
    /// This role marks static readable text.
    Text,
    /// This role marks an interactive hyperlink.
    Link,
    /// This role marks a meaningful graphic such as a QR code.
    Image,
    /// This role marks a structural separator.
    Separator,
    /// This role marks an action button.
    Button,
    /// This role marks a toggleable check box.
    CheckBox,
    /// This role marks a mutually exclusive radio button.
    RadioButton,
    /// This role marks a selection combo box.
    ComboBox,
    /// This role marks an editable text field.
    TextField,
    /// This role marks an editable password or secret entry field.
    SecureTextField,
    /// This role marks an editable search input field.
    SearchField,
    /// This role marks a bounded numeric slider.
    Slider,
    /// This role marks a numeric spin button.
    SpinButton,
    /// This role marks a determinate or indeterminate progress bar.
    ProgressBar,
    /// This role marks a pop-up or nested menu container.
    Menu,
    /// This role marks a standard menu item.
    MenuItem,
    /// This role marks a checkable menu item.
    CheckMenuItem,
    /// This role marks a radio menu item.
    RadioMenuItem,
    /// This role marks a vertical or horizontal list container.
    List,
    /// This role marks an item within a list container.
    ListItem,
    /// This role marks a structured data table.
    Table,
    /// This role marks a logical row within a table.
    Row,
    /// This role marks a column header cell within a table.
    ColumnHeader,
    /// This role marks a row header cell within a table.
    RowHeader,
    /// This role marks a data cell within a table row.
    Cell,
}

const ROLE_NAMES: [(Role, &str); 34] = [
    (Role::Window, "Window"),
    (Role::Navigation, "Navigation"),
    (Role::Main, "Main"),
    (Role::Header, "Header"),
    (Role::StatusBar, "StatusBar"),
    (Role::Group, "Group"),
    (Role::Dialog, "Dialog"),
    (Role::AlertDialog, "AlertDialog"),
    (Role::Heading, "Heading"),
    (Role::Text, "Text"),
    (Role::Link, "Link"),
    (Role::Image, "Image"),
    (Role::Separator, "Separator"),
    (Role::Button, "Button"),
    (Role::CheckBox, "CheckBox"),
    (Role::RadioButton, "RadioButton"),
    (Role::ComboBox, "ComboBox"),
    (Role::TextField, "TextField"),
    (Role::SecureTextField, "SecureTextField"),
    (Role::SearchField, "SearchField"),
    (Role::Slider, "Slider"),
    (Role::SpinButton, "SpinButton"),
    (Role::ProgressBar, "ProgressBar"),
    (Role::Menu, "Menu"),
    (Role::MenuItem, "MenuItem"),
    (Role::CheckMenuItem, "CheckMenuItem"),
    (Role::RadioMenuItem, "RadioMenuItem"),
    (Role::List, "List"),
    (Role::ListItem, "ListItem"),
    (Role::Table, "Table"),
    (Role::Row, "Row"),
    (Role::ColumnHeader, "ColumnHeader"),
    (Role::RowHeader, "RowHeader"),
    (Role::Cell, "Cell"),
];

impl Role {
    /// This array lists every accessibility role in schema order.
    pub const ALL: [Role; 34] = [
        Role::Window,
        Role::Navigation,
        Role::Main,
        Role::Header,
        Role::StatusBar,
        Role::Group,
        Role::Dialog,
        Role::AlertDialog,
        Role::Heading,
        Role::Text,
        Role::Link,
        Role::Image,
        Role::Separator,
        Role::Button,
        Role::CheckBox,
        Role::RadioButton,
        Role::ComboBox,
        Role::TextField,
        Role::SecureTextField,
        Role::SearchField,
        Role::Slider,
        Role::SpinButton,
        Role::ProgressBar,
        Role::Menu,
        Role::MenuItem,
        Role::CheckMenuItem,
        Role::RadioMenuItem,
        Role::List,
        Role::ListItem,
        Role::Table,
        Role::Row,
        Role::ColumnHeader,
        Role::RowHeader,
        Role::Cell,
    ];

    /// `as_str` returns the canonical schema name for the role.
    pub const fn as_str(self) -> &'static str {
        ROLE_NAMES[self as usize].1
    }
}

/// `A11yValue` holds the structured accessible value of a node.
///
/// Bitcoin amounts, block heights and signature counts use [`A11yValue::Int`] with exact readable
/// text rather than floating-point numbers. Unknown numeric data stores `None` with `"Unknown"`.
/// The debug form of [`A11yValue::Text`] prints `..` in place of the text.
#[derive(Clone, PartialEq)]
pub enum A11yValue {
    /// This variant carries a plain textual value.
    Text(crate::A11yText),
    /// This variant carries an exact integer paired with formatted spoken text.
    Int {
        /// This optional integer holds exact units such as satoshis, or `None` when unknown.
        value: Option<i64>,
        /// This text gives the exact human-readable form.
        text: crate::A11yText,
    },
    /// This variant carries a boolean control value.
    Bool(bool),
    /// This variant carries a bounded numeric range paired with readable text.
    Range {
        /// This optional number holds the current reading, or `None` when unknown.
        value: Option<f64>,
        /// This is the lower bound of the range.
        min: f64,
        /// This is the upper bound of the range.
        max: f64,
        /// This is the step increment for adjustments.
        step: f64,
        /// This text gives the human-readable equivalent.
        text: crate::A11yText,
    },
}

impl A11yValue {
    /// `int` constructs a known exact integer value with its readable text.
    pub fn int(value: i64, text: impl Into<crate::A11yText>) -> A11yValue {
        A11yValue::Int {
            value: Some(value),
            text: text.into(),
        }
    }

    /// `unknown_int` constructs an unknown integer value carrying `"Unknown"` text.
    pub fn unknown_int() -> A11yValue {
        A11yValue::Int {
            value: None,
            text: "Unknown".into(),
        }
    }
}
