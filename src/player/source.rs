//! Videos that are neither files nor on the web.

use std::io;

pub trait Source: Send + Sync {
    fn read(&self, buffer: &mut [u8]) -> io::Result<usize>;
    fn seek(&self, to: u64) -> io::Result<u64>;
    fn size(&self) -> u64;
    /// Makes a read that's waiting end, from another thread.
    fn cancel(&self);
}
