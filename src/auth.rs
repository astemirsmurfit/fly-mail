use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use data_encoding::BASE32_NOPAD;
use ring::hmac;
use subtle::ConstantTimeEq;

/// Accepts existing plaintext configuration during migration and Argon2id hashes for new installs.
pub struct Password {
    plain: Option<String>,
    hash: Option<String>,
}

impl Password {
    pub fn from_config(plain: &str, hash: &str) -> Result<Self, String> {
        if !plain.is_empty() && !hash.is_empty() {
            return Err("Set only one of PASSWORD or PASSWORD_HASH".into());
        }
        if !hash.is_empty() {
            let parsed = PasswordHash::new(hash).map_err(|_| "Invalid PASSWORD_HASH")?;
            if parsed.algorithm.as_str() != "argon2id" {
                return Err("PASSWORD_HASH must use Argon2id".into());
            }
            let memory = parsed.params.get_decimal("m").unwrap_or(0);
            let iterations = parsed.params.get_decimal("t").unwrap_or(0);
            let parallelism = parsed.params.get_decimal("p").unwrap_or(0);
            if !(8192..=65536).contains(&memory)
                || !(1..=6).contains(&iterations)
                || !(1..=4).contains(&parallelism)
            {
                return Err("PASSWORD_HASH uses unsafe Argon2id parameters".into());
            }
            return Ok(Self {
                plain: None,
                hash: Some(hash.into()),
            });
        }
        if plain.len() < 32 || plain.len() > 128 || !plain.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("Use postbox password to generate PASSWORD".into());
        }
        Ok(Self {
            plain: Some(plain.into()),
            hash: None,
        })
    }

    pub fn verify(&self, candidate: &[u8]) -> bool {
        if let Some(plain) = &self.plain {
            return bool::from(plain.as_bytes().ct_eq(candidate));
        }
        self.hash
            .as_deref()
            .and_then(|hash| PasswordHash::new(hash).ok())
            .is_some_and(|hash| Argon2::default().verify_password(candidate, &hash).is_ok())
    }
}

pub fn hash_password(password: &[u8]) -> Result<String, String> {
    if password.len() < 12 || password.len() > 1024 {
        return Err("Password must contain 12 to 1024 bytes".into());
    }
    Argon2::default()
        .hash_password(password)
        .map(|hash| hash.to_string())
        .map_err(|_| "Could not hash password".into())
}

/// Verify a 6-digit RFC 6238 TOTP using a ±30 second clock window.
pub fn verify_totp(secret: &[u8], code: &[u8], now: u64) -> bool {
    if code.len() != 6 || !code.iter().all(u8::is_ascii_digit) || secret.is_empty() {
        return false;
    }
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, secret);
    let step = now / 30;
    [-1_i64, 0, 1].into_iter().any(|offset| {
        let counter = if offset < 0 {
            step.saturating_sub((-offset) as u64)
        } else {
            step.saturating_add(offset as u64)
        };
        let digest = hmac::sign(&key, &counter.to_be_bytes());
        let bytes = digest.as_ref();
        let index = (bytes[bytes.len() - 1] & 0x0f) as usize;
        let number = (u32::from(bytes[index] & 0x7f) << 24)
            | (u32::from(bytes[index + 1]) << 16)
            | (u32::from(bytes[index + 2]) << 8)
            | u32::from(bytes[index + 3]);
        let expected = format!("{:06}", number % 1_000_000);
        bool::from(expected.as_bytes().ct_eq(code))
    })
}

pub fn decode_totp_secret(value: &str) -> Result<Option<Vec<u8>>, String> {
    if value.is_empty() {
        return Ok(None);
    }
    let value = value.trim_end_matches('=').to_ascii_uppercase();
    let secret = BASE32_NOPAD
        .decode(value.as_bytes())
        .map_err(|_| "TOTP_SECRET must be unpadded Base32")?;
    if secret.len() < 10 || secret.len() > 128 {
        return Err("TOTP_SECRET must decode to 10 to 128 bytes".into());
    }
    Ok(Some(secret))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totp_rfc_vector_and_window() {
        // RFC 6238 SHA-1 test secret (ASCII "12345678901234567890").
        let secret = b"12345678901234567890";
        assert!(verify_totp(secret, b"94287082".get(2..).unwrap(), 59));
        assert!(!verify_totp(secret, b"94287082", 59));
        assert!(!verify_totp(secret, b"12345x", 59));
    }

    #[test]
    fn password_hash_round_trip() {
        let password = b"correct horse battery staple";
        let hash = hash_password(password).unwrap();
        let stored = Password::from_config("", &hash).unwrap();
        assert!(stored.verify(password));
        assert!(!stored.verify(b"wrong"));
        assert!(Password::from_config("x", &hash).is_err());
    }
}
