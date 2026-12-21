//! The fake key's `makeCredential` and `getAssertion`. The flags, after the faults, decide which
//! parts the authenticator data holds.

use super::{crypto, hmac, sha256, FakeKey, PUBLIC_KEY};
use crate::cbor::{Encoder, Map, Value};
use crate::ctap::{ERR_NO_CREDENTIALS, ERR_PIN_AUTH_INVALID};
use crate::testing::ok;

impl FakeKey {
    pub(super) fn make_credential(&mut self, map: Map<'_, '_>) -> Vec<u8> {
        let cdh = map.int(1).unwrap().as_bytes().unwrap().to_vec();
        let rp = map.int(2).unwrap().as_map().unwrap();
        let rp = rp.text("id").unwrap().as_text().unwrap();
        let Some(uv) = self.verified(map, 8, &cdh, 0x01, rp) else {
            return vec![ERR_PIN_AUTH_INVALID];
        };
        let extensions = map.int(6).unwrap().as_map().unwrap();
        self.cred_protect = extensions.text("credProtect").unwrap().as_uint().unwrap();
        let mut ext = Encoder::bare();
        ext.map(2)
            .text("credProtect")
            .uint(self.faults.cred_protect.unwrap_or(self.cred_protect));
        ext.text("hmac-secret")
            .bool(self.faults.hmac_created.unwrap_or(true));
        let auth = self.auth_data(
            rp,
            0x01 | 0x40 | 0x80 | if uv { 0x04 } else { 0 },
            &ext.finish(),
        );
        let mut enc = Encoder::bare();
        enc.map(3)
            .int(1)
            .text("none")
            .int(2)
            .bytes(&auth)
            .int(3)
            .map(0);
        ok(enc.finish())
    }

    fn credential_cose(&self) -> Vec<u8> {
        let point = self.credential.verifying_key().to_encoded_point(false);
        let mut enc = Encoder::bare();
        enc.map(5)
            .int(1)
            .int(2)
            .int(3)
            .int(self.faults.credential_alg.unwrap_or(-7));
        enc.int(-1)
            .int(1)
            .int(-2)
            .bytes(point.x().unwrap())
            .int(-3)
            .bytes(point.y().unwrap());
        enc.finish()
    }

    /// Builds authenticator data whose flags, after the faults, decide its parts.
    fn auth_data(&self, rp: &str, flags: u8, extensions: &[u8]) -> Vec<u8> {
        let flags = (flags | self.faults.set_flags) & !self.faults.clear_flags;
        let mut auth = self
            .faults
            .rp_hash
            .unwrap_or_else(|| sha256(rp.as_bytes()))
            .to_vec();
        auth.push(flags);
        auth.extend_from_slice(&7u32.to_be_bytes());
        if flags & 0x40 != 0 {
            auth.extend_from_slice(&self.info.aaguid);
            auth.extend_from_slice(&(self.credential_id.len() as u16).to_be_bytes());
            auth.extend_from_slice(&self.credential_id);
            auth.extend(self.credential_cose());
        }
        if flags & 0x80 != 0 {
            auth.extend_from_slice(extensions);
        }
        auth
    }

    pub(super) fn get_assertion(&mut self, map: Map<'_, '_>) -> Vec<u8> {
        let rp = map.int(1).unwrap().as_text().unwrap().to_string();
        let cdh = map.int(2).unwrap().as_bytes().unwrap().to_vec();
        let allow = &map.int(3).unwrap().as_array().unwrap()[0];
        if allow
            .as_map()
            .unwrap()
            .text("id")
            .unwrap()
            .as_bytes()
            .unwrap()
            != self.credential_id
        {
            return vec![ERR_NO_CREDENTIALS];
        }
        let Some(uv) = self.verified(map, 6, &cdh, 0x02, &rp) else {
            return vec![ERR_PIN_AUTH_INVALID];
        };
        if self.cred_protect == 3 && !uv {
            return vec![ERR_NO_CREDENTIALS];
        }
        self.hmac_secret(map, &rp, &cdh, uv)
    }

    fn hmac_secret(&mut self, map: Map<'_, '_>, rp: &str, cdh: &[u8], uv: bool) -> Vec<u8> {
        let input = map
            .int(4)
            .unwrap()
            .as_map()
            .unwrap()
            .text("hmac-secret")
            .unwrap()
            .as_map()
            .unwrap();
        assert_eq!(input.int(4).and_then(Value::as_uint), Some(2), "protocol 2");
        let shared = self.decapsulate(input.int(1).unwrap());
        let salt_enc = input.int(2).unwrap().as_bytes().unwrap();
        if input.int(3).unwrap().as_bytes().unwrap() != hmac(&shared[..32], &[salt_enc]) {
            return vec![ERR_PIN_AUTH_INVALID];
        }
        let salt1 = crypto::decrypt(&shared, salt_enc).unwrap();
        self.seen.salts.push(salt1.clone());
        let output = self.expected_output(&salt1, uv);
        self.seen.outputs.push(output);
        let iv = self.next_iv();
        let mut encrypted = crypto::encrypt(&shared, iv, &output);
        encrypted.truncate(self.faults.output_len.unwrap_or(encrypted.len()));
        self.assertion_response(rp, cdh, uv, &encrypted)
    }

    fn assertion_response(&self, rp: &str, cdh: &[u8], uv: bool, output: &[u8]) -> Vec<u8> {
        let mut ext = Encoder::bare();
        ext.map(1).text("hmac-secret").bytes(output);
        let auth = self.auth_data(rp, 0x01 | 0x80 | if uv { 0x04 } else { 0 }, &ext.finish());
        let mut signature = crypto::sign(&self.credential, &[&auth, cdh]);
        if self.faults.bad_signature {
            *signature.last_mut().unwrap() ^= 0x01;
        }
        let mut enc = Encoder::bare();
        enc.map(2 + usize::from(!self.faults.omit_credential));
        if !self.faults.omit_credential {
            self.descriptor(&mut enc);
        }
        enc.int(2).bytes(&auth).int(3).bytes(&signature);
        ok(enc.finish())
    }

    fn descriptor(&self, enc: &mut Encoder) {
        let id = self
            .faults
            .credential_id
            .as_ref()
            .unwrap_or(&self.credential_id);
        let kind = self.faults.credential_type.unwrap_or(Some(PUBLIC_KEY));
        enc.int(1).map(1 + usize::from(kind.is_some()));
        enc.text("id").bytes(id);
        if let Some(kind) = kind {
            enc.text("type").text(kind);
        }
    }
}
