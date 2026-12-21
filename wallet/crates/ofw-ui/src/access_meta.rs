//! This module holds table metadata, set metadata and live-region announcement types.

/// This limit caps untrusted arguments interpolated into live speech templates.
pub const MAX_LIVE_ARG_CHARS: usize = 80;

/// `SortDirection` records the active sort order on a table column header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortDirection {
    /// Values ascend from top to bottom.
    Ascending,
    /// Values descend from top to bottom.
    Descending,
}

impl SortDirection {
    /// `as_str` returns the canonical JSON name for the sort direction.
    pub const fn as_str(self) -> &'static str {
        match self {
            SortDirection::Ascending => "ascending",
            SortDirection::Descending => "descending",
        }
    }
}

/// `TableInfo` stores full logical dimensions, zero-based internal indices, spans and sort order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableInfo {
    /// This field holds the total logical row count in the table model.
    pub rows: usize,
    /// This field holds the total logical column count in the table model.
    pub cols: usize,
    /// This optional field holds the zero-based logical row index for a row or cell.
    pub row: Option<usize>,
    /// This optional field holds the zero-based logical column index for a header or cell.
    pub col: Option<usize>,
    /// This field holds the number of logical rows spanned by this cell.
    pub row_span: usize,
    /// This field holds the number of logical columns spanned by this cell.
    pub col_span: usize,
    /// This optional field holds the active sort order on a column header.
    pub sort: Option<SortDirection>,
}

impl TableInfo {
    /// `spoken_row` returns the one-based spoken row index, when present.
    pub const fn spoken_row(&self) -> Option<usize> {
        match self.row {
            Some(row) => row.checked_add(1),
            None => None,
        }
    }

    /// `spoken_col` returns the one-based spoken column index, when present.
    pub const fn spoken_col(&self) -> Option<usize> {
        match self.col {
            Some(col) => col.checked_add(1),
            None => None,
        }
    }
}

/// `SetInfo` carries one-based position and total set size for list items, rows and options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetInfo {
    /// This field holds the one-based item position within the logical set.
    pub position: usize,
    /// This field holds the total number of items in the logical set.
    pub size: usize,
}

/// `Politeness` configures how urgently a live region speaks updates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Politeness {
    /// Live speech stays disabled.
    #[default]
    Off,
    /// Updates speak when the screen reader pauses.
    Polite,
    /// Updates interrupt ongoing speech for blocking errors or security warnings.
    Assertive,
}

impl Politeness {
    /// `as_str` returns the canonical schema name for the politeness setting.
    pub const fn as_str(self) -> &'static str {
        match self {
            Politeness::Off => "off",
            Politeness::Polite => "polite",
            Politeness::Assertive => "assertive",
        }
    }
}

/// `LiveRelevant` selects which mutations inside a live region generate speech.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveRelevant {
    /// Newly added descendants trigger speech.
    pub additions: bool,
    /// Removed descendants trigger speech.
    pub removals: bool,
    /// Text changes trigger speech.
    pub text: bool,
}

impl Default for LiveRelevant {
    fn default() -> LiveRelevant {
        LiveRelevant {
            additions: true,
            removals: false,
            text: true,
        }
    }
}

/// `LiveRegion` holds node-level live region settings for status indicators.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LiveRegion {
    /// This setting controls speech urgency for updates.
    pub politeness: Politeness,
    /// This flag requests announcing the whole region rather than only the changed child.
    pub atomic: bool,
    /// This mask chooses which mutation kinds trigger live speech.
    pub relevant: LiveRelevant,
}

/// `Priority` sets the delivery urgency of a spoken [`Announcement`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Priority {
    /// Routine status updates wait for a speech pause.
    Polite,
    /// Blocking errors, wrong-network alerts and security warnings interrupt speech.
    Assertive,
}

impl Priority {
    /// `as_str` returns the canonical schema name for the priority level.
    pub const fn as_str(self) -> &'static str {
        match self {
            Priority::Polite => "polite",
            Priority::Assertive => "assertive",
        }
    }
}

/// `Announcement` is a spoken payload built from fixed wallet templates with sanitized arguments.
/// A secure field's announcements must never contain the field's contents.
#[derive(Clone, PartialEq, Eq)]
pub struct Announcement {
    /// This text is spoken by the platform accessibility bridge.
    pub text: crate::A11yText,
    /// This urgency level governs speech interruption.
    pub priority: Priority,
}

impl Announcement {
    /// `polite` builds a routine spoken announcement.
    pub fn polite(text: impl Into<crate::A11yText>) -> Announcement {
        Announcement {
            text: text.into(),
            priority: Priority::Polite,
        }
    }

    /// `assertive` builds a high-priority spoken announcement.
    pub fn assertive(text: impl Into<crate::A11yText>) -> Announcement {
        Announcement {
            text: text.into(),
            priority: Priority::Assertive,
        }
    }
}

/// `sanitize_live_arg` renders an untrusted value safe and bounded for live speech templates.
pub fn sanitize_live_arg(text: &str) -> crate::A11yText {
    crate::access_escape::a11y_name("", text, MAX_LIVE_ARG_CHARS)
}
