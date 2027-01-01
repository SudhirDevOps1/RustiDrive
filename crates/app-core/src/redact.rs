//! Secret scrubbing for logs and diagnostics exports.
//!
//! Nothing in RustiDrive logs raw secrets by design, but error strings from third-party
//! libraries can embed phone numbers, API hashes, bearer tokens or Telegram session paths.
//! Every line that reaches a log file or an exported diagnostics report passes through
//! [`redact`] first.

use std::sync::OnceLock;
use std::vec::Vec;

use regex_lite::Regex;

struct Patterns {
    api_hash: Regex,
    phone: Regex,
    bearer: Regex,
    hex32plus: Regex,
    long_token: Regex,
}

fn patterns() -> &'static Patterns {
    static P: OnceLock<Patterns> = OnceLock::new();
    P.get_or_init(|| Patterns {
        // Telegram api_hash: exactly 32 hex characters, typically near "api_hash".
        api_hash: Regex::new(r"(?i)(api_hash[^0-9a-f]{0,6})([0-9a-f]{32})").unwrap(),
        // E.164 or spaced international phone numbers after "phone".
        phone: Regex::new(r"(?i)(phone[^0-9+]{0,6})(\+?[0-9][0-9 ()-]{6,17}[0-9])").unwrap(),
        bearer: Regex::new(r"(?i)(bearer\s+)[A-Za-z0-9._~+/=-]{8,}").unwrap(),
        // Any long opaque hex string (session keys, auth keys, file references).
        hex32plus: Regex::new(r"\b[0-9a-fA-F]{32,}\b").unwrap(),
        // GitHub tokens and similar prefixed secrets.
        long_token: Regex::new(r"\b(gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|sk-[A-Za-z0-9]{20,})\b").unwrap(),
    })
}

const REDACTED: &str = "[REDACTED]";

/// Redacts known secret shapes from an arbitrary string.
pub fn redact(input: &str) -> String {
    let p = patterns();
    let mut s = input.to_string();
    s = p.long_token.replace_all(&s, REDACTED.to_string()).into_owned();
    s = p.bearer.replace_all(&s, format!("$1{REDACTED}")).into_owned();
    s = p.api_hash.replace_all(&s, format!("$1{REDACTED}")).into_owned();
    s = p.phone.replace_all(&s, format!("$1{REDACTED}")).into_owned();
    s = p.hex32plus.replace_all(&s, REDACTED.to_string()).into_owned();
    s
}

/// A newtype whose `Debug`/`Display` never reveal the inner value.
pub struct SecretString(pub String);

impl std::fmt::Debug for SecretString {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretString([REDACTED])")
    }
}

impl std::fmt::Display for SecretString {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl Drop for SecretString {
    fn drop(&mut self) {
        // Best effort wipe of the heap buffer.
        // SAFETY: zeroing the bytes does not change the UTF-8 validity of the string.
        for b in unsafe { self.0.as_bytes_mut() } {
            *b = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_api_hash() {
        let s = redact("api_hash=0123456789abcdef0123456789abcdef rejected");
        assert!(!s.contains("0123456789abcdef0123456789abcdef"));
        assert!(s.contains("[REDACTED]"));
    }

    #[test]
    fn redacts_phone_numbers() {
        let s = redact("login failed for phone +919876543210 (code)");
        assert!(!s.contains("9876543210"));
    }

    #[test]
    fn redacts_github_tokens() {
        let s = redact("token github_pat_11BX4WVIY0IXoRvSi7DXRJ_mqX5DyGdB8 leaked");
        assert!(!s.contains("github_pat_"));
    }

    #[test]
    fn keeps_normal_messages() {
        let s = redact("uploaded part 3/10 of file a.txt in 512 ms");
        assert_eq!(s, "uploaded part 3/10 of file a.txt in 512 ms");
    }

    #[test]
    fn secret_string_never_prints() {
        let s = SecretString("hunter2".into());
        assert!(!format!("{s:?} {s}").contains("hunter2"));
    }
}
