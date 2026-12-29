//! AES-256 as 7z has it, for the blocks that `sevenz-rust2` does not decode: CBC, with a key that takes
//! many rounds of SHA-256 to make.

use super::Error;
use aes::cipher::{Block, BlockModeDecrypt, KeyIvInit};
use sha2::{Digest, Sha256};
use std::io::{self, Read};

/// The most rounds (2 to this) that 7-Zip takes: more would only be there to keep rpack busy.
const MOST: u8 = 24;

/// The key of a password (UTF-16) for this salt; `rounds` 63 means the password itself.
pub fn key(password: &[u8], salt: &[u8], rounds: u8) -> Result<[u8; 32], Error> {
    if rounds == 63 {
        let mut key = [0; 32];
        for (k, b) in key.iter_mut().zip(salt.iter().chain(password)) {
            *k = *b;
        }
        return Ok(key);
    }
    if rounds > MOST {
        return Err(Error::Unsupported("AES".into()));
    }
    let mut data = [salt, password, &[0; 8]].concat();
    let at = data.len() - 8;
    let mut h = Sha256::new();
    for i in 0..1u64 << rounds {
        data[at..].copy_from_slice(&i.to_le_bytes());
        h.update(&data);
    }
    Ok(h.finalize().into())
}

pub struct Decoder<R> {
    r: R,
    c: cbc::Decryptor<aes::Aes256>,
    data: Vec<u8>,
    at: usize,
}

impl<R: Read> Decoder<R> {
    /// `properties` say the rounds, the salt and the start vector.
    pub fn new(r: R, properties: &[u8], password: &[u8]) -> Result<Self, Error> {
        if password.is_empty() {
            return Err(Error::Password);
        }
        let short = || Error::Corrupt("a damaged block".into());
        let &first = properties.first().ok_or_else(short)?;
        let second = properties.get(1).copied().unwrap_or(0);
        let salt = (first >> 7 & 1) as usize + (second >> 4) as usize;
        let iv = (first >> 6 & 1) as usize + (second & 15) as usize;
        let rest = properties.get(2..2 + salt + iv).or_else(|| (salt + iv == 0).then_some(&[][..])).ok_or_else(short)?;
        let mut start = [0; 16];
        start[..iv].copy_from_slice(&rest[salt..]);
        let key = key(password, &rest[..salt], first & 63)?;
        Ok(Decoder { r, c: cbc::Decryptor::new(&key.into(), &start.into()), data: Vec::new(), at: 0 })
    }
}

impl<R: Read> Read for Decoder<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.at == self.data.len() {
            self.data.resize(64 << 10, 0);
            self.at = 0;
            let n = super::read_up_to(&mut self.r, &mut self.data)?;
            // Always whole blocks; what is over is not the archive's.
            self.data.truncate(n / 16 * 16);
            for b in self.data.as_chunks_mut::<16>().0 {
                let mut one = Block::<aes::Aes256>::default();
                one.copy_from_slice(b);
                self.c.decrypt_block(&mut one);
                b.copy_from_slice(&one);
            }
        }
        let n = buf.len().min(self.data.len() - self.at);
        buf[..n].copy_from_slice(&self.data[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}
