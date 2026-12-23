//! Exercise both import paths and the export of accepted packets.

#![no_main]
#![forbid(unsafe_code)]

use std::sync::OnceLock;

use bitcoin::absolute::LockTime;
use libfuzzer_sys::fuzz_target;
use ofw_psbt::{Export, Import, Reviewed, MAX_BASE64_BYTES, MAX_PSBT_BYTES};
use ofw_wallet::{DerivationState, WalletDescriptor, WalletNetwork, DEFAULT_GAP_LIMIT};

fn wallet() -> &'static DerivationState {
    static WALLET: OnceLock<DerivationState> = OnceLock::new();
    const ACCOUNT: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";
    WALLET.get_or_init(|| {
        let text = format!("tr([73c5da0a/86'/0'/0']{ACCOUNT}/<0;1>/*)");
        let descriptor =
            WalletDescriptor::parse(&text, WalletNetwork::Main).expect("BIP 86 fixture");
        DerivationState::new(descriptor, DEFAULT_GAP_LIMIT).expect("wallet cache")
    })
}

fn round_trip(reader: &Import<'_>, reviewed: Reviewed) {
    let export = Export::new(reviewed.psbt()).expect("accepted PSBT exports");
    assert!(export.bytes().len() <= MAX_PSBT_BYTES);
    let mut expected = reviewed.psbt().clone();
    expected.xpub.clear();
    let again = reader.parse(export.bytes()).expect("file round trip");
    assert_eq!(again.psbt(), &expected);
    assert_eq!(again.review().fee, reviewed.review().fee);
    let text = export.base64();
    assert!(text.len() <= MAX_BASE64_BYTES);
    let again = reader.parse_base64(&text).expect("clipboard round trip");
    assert_eq!(again.psbt(), &expected);
}

fuzz_target!(|data: &[u8]| {
    let reader = Import {
        wallet: wallet(),
        coins: &[],
        lock_time: LockTime::ZERO,
        history: &Default::default(),
        change: None,
    };
    if let Ok(reviewed) = reader.parse(data) {
        assert!(data.len() <= MAX_PSBT_BYTES);
        round_trip(&reader, reviewed);
    }
    if let Ok(text) = std::str::from_utf8(data) {
        if let Ok(reviewed) = reader.parse_base64(text) {
            assert!(text.len() <= MAX_BASE64_BYTES);
            round_trip(&reader, reviewed);
        }
    }
});
