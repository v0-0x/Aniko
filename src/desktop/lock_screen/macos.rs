//! Nothing tells of the lock screen on macOS yet.

pub fn listen(_: impl Fn(bool) -> bool) -> std::io::Result<()> {
    Ok(())
}
