//! Whether a file that was downloaded is the one that was meant.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use sha2::{Digest, Sha256};

use super::{Error, Result};

/// The checksum of some bytes.
pub fn of(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn hex(sum: &[u8]) -> String {
    sum.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Checks a file against the checksum GitHub gives for it, like `sha256:…`;
/// old files have none.
pub fn check(file: &Path, size: u64, digest: Option<&str>) -> Result<()> {
    let mut hasher = Sha256::new();
    let mut file = File::open(file)?;
    let mut buffer = vec![0; 256 << 10];
    let mut real_size = 0;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        real_size += read as u64;
    }
    let sum = hex(&hasher.finalize());
    let is_same = digest.is_none_or(|digest| digest == format!("sha256:{sum}"));
    if real_size == size && is_same {
        Ok(())
    } else {
        Err(Error::new("The download is damaged. Try again."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_damaged_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file");
        std::fs::write(&file, "abc").unwrap();
        let digest = "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(check(&file, 3, Some(digest)).is_ok());
        assert!(check(&file, 3, None).is_ok());
        assert!(check(&file, 4, Some(digest)).is_err());
        assert!(check(&file, 3, Some("sha256:00")).is_err());
    }
}
