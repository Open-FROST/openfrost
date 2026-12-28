//! This crate holds the core of OpenFROST Wallet's GUI toolkit. It lays out widgets in logical
//! points, routes input and focus, paints into an [`ofw_raster::Canvas`] through
//! [`ofw_font::Font`] and [`ofw_font::GlyphCache`], and publishes an immutable accessibility tree
//! snapshot for screen readers and tests.
//!
//! Everything in this crate runs without a platform window so layout, focus, painting and
//! accessibility run headlessly in tests.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod access;
mod access_action;
mod access_builder;
mod access_diff;
mod access_diff_equal;
mod access_diff_text;
mod access_escape;
mod access_id;
mod access_json;
mod access_json_event;
mod access_meta;
mod access_reach;
mod access_record;
mod access_relations;
mod access_role;
mod access_state;
mod access_text;
mod access_tree;
mod access_validate;
mod action_scope;
mod app;
mod app_a11y;
mod app_a11y_gate;
mod app_dispatch;
mod app_focus;
mod app_keyboard;
mod app_overlay;
mod app_queues;
mod app_reach;
mod app_route;
mod app_seal;
mod app_secure;
mod event;
mod event_cx;
mod flex;
mod flex_axis;
mod focus;
mod fonts;
mod geometry;
mod json_writer;
mod layout;
mod menu_spec;
mod pointer_capture;
mod redact;
mod render;
mod theme;
mod viewport;
mod widget;
pub mod widgets;

pub use access::{
    sanitize_live_arg, A11yAction, A11yBuilder, A11yError, A11yEvent, A11yKey, A11yNode,
    A11yResult, A11ySnapshot, A11yValue, Actions, Announcement, CustomAction, LiveRegion,
    LiveRelevant, NodeId, NodeIdMap, Politeness, Priority, Relations, Role, SetInfo, SortDirection,
    States, TableInfo, TextAttributeRun, TextInfo, MAX_LIVE_ARG_CHARS,
};
pub use access_escape::{is_label_content, presentation_label, spoken_text, A11yText};
pub use app::{App, ImeText};
pub use event::{
    wipe_string, AppEffect, Cursor, Event, Handled, Key, MenuEntry, MenuSpec, Mods, MouseButton,
};
pub use focus::FocusManager;
pub use geometry::{Padding, Point, Rect, Size};
pub use layout::{Column, CrossAlign, Row};
pub use menu_spec::SubmenuSpec;
pub use ofw_font::{display_safe, Font, GlyphCache};
pub use ofw_raster::{Canvas, Color, Path};
pub use render::{Fonts, PaintCx};
pub use theme::{
    contrast_ratio, relative_luminance, FocusRingStyle, TextSizeAction, TextStyle, Theme,
    CORNER_RADIUS, DEFAULT_TARGET_SIZE, FOCUS_RING_WIDTH, FOCUS_SEPARATION_WIDTH, MIN_TARGET_SIZE,
    MIN_TEXT_CONTRAST, MIN_UI_CONTRAST,
};
pub use widget::{EventCx, LayoutCx, Widget};
pub use widgets::{
    checked_sum_sats, compute_fee, format_btc_sats, format_fee_rate_tenths, format_grouped_u64,
    sats_a11y_value, standard_assurance_warning, Assurance, BackendStatus, Button,
    ColumnWidthDialog, Dialog, DialogKind, Header, Label, LiveQueue, Menu, MenuCommandOut,
    MenuLayer, NetworkKind, RailItem, SecureTextField, SideRail, SignerInfo, SignerPresence,
    SignerStatusDot, SignerTile, SignerTileState, SignerTransport, StatusBar, TextField, TxDiagram,
    TxFee, TxInput, TxModel, TxOutput, WalletSpeech, WarningKind, MAX_A11Y_DETAIL_NODES,
    MAX_BTC_SATS, MAX_QUEUED_SPEECH, MAX_VISUAL_FLOW_NODES, SATS_PER_BTC,
};
