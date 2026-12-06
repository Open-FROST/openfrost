//! Shared payload generators and raw UR/CBOR/Bytewords forging helpers for `ofw_qr::ur` tests.

#![allow(dead_code)]

use ofw_qr::ur::UrType;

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

/// Generates a deterministic non-trivial byte pattern of `len` bytes seeded by `tag`.
pub fn make_payload(len: usize, tag: u8) -> Vec<u8> {
    (0..len)
        .map(|i| ((i.wrapping_mul(37) ^ (i >> 3) ^ usize::from(tag).wrapping_mul(53)) & 0xff) as u8)
        .collect()
}

pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

pub fn encode_bytewords_minimal(data: &[u8]) -> String {
    let checksum = crc32(data).to_be_bytes();
    let mut out = String::with_capacity((data.len() + 4) * 2);
    for &byte in data.iter().chain(checksum.iter()) {
        let base = usize::from(byte) * 4;
        out.push(char::from(WORDS[base].to_ascii_uppercase()));
        out.push(char::from(WORDS[base + 3].to_ascii_uppercase()));
    }
    out
}

pub fn cbor_uint(out: &mut Vec<u8>, value: u64) {
    encode_cbor_head(out, 0, value);
}

pub fn cbor_bytes(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 5);
    encode_cbor_head(&mut out, 2, payload.len() as u64);
    out.extend_from_slice(payload);
    out
}

fn encode_cbor_head(out: &mut Vec<u8>, major: u8, value: u64) {
    let prefix = major << 5;
    if value <= 23 {
        out.push(prefix | (value as u8));
    } else if value <= u64::from(u8::MAX) {
        out.push(prefix | 24);
        out.push(value as u8);
    } else if value <= u64::from(u16::MAX) {
        out.push(prefix | 25);
        out.extend_from_slice(&(value as u16).to_be_bytes());
    } else if value <= u64::from(u32::MAX) {
        out.push(prefix | 26);
        out.extend_from_slice(&(value as u32).to_be_bytes());
    } else {
        out.push(prefix | 27);
        out.extend_from_slice(&value.to_be_bytes());
    }
}

pub fn forge_single_ur(ur_type: UrType, raw_cbor: &[u8]) -> String {
    let body = encode_bytewords_minimal(raw_cbor);
    format!("UR:{}/{body}", ur_type.name().to_ascii_uppercase())
}

pub fn forge_multipart_cbor(
    seq_num: u32,
    seq_len: u32,
    message_len: u32,
    checksum: u32,
    data: &[u8],
) -> Vec<u8> {
    let mut cbor = Vec::new();
    cbor.push(0x85);
    cbor_uint(&mut cbor, u64::from(seq_num));
    cbor_uint(&mut cbor, u64::from(seq_len));
    cbor_uint(&mut cbor, u64::from(message_len));
    cbor_uint(&mut cbor, u64::from(checksum));
    encode_cbor_head(&mut cbor, 2, data.len() as u64);
    cbor.extend_from_slice(data);
    cbor
}

pub fn forge_multipart_ur(ur_type: UrType, text_seq: &str, raw_cbor: &[u8]) -> String {
    let body = encode_bytewords_minimal(raw_cbor);
    format!(
        "UR:{}/{text_seq}/{body}",
        ur_type.name().to_ascii_uppercase()
    )
}
