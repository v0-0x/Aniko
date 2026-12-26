//! AES as sites use it to hide their links: CBC, padded.

use aes::cipher::block_padding::{NoPadding, Pkcs7};
use aes::cipher::{
    BlockCipherDecrypt, BlockCipherEncrypt, BlockModeDecrypt, BlockModeEncrypt, InnerIvInit,
    KeyInit,
};
use aes::{Aes128, Aes192, Aes256};

use crate::util::{Error, Result};

const BLOCK: usize = 16;

pub fn encrypt(text: &[u8], key: &[u8], iv: &[u8]) -> Result<Vec<u8>> {
    match key.len() {
        16 => encrypt_with::<Aes128>(text, key, iv),
        24 => encrypt_with::<Aes192>(text, key, iv),
        _ => encrypt_with::<Aes256>(text, key, iv),
    }
}

pub fn decrypt(bytes: &[u8], key: &[u8], iv: &[u8]) -> Result<Vec<u8>> {
    let mut text = match key.len() {
        16 => decrypt_with::<Aes128>(bytes, key, iv),
        24 => decrypt_with::<Aes192>(bytes, key, iv),
        _ => decrypt_with::<Aes256>(bytes, key, iv),
    }?;
    // The last byte says how many were added; sites don't always do it right.
    let added = text.last().map_or(0, |n| usize::from(*n));
    if (1..=BLOCK).contains(&added) {
        text.truncate(text.len() - added);
    }
    Ok(text)
}

fn encrypt_with<C: KeyInit + BlockCipherEncrypt>(
    text: &[u8],
    key: &[u8],
    iv: &[u8],
) -> Result<Vec<u8>>
where
    cbc::Encryptor<C>: InnerIvInit<Inner = C> + BlockModeEncrypt,
{
    let cipher = C::new_from_slice(key).map_err(|_| bad_key())?;
    let iv = iv.get(..BLOCK).ok_or_else(bad_iv)?;
    let cipher = cbc::Encryptor::inner_iv_slice_init(cipher, iv).map_err(|_| bad_iv())?;
    Ok(cipher.encrypt_padded_vec::<Pkcs7>(text))
}

fn decrypt_with<C: KeyInit + BlockCipherDecrypt>(
    bytes: &[u8],
    key: &[u8],
    iv: &[u8],
) -> Result<Vec<u8>>
where
    cbc::Decryptor<C>: InnerIvInit<Inner = C> + BlockModeDecrypt,
{
    let cipher = C::new_from_slice(key).map_err(|_| bad_key())?;
    let iv = iv.get(..BLOCK).ok_or_else(bad_iv)?;
    let cipher = cbc::Decryptor::inner_iv_slice_init(cipher, iv).map_err(|_| bad_iv())?;
    let text = cipher.decrypt_padded_vec::<NoPadding>(bytes);
    text.map_err(|_| Error::new("the ciphertext isn't whole blocks"))
}

fn bad_key() -> Error {
    Error::new("the key has the wrong length")
}

fn bad_iv() -> Error {
    Error::new("the IV is too short")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_and_finds_again() {
        for key in [&[7; 16][..], &[7; 24], &[7; 32]] {
            for text in ["", "sixteen letters!", "https://example.com/a.m3u8"] {
                let hidden = encrypt(text.as_bytes(), key, &[1; 16]).unwrap();
                assert_eq!(hidden.len() % BLOCK, 0);
                let found = decrypt(&hidden, key, &[1; 16]).unwrap();
                assert_eq!(found, text.as_bytes());
            }
        }
        assert!(decrypt(b"short", &[7; 32], &[1; 16]).is_err());
        assert!(decrypt(&[0; 16], &[7; 32], &[1; 3]).is_err());
    }
}
