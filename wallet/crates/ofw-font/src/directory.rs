//! This module reads a font's table directory, which says where each table lies.

use crate::bytes::Bytes;
use crate::parse::{need, FontError};

const TRUETYPE: u32 = 0x0001_0000;
const APPLE_TRUETYPE: u32 = u32::from_be_bytes(*b"true");
const CFF: u32 = u32::from_be_bytes(*b"OTTO");
const COLLECTION: u32 = u32::from_be_bytes(*b"ttcf");
/// The directory's header is 12 bytes, and each table record after it is 16.
const DIRECTORY: usize = 12;
const RECORD: usize = 16;

/// `Directory` finds a font's tables by their tags.
pub(crate) struct Directory<'a> {
    data: Bytes<'a>,
    count: usize,
}

impl<'a> Directory<'a> {
    /// `read` checks the font's version and that every table lies within the data.
    pub(crate) fn read(data: Bytes<'a>) -> Result<Directory<'a>, FontError> {
        match need(data.u32(0))? {
            TRUETYPE | APPLE_TRUETYPE => {}
            CFF => return Err(FontError::Unsupported("CFF outlines")),
            COLLECTION => return Err(FontError::Unsupported("font collections")),
            _ => return Err(FontError::Invalid("sfnt version")),
        }
        let count = usize::from(need(data.u16(4))?);
        let directory = Directory { data, count };
        for index in 0..count {
            directory.record(index)?;
        }
        Ok(directory)
    }

    /// `record` gives the tag and the data of one table.
    fn record(&self, index: usize) -> Result<(&'a [u8], Bytes<'a>), FontError> {
        let at = DIRECTORY + index * RECORD;
        let tag = need(self.data.slice(at, 4))?.raw();
        let offset = need(self.data.u32(at + 8))? as usize;
        let len = need(self.data.u32(at + 12))? as usize;
        Ok((tag, need(self.data.slice(offset, len))?))
    }

    pub(crate) fn find(&self, tag: &str) -> Option<Bytes<'a>> {
        (0..self.count).find_map(|index| match self.record(index) {
            Ok((found, table)) if found == tag.as_bytes() => Some(table),
            _ => None,
        })
    }

    pub(crate) fn require(&self, tag: &'static str) -> Result<Bytes<'a>, FontError> {
        self.find(tag).ok_or(FontError::MissingTable(tag))
    }
}
