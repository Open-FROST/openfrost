//! In-memory macOS EC P-256 `SecIdentityCreate` builder for offline Electrum TLS tests.

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_void;
use std::ptr::{self, NonNull};
use std::time::{SystemTime, UNIX_EPOCH};

use super::der_enc::{assemble_cert, encode_tbs, CertSpec};

type CfRef = *const c_void;
const K_CF_NUMBER_SINT32: isize = 3;

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFTypeArrayCallBacks: c_void;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    fn CFRelease(cf: CfRef);
    fn CFDataCreate(alloc: CfRef, bytes: *const u8, len: isize) -> CfRef;
    fn CFDataGetLength(data: CfRef) -> isize;
    fn CFDataGetBytePtr(data: CfRef) -> *const u8;
    fn CFNumberCreate(alloc: CfRef, kind: isize, val: *const c_void) -> CfRef;
    fn CFDictionaryCreate(
        alloc: CfRef,
        keys: *const CfRef,
        vals: *const CfRef,
        count: isize,
        key_cb: *const c_void,
        val_cb: *const c_void,
    ) -> CfRef;
    fn CFArrayCreate(alloc: CfRef, vals: *const CfRef, count: isize, cb: *const c_void) -> CfRef;
}

#[link(name = "Security", kind = "framework")]
extern "C" {
    static kSecAttrKeyType: CfRef;
    static kSecAttrKeyTypeECSECPrimeRandom: CfRef;
    static kSecAttrKeyClass: CfRef;
    static kSecAttrKeyClassPrivate: CfRef;
    static kSecAttrKeySizeInBits: CfRef;
    static kSecKeyAlgorithmECDSASignatureMessageX962SHA256: CfRef;
    fn SecKeyCreateWithData(data: CfRef, attrs: CfRef, err: *mut CfRef) -> CfRef;
    fn SecKeyCopyPublicKey(key: CfRef) -> CfRef;
    fn SecKeyCopyExternalRepresentation(key: CfRef, err: *mut CfRef) -> CfRef;
    fn SecKeyCreateSignature(key: CfRef, alg: CfRef, data: CfRef, err: *mut CfRef) -> CfRef;
    fn SecCertificateCreateWithData(alloc: CfRef, data: CfRef) -> CfRef;
    fn SecIdentityCreate(alloc: CfRef, cert: CfRef, priv_key: CfRef) -> CfRef;
}

/// Owned `+1` CoreFoundation object for test helpers.
pub struct TestCf(NonNull<c_void>);

// SAFETY: Test identities are immutable once constructed and move exclusively to one server thread.
unsafe impl Send for TestCf {}

impl TestCf {
    /// # Safety
    ///
    /// `ptr` must be null or a `+1` retained CoreFoundation object.
    pub unsafe fn from_owned(ptr: CfRef) -> Option<Self> {
        NonNull::new(ptr.cast_mut()).map(Self)
    }

    pub fn as_ptr(&self) -> CfRef {
        self.0.as_ptr().cast_const()
    }

    pub fn as_mut_ptr(&self) -> *mut c_void {
        self.0.as_ptr()
    }
}

impl Drop for TestCf {
    fn drop(&mut self) {
        // SAFETY: `self.0` holds a `+1` retained CoreFoundation object owned by this wrapper.
        unsafe { CFRelease(self.as_ptr()) };
    }
}

/// Holds a DER leaf certificate and an in-memory `CFArray` for `SSLSetCertificate`.
pub struct ServerIdentity {
    pub leaf_der: Vec<u8>,
    pub cert_array: TestCf,
}

/// Returns current Unix epoch seconds.
pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after Unix epoch")
        .as_secs()
}

/// Builds a 10-year `CA:TRUE` self-signed Electrum identity in memory without touching Keychain.
pub fn make_electrum_self_signed(key_bytes: &[u8; 97], serial: u8, now: u64) -> ServerIdentity {
    let key = import_p256_private_key(key_bytes);
    let pub_bytes = export_public_point(&key);
    let tbs = encode_tbs(
        &pub_bytes,
        &CertSpec {
            serial,
            cn: "electrum.local",
            not_before: now.saturating_sub(86_400),
            not_after: now + 10 * 365 * 86_400,
            dns_san: "electrum.local",
            ipv4_san: [127, 0, 0, 1],
        },
    );
    let der = sign_tbs(&key, tbs);
    wrap_identity(der, &key)
}

fn wrap_identity(leaf_der: Vec<u8>, key: &TestCf) -> ServerIdentity {
    let leaf_cf = cert_from_der(&leaf_der);
    // SAFETY: `leaf_cf` and `key` are matching in-memory certificate and private key objects.
    let identity = unsafe {
        TestCf::from_owned(SecIdentityCreate(
            ptr::null(),
            leaf_cf.as_ptr(),
            key.as_ptr(),
        ))
    }
    .expect("SecIdentityCreate");
    let ptrs = [identity.as_ptr()];
    // SAFETY: `ptrs` holds one live `SecIdentityRef` retained by `kCFTypeArrayCallBacks`.
    let cert_array = unsafe {
        TestCf::from_owned(CFArrayCreate(
            ptr::null(),
            ptrs.as_ptr(),
            1,
            &raw const kCFTypeArrayCallBacks,
        ))
    }
    .expect("CFArrayCreate");
    ServerIdentity {
        leaf_der,
        cert_array,
    }
}

fn sign_tbs(key: &TestCf, tbs: Vec<u8>) -> Vec<u8> {
    let tbs_cf = cf_data(&tbs);
    let mut err: CfRef = ptr::null();
    // SAFETY: `key` is a P-256 `SecKeyRef` and `tbs_cf` is a valid `CFDataRef`.
    let sig_cf = unsafe {
        TestCf::from_owned(SecKeyCreateSignature(
            key.as_ptr(),
            kSecKeyAlgorithmECDSASignatureMessageX962SHA256,
            tbs_cf.as_ptr(),
            &mut err,
        ))
    };
    // SAFETY: Release any returned `CFErrorRef`.
    let _ = unsafe { TestCf::from_owned(err) };
    assemble_cert(tbs, &cf_data_bytes(&sig_cf.expect("SecKeyCreateSignature")))
}

fn import_p256_private_key(x963: &[u8; 97]) -> TestCf {
    let data = cf_data(x963);
    let attrs = make_ec_key_attrs();
    let mut err: CfRef = ptr::null();
    // SAFETY: `data` and `attrs` are valid CF objects.
    let key = unsafe {
        TestCf::from_owned(SecKeyCreateWithData(
            data.as_ptr(),
            attrs.as_ptr(),
            &mut err,
        ))
    };
    // SAFETY: Release any returned `CFErrorRef`.
    let _ = unsafe { TestCf::from_owned(err) };
    key.expect("SecKeyCreateWithData")
}

fn make_ec_key_attrs() -> TestCf {
    let bits: i32 = 256;
    // SAFETY: `bits` is a valid `i32` matching `kCFNumberSInt32Type`.
    let size = unsafe {
        TestCf::from_owned(CFNumberCreate(
            ptr::null(),
            K_CF_NUMBER_SINT32,
            (&raw const bits).cast(),
        ))
    }
    .expect("CFNumberCreate");
    // SAFETY: External Security constants and `size` are valid CF objects.
    unsafe {
        let keys = [kSecAttrKeyType, kSecAttrKeyClass, kSecAttrKeySizeInBits];
        let vals = [
            kSecAttrKeyTypeECSECPrimeRandom,
            kSecAttrKeyClassPrivate,
            size.as_ptr(),
        ];
        TestCf::from_owned(CFDictionaryCreate(
            ptr::null(),
            keys.as_ptr(),
            vals.as_ptr(),
            3,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        ))
    }
    .expect("CFDictionaryCreate")
}

fn export_public_point(priv_key: &TestCf) -> Vec<u8> {
    // SAFETY: `priv_key` is a valid P-256 `SecKeyRef`.
    let pub_key = unsafe { TestCf::from_owned(SecKeyCopyPublicKey(priv_key.as_ptr())) }
        .expect("SecKeyCopyPublicKey");
    let mut err: CfRef = ptr::null();
    // SAFETY: `pub_key` is a valid `SecKeyRef`.
    let ext =
        unsafe { TestCf::from_owned(SecKeyCopyExternalRepresentation(pub_key.as_ptr(), &mut err)) };
    // SAFETY: Release any returned `CFErrorRef`.
    let _ = unsafe { TestCf::from_owned(err) };
    cf_data_bytes(&ext.expect("SecKeyCopyExternalRepresentation"))
}

fn cert_from_der(der: &[u8]) -> TestCf {
    let data = cf_data(der);
    // SAFETY: `data` is a valid DER `CFDataRef`.
    unsafe { TestCf::from_owned(SecCertificateCreateWithData(ptr::null(), data.as_ptr())) }
        .expect("SecCertificateCreateWithData")
}

fn cf_data(bytes: &[u8]) -> TestCf {
    // SAFETY: `bytes` is a valid slice of `bytes.len()` bytes.
    unsafe {
        TestCf::from_owned(CFDataCreate(
            ptr::null(),
            bytes.as_ptr(),
            bytes.len() as isize,
        ))
    }
    .expect("CFDataCreate")
}

fn cf_data_bytes(data: &TestCf) -> Vec<u8> {
    // SAFETY: `data` is a valid `CFDataRef`.
    unsafe {
        let len = CFDataGetLength(data.as_ptr()) as usize;
        let ptr = CFDataGetBytePtr(data.as_ptr());
        std::slice::from_raw_parts(ptr, len).to_vec()
    }
}
