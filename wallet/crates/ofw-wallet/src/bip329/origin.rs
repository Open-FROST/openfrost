//! This module parses BIP-329 origins and writes them in one canonical spelling.
//!
//! BIP-329 defines an origin as an abbreviated output descriptor that keeps only key origin
//! information, such as `wpkh([d34db33f/84'/0'/0'])`. The supported forms are `pkh`, `wpkh`, and
//! `tr` around one key origin, and `multi` and `sortedmulti` with a threshold and key origins.
//! `sh` and `wsh` wrap those forms where BIP-381 and BIP-382 allow such nesting.
//!
//! The canonical spelling of `sortedmulti` sorts its key origins. A `sortedmulti` sorts its keys,
//! so every order of the same keys gives the same script and the same wallet. A `multi` keeps
//! its order, because the order of its keys changes the script.

use crate::WalletError;

/// Byte length of a hexadecimal BIP-32 key fingerprint.
const FINGERPRINT_HEX_LEN: usize = 8;

/// Most keys in a bare `multi` or `sortedmulti`, as BIP-383 allows at the top level.
const MAX_BARE_MULTI_KEYS: usize = 3;

/// Most compressed keys in `sh(multi(...))` within the 520-byte P2SH script limit.
const MAX_SH_MULTI_KEYS: usize = 15;

/// Most keys in a multisig inside `wsh`, the standardness limit.
const MAX_WSH_MULTI_KEYS: usize = 20;

/// First BIP-32 child number that needs the hardened marker.
const FIRST_HARDENED_INDEX: u32 = 1 << 31;

/// Parses `text` as an abbreviated descriptor origin and returns its canonical spelling.
///
/// The canonical spelling has a lowercase fingerprint, `'` for each hardened step, and child
/// numbers without leading zeros. Every other form returns [`WalletError::InvalidLabelRecord`].
pub(super) fn normalize_origin(text: &str) -> Result<String, WalletError> {
    let mut cursor = Cursor {
        rest: text,
        out: String::with_capacity(text.len()),
    };
    cursor.script(None)?;
    if !cursor.rest.is_empty() {
        return Err(WalletError::InvalidLabelRecord);
    }
    Ok(cursor.out)
}

/// This reads the origin text from left to right and writes the canonical spelling.
struct Cursor<'a> {
    rest: &'a str,
    out: String,
}

impl<'a> Cursor<'a> {
    /// Reads one script function that BIP-381, BIP-382, and BIP-386 allow inside `parent`.
    fn script(&mut self, parent: Option<&str>) -> Result<(), WalletError> {
        let name = self.take_while(|b| b.is_ascii_lowercase());
        if !allowed_inside(name, parent) {
            return Err(WalletError::InvalidLabelRecord);
        }
        self.out.push_str(name);
        self.expect(b'(')?;
        match name {
            "sh" | "wsh" => self.script(Some(name))?,
            "multi" | "sortedmulti" => {
                self.multi(max_multi_keys(parent), name == "sortedmulti")?;
            }
            _ => self.key_origin()?,
        }
        self.expect(b')')
    }

    /// Reads `k,[origin],[origin]...` with `1 <= k <= n <= max_keys`, and sorts the written key
    /// origins when `sorted` is true.
    fn multi(&mut self, max_keys: usize, sorted: bool) -> Result<(), WalletError> {
        let threshold = self.number()?;
        let keys_start = self.out.len();
        let mut keys = 0;
        while self.rest.starts_with(',') {
            self.expect(b',')?;
            self.key_origin()?;
            keys += 1;
        }
        if sorted {
            self.sort_key_origins(keys_start);
        }
        let valid = threshold >= 1 && threshold as usize <= keys && keys <= max_keys;
        valid.then_some(()).ok_or(WalletError::InvalidLabelRecord)
    }

    /// Sorts the canonical key origins written since `start`, each with its leading comma.
    ///
    /// A key origin holds no comma, so each comma starts the next key origin.
    fn sort_key_origins(&mut self, start: usize) {
        let written = self.out.split_off(start);
        let mut origins: Vec<&str> = written.split(',').skip(1).collect();
        origins.sort_unstable();
        for origin in origins {
            self.out.push(',');
            self.out.push_str(origin);
        }
    }

    /// Reads `[fingerprint/step/step...]`, where a step is a child number with `'` or `h`.
    fn key_origin(&mut self) -> Result<(), WalletError> {
        self.expect(b'[')?;
        let fingerprint = self.take_while(|b| b.is_ascii_hexdigit());
        if fingerprint.len() != FINGERPRINT_HEX_LEN {
            return Err(WalletError::InvalidLabelRecord);
        }
        self.out.push_str(&fingerprint.to_ascii_lowercase());
        while self.rest.starts_with('/') {
            self.expect(b'/')?;
            if self.number()? >= FIRST_HARDENED_INDEX {
                return Err(WalletError::InvalidLabelRecord);
            }
            if self.rest.starts_with(['\'', 'h']) {
                self.rest = &self.rest[1..];
                self.out.push('\'');
            }
        }
        self.expect(b']')
    }

    /// Reads a decimal number and writes it without leading zeros.
    fn number(&mut self) -> Result<u32, WalletError> {
        let digits = self.take_while(|b| b.is_ascii_digit());
        let value: u32 = digits
            .parse()
            .map_err(|_| WalletError::InvalidLabelRecord)?;
        self.out.push_str(&value.to_string());
        Ok(value)
    }

    fn take_while(&mut self, keep: impl Fn(u8) -> bool) -> &'a str {
        let end = self
            .rest
            .bytes()
            .position(|b| !keep(b))
            .unwrap_or(self.rest.len());
        let (head, tail) = self.rest.split_at(end);
        self.rest = tail;
        head
    }

    fn expect(&mut self, byte: u8) -> Result<(), WalletError> {
        let rest = self.rest.strip_prefix(char::from(byte));
        self.rest = rest.ok_or(WalletError::InvalidLabelRecord)?;
        self.out.push(char::from(byte));
        Ok(())
    }
}

/// Returns the most multisig keys that a script directly inside `parent` may hold.
fn max_multi_keys(parent: Option<&str>) -> usize {
    match parent {
        None => MAX_BARE_MULTI_KEYS,
        Some("sh") => MAX_SH_MULTI_KEYS,
        Some(_) => MAX_WSH_MULTI_KEYS,
    }
}

/// Reports whether the script function `name` may appear inside `parent`.
fn allowed_inside(name: &str, parent: Option<&str>) -> bool {
    match name {
        "sh" | "tr" => parent.is_none(),
        "wsh" | "wpkh" => matches!(parent, None | Some("sh")),
        "pkh" | "multi" | "sortedmulti" => true,
        _ => false,
    }
}
