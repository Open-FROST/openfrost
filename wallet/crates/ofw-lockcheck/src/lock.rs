//! This module reads `Cargo.lock`, and accepts only the subset of TOML that Cargo writes.

use std::fmt;

/// This is the table that holds one package.
const PACKAGE_TABLE: &str = "[[package]]";

/// These are the other tables Cargo writes in a lockfile. Their entries are never built.
const OTHER_TABLES: [&str; 2] = ["[metadata]", "[[patch.unused]]"];

/// This is one `[[package]]` table from a `Cargo.lock`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    /// This is the crate's name.
    pub name: String,
    /// This is the crate's exact version.
    pub version: String,
    /// This is where the crate comes from, such as crates.io or a git repository. Workspace
    /// members and other path dependencies have no source.
    pub source: Option<String>,
}

/// This is why a `Cargo.lock` couldn't be read. Lines count from 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockError {
    /// The line isn't one Cargo writes, such as a key Cargo never writes or a value in another
    /// form.
    BadLine {
        /// This is the line's number.
        line: usize,
    },
    /// The line starts a table the parser doesn't accept. Cargo writes no such table in lockfile
    /// formats 3 and 4.
    UnknownTable {
        /// This is the line's number.
        line: usize,
    },
    /// A package sets one field twice.
    DuplicateField {
        /// This is the second line that sets the field.
        line: usize,
        /// This is the field's key.
        field: &'static str,
    },
    /// A package has no name or no version.
    MissingField {
        /// This is the line of the package's `[[package]]` header.
        line: usize,
        /// This is the missing field's key.
        field: &'static str,
    },
    /// A package is replaced through `[replace]`, which builds other code under its name and
    /// version, such as a workspace member. The wallet uses no `[replace]`.
    Replaced {
        /// This is the line of the `replace` key.
        line: usize,
    },
}

impl fmt::Display for LockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadLine { line } => write!(f, "line {line} isn't a line Cargo writes"),
            Self::UnknownTable { line } => {
                write!(f, "line {line} starts a table the check doesn't accept")
            }
            Self::DuplicateField { line, field } => {
                write!(f, "line {line} sets `{field}` a second time")
            }
            Self::MissingField { line, field } => {
                write!(f, "the package at line {line} has no `{field}`")
            }
            Self::Replaced { line } => {
                write!(
                    f,
                    "line {line} replaces a package, which the wallet doesn't allow"
                )
            }
        }
    }
}

impl std::error::Error for LockError {}

/// `packages` reads every package from a `Cargo.lock`, in Cargo's order.
pub fn packages(lock: &str) -> Result<Vec<Package>, LockError> {
    let mut found = Vec::new();
    let mut table = Table::Top;
    for (index, text) in lock.lines().enumerate() {
        let line = index + 1;
        if text.trim_start().starts_with('[') {
            if let Table::Package(draft) = table {
                found.push(draft.finish()?);
            }
            table = Table::open(text.trim(), line)?;
        } else {
            table.read(text, line)?;
        }
    }
    if let Table::Package(draft) = table {
        found.push(draft.finish()?);
    }
    Ok(found)
}

/// This is the kind of table the parser is reading.
enum Table {
    /// The parser is reading the lines before the first table.
    Top,
    /// The parser is reading a `[[package]]` table.
    Package(Draft),
    /// The parser is reading a table whose entries are never built.
    Other,
}

impl Table {
    fn open(header: &str, line: usize) -> Result<Self, LockError> {
        if header == PACKAGE_TABLE {
            Ok(Self::Package(Draft::new(line)))
        } else if OTHER_TABLES.contains(&header) {
            Ok(Self::Other)
        } else {
            Err(LockError::UnknownTable { line })
        }
    }

    fn read(&mut self, text: &str, line: usize) -> Result<(), LockError> {
        match self {
            Self::Top => read_top(text, line),
            Self::Package(draft) => draft.read(text, line),
            Self::Other => Ok(()),
        }
    }
}

/// This reads a line before the first table, where Cargo writes only comments and the format's
/// version.
fn read_top(text: &str, line: usize) -> Result<(), LockError> {
    let is_version = text
        .strip_prefix("version = ")
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()));
    if text.is_empty() || text.starts_with('#') || is_version {
        Ok(())
    } else {
        Err(LockError::BadLine { line })
    }
}

/// This is a package whose table is still being read.
struct Draft {
    line: usize,
    name: Option<String>,
    version: Option<String>,
    source: Option<String>,
    /// This is the line of the `dependencies` array, while the array is open.
    open_array: Option<usize>,
}

impl Draft {
    fn new(line: usize) -> Self {
        Self {
            line,
            name: None,
            version: None,
            source: None,
            open_array: None,
        }
    }

    /// This reads one line of the table. Cargo writes six keys in a package, each with one form
    /// of value, and any other key or form could hide a field from this parser, such as a
    /// multi-line string that holds a table header.
    fn read(&mut self, text: &str, line: usize) -> Result<(), LockError> {
        if self.open_array.is_some() {
            return self.read_array(text, line);
        }
        if text.is_empty() {
            return Ok(());
        }
        let bad = LockError::BadLine { line };
        let (key, value) = text.split_once(" = ").ok_or(bad.clone())?;
        match key {
            "name" => set(&mut self.name, "name", value, line),
            "version" => set(&mut self.version, "version", value, line),
            "source" => set(&mut self.source, "source", value, line),
            "checksum" => plain_string(value).map(drop).ok_or(bad),
            "replace" => Err(LockError::Replaced { line }),
            "dependencies" if value == "[" => {
                self.open_array = Some(line);
                Ok(())
            }
            _ => Err(bad),
        }
    }

    /// This reads one line of the `dependencies` array. Cargo writes each item as ` "item",` and
    /// closes the array with `]`.
    fn read_array(&mut self, text: &str, line: usize) -> Result<(), LockError> {
        if text == "]" {
            self.open_array = None;
            return Ok(());
        }
        let item = text
            .strip_prefix(' ')
            .and_then(|item| item.strip_suffix(','));
        match item.and_then(plain_string) {
            Some(_) => Ok(()),
            None => Err(LockError::BadLine { line }),
        }
    }

    fn finish(self) -> Result<Package, LockError> {
        if let Some(line) = self.open_array {
            return Err(LockError::BadLine { line });
        }
        let line = self.line;
        let missing = |field| LockError::MissingField { line, field };
        Ok(Package {
            name: self.name.ok_or_else(|| missing("name"))?,
            version: self.version.ok_or_else(|| missing("version"))?,
            source: self.source,
        })
    }
}

/// This sets one field of a package, once.
fn set(
    slot: &mut Option<String>,
    field: &'static str,
    value: &str,
    line: usize,
) -> Result<(), LockError> {
    if slot.is_some() {
        return Err(LockError::DuplicateField { line, field });
    }
    *slot = Some(plain_string(value).ok_or(LockError::BadLine { line })?);
    Ok(())
}

/// This reads a quoted TOML string with no escapes, the only kind of string Cargo writes in a
/// package.
fn plain_string(value: &str) -> Option<String> {
    let inner = value.strip_prefix('"')?.strip_suffix('"')?;
    let plain =
        !inner.is_empty() && !inner.contains(['"', '\\']) && !inner.contains(char::is_control);
    plain.then(|| inner.to_string())
}
