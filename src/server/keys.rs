//! Keys that nobody guesses.

use sha2::{Digest, Sha256};

use crate::util::{Error, Result};

/// Random letters and digits nobody guesses.
pub fn random_key() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|e| Error(format!("There are no random numbers: {e}")))?;
    Ok(hex(&bytes))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether two texts are the same, in a time that doesn't tell how much of
/// them is.
pub fn is_same(a: &str, b: &str) -> bool {
    let (a, b) = (Sha256::digest(a), Sha256::digest(b));
    a.iter().zip(&b).fold(0, |all, (a, b)| all | (a ^ b)) == 0
}
