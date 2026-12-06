//! CRC-32/ISO-HDLC checksums for Bytewords and fountain messages.

/// Reflected polynomial for CRC-32/ISO-HDLC (IEEE 802.3).
const CRC32_POLY: u32 = 0xedb8_8320;

const fn make_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut entry = 0usize;
    while entry < 256 {
        let mut crc = entry as u32;
        let mut bit = 0;
        while bit < 8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ CRC32_POLY;
            } else {
                crc >>= 1;
            }
            bit += 1;
        }
        table[entry] = crc;
        entry += 1;
    }
    table
}

const TABLE: [u32; 256] = make_table();

/// Computes the CRC-32/ISO-HDLC checksum over `bytes`.
pub(super) fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in bytes {
        let index = ((crc ^ u32::from(byte)) & 0xff) as usize;
        crc = (crc >> 8) ^ TABLE[index];
    }
    !crc
}
