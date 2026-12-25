//! How many notifications wait. The compositor writes the number into a pipe that only this
//! process has; no name or text of a notification comes here.
use crate::Locker;
use calloop::{Interest, LoopHandle, Mode, PostAction, generic::Generic};
use std::{fs::File, io::Read, os::fd::FromRawFd};

pub const VARIABLE: &str = "TAROT_LOCK_COUNT_FD";

/// The inherited pipe, closed for children from here on.
pub fn take() -> Option<File> {
    let fd: i32 = std::env::var(VARIABLE).ok()?.parse().ok()?;
    if fd < 3 {
        return None;
    }
    // SAFETY: the compositor passes this descriptor for us alone, and it is taken once,
    // at the start. A number that is no open descriptor fails at the first call.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags < 0
            || libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) != 0
            || libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) != 0
        {
            return None;
        }
        Some(File::from_raw_fd(fd))
    }
}

pub fn follow(handle: &LoopHandle<'static, Locker>, pipe: File) -> anyhow::Result<()> {
    handle
        .insert_source(
            Generic::new(pipe, Interest::READ, Mode::Level),
            |_, pipe, state| {
                let mut pipe: &File = pipe;
                let mut buffer = [0; 256];
                match pipe.read(&mut buffer) {
                    Ok(0) => return Ok(PostAction::Remove),
                    Ok(length) => {
                        if let Some(count) = last(&buffer[..length])
                            && state.notifications != count
                        {
                            state.notifications = count;
                            state.dirty = true;
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => return Ok(PostAction::Remove),
                }
                Ok(PostAction::Continue)
            },
        )
        .map_err(|error| anyhow::anyhow!(error.to_string()))?;
    Ok(())
}

/// Every number is written in one piece, so the buffer holds whole ones.
fn last(bytes: &[u8]) -> Option<u32> {
    let (numbers, _) = bytes.as_chunks::<4>();
    numbers.last().map(|number| u32::from_le_bytes(*number))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_newest_number_counts() {
        assert_eq!(super::last(&[]), None);
        assert_eq!(super::last(&[3, 0, 0, 0, 1, 1, 0, 0]), Some(257));
    }
}
