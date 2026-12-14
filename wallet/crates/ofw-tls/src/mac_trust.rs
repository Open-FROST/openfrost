//! This module evaluates macOS `SecTrust`, enforces offline anchors and verifies pins.

use std::ptr;

use crate::der::MAX_CERT_DER_BYTES;
use crate::mac_cf::{
    cf_array_from_owned, cf_array_get, cf_data_from_bytes, cf_data_to_vec, cf_date_from_unix,
    cf_error_code, cf_string_from_str, CfOwned, CfTypeRef, MacBool, CF_FALSE, CF_TRUE,
};
use crate::{CertPin, PeerCert, TlsConfig, TlsError, TrustPolicy};

/// `errSecSuccess` from `<Security/SecBase.h>`.
const ERR_SEC_SUCCESS: i32 = 0;
/// `errSSLXCertChainInvalid` from `<Security/SecBase.h>`.
const ERR_SSL_X_CERT_CHAIN_INVALID: i32 = -9807;
/// `errSSLInternal` from `<Security/SecBase.h>`.
const ERR_SSL_INTERNAL: i32 = -9810;

/// `kSecTrustResultProceed` from `<Security/SecTrust.h>`.
const K_SEC_TRUST_RESULT_PROCEED: u32 = 1;
/// `kSecTrustResultUnspecified` from `<Security/SecTrust.h>`.
const K_SEC_TRUST_RESULT_UNSPECIFIED: u32 = 4;
/// `kSecRevocationNetworkAccessDisabled` from `<Security/SecPolicy.h>`.
const K_SEC_REVOCATION_NETWORK_ACCESS_DISABLED: usize = 1 << 4;

#[link(name = "Security", kind = "framework")]
extern "C" {
    fn SecPolicyCreateSSL(server: MacBool, hostname: CfTypeRef) -> CfTypeRef;
    fn SecPolicyCreateRevocation(revocation_flags: usize) -> CfTypeRef;
    fn SecTrustSetPolicies(trust: CfTypeRef, policies: CfTypeRef) -> i32;
    fn SecTrustSetNetworkFetchAllowed(trust: CfTypeRef, allow_fetch: MacBool) -> i32;
    fn SecTrustSetAnchorCertificates(trust: CfTypeRef, anchors: CfTypeRef) -> i32;
    fn SecTrustSetAnchorCertificatesOnly(trust: CfTypeRef, anchors_only: MacBool) -> i32;
    fn SecTrustSetVerifyDate(trust: CfTypeRef, verify_date: CfTypeRef) -> i32;
    fn SecTrustEvaluateWithError(trust: CfTypeRef, error: *mut CfTypeRef) -> bool;
    fn SecTrustGetTrustResult(trust: CfTypeRef, result: *mut u32) -> i32;
    /// Declared `API_AVAILABLE(macos(12.0))` in `<Security/SecTrust.h>`.
    fn SecTrustCopyCertificateChain(trust: CfTypeRef) -> CfTypeRef;
    fn SecCertificateCreateWithData(allocator: CfTypeRef, data: CfTypeRef) -> CfTypeRef;
    fn SecCertificateCopyData(certificate: CfTypeRef) -> CfTypeRef;
    fn SecCertificateCopyKey(certificate: CfTypeRef) -> CfTypeRef;
}

/// Staged TOFU state resolved only after the TLS handshake completes `Finished`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TofuStage {
    NotApplicable,
    Matched(CertPin),
    PendingFirstUse(CertPin),
}

/// Verified peer certificate and staged TOFU state produced at server authentication.
pub(crate) struct VerifiedTrust {
    pub(crate) peer_cert: PeerCert,
    pub(crate) tofu_stage: TofuStage,
}

/// Disables network fetches, installs trust parameters, extracts the leaf cert and checks policy.
pub(crate) fn verify_peer_trust(
    trust: &CfOwned,
    config: &TlsConfig<'_>,
    now_unix: u64,
) -> Result<VerifiedTrust, TlsError> {
    harden_trust_offline(trust, config)?;
    let _anchors = prepare_trust_params(trust, config)?;
    let peer_cert = extract_leaf_cert(trust)?;
    let tofu_stage = verify_policy(trust, &peer_cert, config, now_unix)?;
    Ok(VerifiedTrust {
        peer_cert,
        tofu_stage,
    })
}

/// Applies verification time and custom anchors before `SecTrustCopyCertificateChain` runs.
fn prepare_trust_params(
    trust: &CfOwned,
    config: &TlsConfig<'_>,
) -> Result<Option<CfOwned>, TlsError> {
    let anchors = match &config.trust {
        TrustPolicy::CustomRoots(roots) => {
            if roots.is_empty() {
                return Err(TlsError::UntrustedCertificate {
                    status: ERR_SSL_X_CERT_CHAIN_INVALID,
                });
            }
            Some(build_anchor_array(roots)?)
        }
        _ => None,
    };
    set_verify_date_and_anchors(trust, config.verify_time_unix, anchors.as_ref())?;
    Ok(anchors)
}

/// Applies the configured trust policy to `peer_cert` and `trust`.
fn verify_policy(
    trust: &CfOwned,
    peer_cert: &PeerCert,
    config: &TlsConfig<'_>,
    now_unix: u64,
) -> Result<TofuStage, TlsError> {
    match &config.trust {
        TrustPolicy::SystemRoots | TrustPolicy::CustomRoots(_) => {
            peer_cert.check_validity(now_unix)?;
            evaluate_os_trust(trust)?;
            Ok(TofuStage::NotApplicable)
        }
        TrustPolicy::Pinned(expected) => {
            expected.verify_cert(peer_cert)?;
            peer_cert.check_validity(now_unix)?;
            Ok(TofuStage::NotApplicable)
        }
        TrustPolicy::Tofu {
            target,
            kind,
            store,
        } => verify_tofu_stage(peer_cert, target, *kind, *store, now_unix),
    }
}

/// Checks an existing pin or stages a new first-use pin without committing before `Finished`.
fn verify_tofu_stage(
    peer_cert: &PeerCert,
    target: &crate::PinTarget,
    kind: crate::PinKind,
    store: &dyn crate::PinStore,
    now_unix: u64,
) -> Result<TofuStage, TlsError> {
    match store.get_pin(target).map_err(TlsError::PinStore)? {
        Some(expected) => {
            expected.verify_cert(peer_cert)?;
            peer_cert.check_validity(now_unix)?;
            Ok(TofuStage::Matched(expected))
        }
        None => {
            peer_cert.check_validity(now_unix)?;
            Ok(TofuStage::PendingFirstUse(CertPin::from_cert(
                peer_cert, kind,
            )))
        }
    }
}

/// Extracts and strictly parses the leaf DER certificate and validates its public key.
fn extract_leaf_cert(trust: &CfOwned) -> Result<PeerCert, TlsError> {
    // SAFETY: `trust` is a valid `SecTrustRef`; `SecTrustCopyCertificateChain` returns `+1` or null.
    let chain = unsafe { CfOwned::from_owned(SecTrustCopyCertificateChain(trust.as_ptr())) }
        .ok_or(TlsError::NoPeerCertificate)?;
    // SAFETY: `chain` is a valid `CFArrayRef` of `SecCertificateRef` objects.
    let leaf = unsafe { cf_array_get(chain.as_ptr(), 0) }.ok_or(TlsError::NoPeerCertificate)?;
    // SAFETY: `leaf` is a valid borrowed `SecCertificateRef`; `SecCertificateCopyKey` returns `+1`.
    let _key = unsafe { CfOwned::from_owned(SecCertificateCopyKey(leaf)) }
        .ok_or(TlsError::MalformedCertificate)?;
    // SAFETY: `leaf` is a valid `SecCertificateRef`; `SecCertificateCopyData` returns `+1` `CFData`.
    let der_cf = unsafe { CfOwned::from_owned(SecCertificateCopyData(leaf)) }
        .ok_or(TlsError::MalformedCertificate)?;
    // SAFETY: `der_cf` holds a valid `CFDataRef` and `MAX_CERT_DER_BYTES` bounds allocation.
    let der_bytes = unsafe { cf_data_to_vec(der_cf.as_ptr(), MAX_CERT_DER_BYTES) }
        .ok_or(TlsError::MalformedCertificate)?;
    PeerCert::from_der(&der_bytes)
}

/// Parses every DER custom root into a `CFArray` of `SecCertificateRef` anchors.
fn build_anchor_array(roots: &[Vec<u8>]) -> Result<CfOwned, TlsError> {
    let mut certs = Vec::with_capacity(roots.len());
    for root_der in roots {
        let data = cf_data_from_bytes(root_der).ok_or(TlsError::MalformedCertificate)?;
        // SAFETY: `data` is a valid `CFDataRef`; `SecCertificateCreateWithData` returns `+1`.
        let cert = unsafe {
            CfOwned::from_owned(SecCertificateCreateWithData(ptr::null(), data.as_ptr()))
        }
        .ok_or(TlsError::MalformedCertificate)?;
        certs.push(cert);
    }
    cf_array_from_owned(&certs).ok_or(TlsError::Handshake {
        status: ERR_SSL_INTERNAL,
    })
}

/// Evaluates `SecTrust` with offline policies, verify date and anchors already attached.
fn evaluate_os_trust(trust: &CfOwned) -> Result<(), TlsError> {
    let mut cf_err: CfTypeRef = ptr::null();
    // SAFETY: `trust` is a valid `SecTrustRef`; `cf_err` receives an optional `+1` `CFErrorRef`.
    let ok = unsafe { SecTrustEvaluateWithError(trust.as_ptr(), &mut cf_err) };
    // SAFETY: Release any `+1` `CFErrorRef` written by `SecTrustEvaluateWithError`.
    let released_err = unsafe { CfOwned::from_owned(cf_err) };
    let diag_status = cf_error_code(released_err.as_ref()).unwrap_or(ERR_SSL_X_CERT_CHAIN_INVALID);
    let mut result: u32 = 0;
    // SAFETY: `trust` is a valid `SecTrustRef` and `result` is a valid output pointer.
    let status = unsafe { SecTrustGetTrustResult(trust.as_ptr(), &mut result) };
    if status != ERR_SEC_SUCCESS {
        return Err(TlsError::UntrustedCertificate { status });
    }
    let trusted =
        ok && (result == K_SEC_TRUST_RESULT_PROCEED || result == K_SEC_TRUST_RESULT_UNSPECIFIED);
    if trusted {
        Ok(())
    } else {
        Err(TlsError::UntrustedCertificate {
            status: diag_status,
        })
    }
}

/// Attaches the SSL and offline revocation policies and disables AIA fetches before chain copy.
fn harden_trust_offline(trust: &CfOwned, config: &TlsConfig<'_>) -> Result<(), TlsError> {
    let host_cf =
        cf_string_from_str(&config.server_name.verify_name()).ok_or(TlsError::InvalidServerName)?;
    // SAFETY: `host_cf` is a valid `CFStringRef`; `SecPolicyCreateSSL` returns `+1` `SecPolicyRef`.
    let ssl_policy = unsafe { CfOwned::from_owned(SecPolicyCreateSSL(CF_TRUE, host_cf.as_ptr())) }
        .ok_or(TlsError::Handshake {
            status: ERR_SSL_INTERNAL,
        })?;
    // SAFETY: `SecPolicyCreateRevocation` accepts a `CFOptionFlags` bitmask and returns `+1`.
    let rev_policy = unsafe {
        CfOwned::from_owned(SecPolicyCreateRevocation(
            K_SEC_REVOCATION_NETWORK_ACCESS_DISABLED,
        ))
    }
    .ok_or(TlsError::Handshake {
        status: ERR_SSL_INTERNAL,
    })?;
    let policies = cf_array_from_owned(&[ssl_policy, rev_policy]).ok_or(TlsError::Handshake {
        status: ERR_SSL_INTERNAL,
    })?;
    // SAFETY: `trust` and `policies` are valid CF objects; `CF_FALSE` disables AIA network fetches.
    unsafe {
        check_status(SecTrustSetPolicies(trust.as_ptr(), policies.as_ptr()))?;
        check_status(SecTrustSetNetworkFetchAllowed(trust.as_ptr(), CF_FALSE))?;
    }
    Ok(())
}

/// Applies optional deterministic verification clock and exclusive custom trust anchors.
fn set_verify_date_and_anchors(
    trust: &CfOwned,
    verify_time_unix: Option<u64>,
    custom_anchors: Option<&CfOwned>,
) -> Result<(), TlsError> {
    if let Some(unix_secs) = verify_time_unix {
        let date = cf_date_from_unix(unix_secs).ok_or(TlsError::Handshake {
            status: ERR_SSL_INTERNAL,
        })?;
        // SAFETY: `trust` and `date` are valid CF objects.
        check_status(unsafe { SecTrustSetVerifyDate(trust.as_ptr(), date.as_ptr()) })?;
    }
    if let Some(anchors) = custom_anchors {
        // SAFETY: `anchors` is a non-empty `CFArray` of roots; `CF_TRUE` disables system roots.
        unsafe {
            check_status(SecTrustSetAnchorCertificates(
                trust.as_ptr(),
                anchors.as_ptr(),
            ))?;
            check_status(SecTrustSetAnchorCertificatesOnly(trust.as_ptr(), CF_TRUE))?;
        }
    }
    Ok(())
}

/// Converts a non-zero `OSStatus` from `SecTrust` configuration into [`TlsError::UntrustedCertificate`].
fn check_status(status: i32) -> Result<(), TlsError> {
    if status == ERR_SEC_SUCCESS {
        Ok(())
    } else {
        Err(TlsError::UntrustedCertificate { status })
    }
}
