//! The password browsers are asked for, and who gave it.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::db::Db;
use crate::util::{Error, Result};

pub const COOKIE: &str = "sabiko_session";

/// How long a browser needn't give the password again, in seconds.
const REMEMBER: u32 = 365 * 86_400;

const SECRET: &str = "server:secret";

/// How often in a row a device may be wrong before it has to wait.
const FREE_TRIES: u32 = 5;
const FIRST_WAIT: Duration = Duration::from_secs(60);
const LONGEST_WAIT: Duration = Duration::from_secs(3600);
/// Devices remembered to have been wrong.
const MAX_DEVICES: usize = 10_000;

/// Random letters and digits nobody guesses.
pub fn random_key() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|e| Error(format!("There are no random numbers: {e}")))?;
    Ok(hex(&bytes))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// What a device that gave the password shows from then on. Another password
/// makes it another.
pub fn session(db: &Db, password: &str) -> Result<String> {
    static MAKING: Mutex<()> = Mutex::new(());
    let _making = MAKING.lock().unwrap_or_else(PoisonError::into_inner);
    let secret = match db.get_kv::<String>(SECRET) {
        Some(secret) => secret,
        None => {
            let secret = random_key()?;
            db.set_kv(SECRET, &secret)?;
            secret
        }
    };
    let mut hash = Sha256::new();
    hash.update(secret);
    hash.update(Sha256::digest(password));
    Ok(hex(&hash.finalize()))
}

/// Has a browser show its session from then on.
pub fn cookie(session: &str) -> String {
    format!("{COOKIE}={session}; Path=/; Max-Age={REMEMBER}; HttpOnly; SameSite=Strict")
}

/// Whether two texts are the same, in a time that doesn't tell how much of
/// them is.
pub fn is_same(a: &str, b: &str) -> bool {
    let (a, b) = (Sha256::digest(a), Sha256::digest(b));
    a.iter().zip(&b).fold(0, |all, (a, b)| all | (a ^ b)) == 0
}

/// The devices that gave a wrong password, each with how often and until when
/// it has to wait.
#[derive(Default)]
pub struct Tries(Mutex<HashMap<IpAddr, (u32, Instant)>>);

impl Tries {
    /// How long a device still has to wait.
    pub fn wait(&self, ip: IpAddr, now: Instant) -> Option<Duration> {
        let tries = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (_, until) = tries.get(&ip)?;
        until
            .checked_duration_since(now)
            .filter(|wait| !wait.is_zero())
    }

    pub fn failed(&self, ip: IpAddr, now: Instant) {
        let mut tries = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if tries.len() > MAX_DEVICES {
            tries.clear();
        }
        let (count, until) = tries.entry(ip).or_insert((0, now));
        *count += 1;
        if let Some(too_many) = count.checked_sub(FREE_TRIES) {
            let wait = FIRST_WAIT * 2_u32.pow(too_many.min(10));
            *until = now + wait.min(LONGEST_WAIT);
        }
    }

    pub fn passed(&self, ip: IpAddr) {
        let mut tries = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        tries.remove(&ip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_guessers_wait_longer_and_longer() {
        let (tries, now) = (Tries::default(), Instant::now());
        let ip: IpAddr = "192.168.1.9".parse().unwrap();
        for _ in 1..FREE_TRIES {
            tries.failed(ip, now);
            assert_eq!(tries.wait(ip, now), None);
        }
        tries.failed(ip, now);
        assert_eq!(tries.wait(ip, now), Some(FIRST_WAIT));
        assert_eq!(tries.wait("192.168.1.8".parse().unwrap(), now), None);
        let later = now + FIRST_WAIT;
        assert_eq!(tries.wait(ip, later), None);
        tries.failed(ip, later);
        assert_eq!(tries.wait(ip, later), Some(FIRST_WAIT * 2));
        for _ in 0..40 {
            tries.failed(ip, later);
        }
        assert_eq!(tries.wait(ip, later), Some(LONGEST_WAIT));
        tries.passed(ip);
        assert_eq!(tries.wait(ip, later), None);
    }

    #[test]
    fn sessions_end_with_the_password() {
        let db = Db::in_memory();
        let before = session(&db, "one").unwrap();
        assert!(is_same(&before, &session(&db, "one").unwrap()));
        assert!(!is_same(&before, &session(&db, "two").unwrap()));
        // Nor do they work elsewhere.
        assert_ne!(before, session(&Db::in_memory(), "one").unwrap());
    }
}
