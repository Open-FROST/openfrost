//! Minimal Bytewords encoding and decoding (BCR-2020-012).

use super::crc32::crc32;
use super::UrError;

/// The 256 four-letter Bytewords from BCR-2020-012 in byte order.
const WORDS: &[u8] = concat!(
    "ableacidalsoapexaquaarchatomauntawayaxisbackbaldbarnbeltbetabias",
    "bluebodybragbrewbulbbuzzcalmcashcatschefcityclawcodecolacookcost",
    "cruxcurlcuspcyandarkdatadaysdelidicedietdoordowndrawdropdrumdull",
    "dutyeacheasyechoedgeepicevenexamexiteyesfactfairfernfigsfilmfish",
    "fizzflapflewfluxfoxyfreefrogfuelfundgalagamegeargemsgiftgirlglow",
    "goodgraygrimgurugushgyrohalfhanghardhawkheathelphighhillholyhope",
    "hornhutsicedideaidleinchinkyintoirisironitemjadejazzjoinjoltjowl",
    "judojugsjumpjunkjurykeepkenokeptkeyskickkilnkingkitekiwiknoblamb",
    "lavalazyleaflegsliarlimplionlistlogoloudloveluaulucklungmainmany",
    "mathmazememomenumeowmildmintmissmonknailnavyneednewsnextnoonnote",
    "numbobeyoboeomitonyxopenovalowlspaidpartpeckplaypluspoempoolpose",
    "puffpumapurrquadquizraceramprealredorichroadrockroofrubyruinruns",
    "rustsafesagascarsetssilkskewslotsoapsolosongstubsurfswantacotask",
    "taxitenttiedtimetinytoiltombtoystriptunatwinuglyundouniturgeuser",
    "vastveryvetovialvibeviewvisavoidvowswallwandwarmwaspwavewaxywebs",
    "whatwhenwhizwolfworkyankyawnyellyogayurtzapszerozestzinczonezoom",
)
.as_bytes();

const LETTER_COUNT: usize = 26;
const TABLE_LEN: usize = LETTER_COUNT * LETTER_COUNT;
const INVALID_WORD: i16 = -1;
const CHECKSUM_LEN: usize = 4;
const MIN_DECODED_BYTES: usize = CHECKSUM_LEN + 1;

const _: () = assert!(WORDS.len() == 256 * 4);

const fn build_encode_table() -> [[u8; 2]; 256] {
    let mut table = [[0u8; 2]; 256];
    let mut byte = 0usize;
    while byte < 256 {
        let base = byte * 4;
        table[byte] = [WORDS[base], WORDS[base + 3]];
        byte += 1;
    }
    table
}

const fn build_decode_table() -> [i16; TABLE_LEN] {
    let mut table = [INVALID_WORD; TABLE_LEN];
    let mut byte = 0usize;
    while byte < 256 {
        let base = byte * 4;
        let first = (WORDS[base] - b'a') as usize;
        let last = (WORDS[base + 3] - b'a') as usize;
        table[last * LETTER_COUNT + first] = byte as i16;
        byte += 1;
    }
    table
}

const ENCODE_MINIMAL: [[u8; 2]; 256] = build_encode_table();
const DECODE_MINIMAL: [i16; TABLE_LEN] = build_decode_table();

/// Appends uppercase minimal Bytewords for `data` followed by its big-endian CRC-32.
pub(super) fn push_minimal_upper(out: &mut String, data: &[u8]) {
    let checksum = crc32(data).to_be_bytes();
    out.reserve((data.len() + CHECKSUM_LEN) * 2);
    for &byte in data.iter().chain(checksum.iter()) {
        let pair = ENCODE_MINIMAL[usize::from(byte)];
        out.push(char::from(pair[0].to_ascii_uppercase()));
        out.push(char::from(pair[1].to_ascii_uppercase()));
    }
}

/// Encodes `data` and its big-endian CRC-32 as lowercase minimal Bytewords.
#[cfg(test)]
pub(super) fn encode_minimal(data: &[u8]) -> String {
    let checksum = crc32(data).to_be_bytes();
    let mut out = String::with_capacity((data.len() + CHECKSUM_LEN) * 2);
    for &byte in data.iter().chain(checksum.iter()) {
        let pair = ENCODE_MINIMAL[usize::from(byte)];
        out.push(char::from(pair[0]));
        out.push(char::from(pair[1]));
    }
    out
}

fn decode_pair(first: u8, last: u8) -> Option<u8> {
    let first = first.to_ascii_lowercase();
    let last = last.to_ascii_lowercase();
    if !first.is_ascii_lowercase() || !last.is_ascii_lowercase() {
        return None;
    }
    let offset = usize::from(last - b'a') * LETTER_COUNT + usize::from(first - b'a');
    let value = *DECODE_MINIMAL.get(offset)?;
    u8::try_from(value).ok()
}

/// Decodes minimal Bytewords and verifies the trailing big-endian CRC-32.
pub(super) fn decode_minimal(input: &[u8]) -> Result<Vec<u8>, UrError> {
    if input.len() < MIN_DECODED_BYTES * 2 || !input.len().is_multiple_of(2) {
        return Err(UrError::Malformed);
    }
    let byte_len = input.len() / 2;
    let mut buf = Vec::with_capacity(byte_len);
    for pair in input.chunks_exact(2) {
        let byte = decode_pair(pair[0], pair[1]).ok_or(UrError::Malformed)?;
        buf.push(byte);
    }

    let body_len = byte_len - CHECKSUM_LEN;
    let (body, crc_slice) = buf.split_at(body_len);
    let expected = u32::from_be_bytes([crc_slice[0], crc_slice[1], crc_slice[2], crc_slice[3]]);
    if crc32(body) != expected {
        return Err(UrError::BadChecksum);
    }
    buf.truncate(body_len);
    Ok(buf)
}
