use std::{
    fs::{File, OpenOptions},
    io,
    os::{fd::RawFd, unix::fs::OpenOptionsExt},
};

pub(super) fn device(fd: RawFd) -> io::Result<u32> {
    let mut id = 0u32;
    if unsafe { libc::ioctl(fd, libc::TIOCGDEV, &mut id) } < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(id)
    }
}

pub(super) fn open_terminal(controlling: bool) -> io::Result<File> {
    let path = if controlling {
        "/dev/tty"
    } else {
        if device(0)? != device(1)? {
            return Err(io::Error::from_raw_os_error(libc::ENOTTY));
        }
        "/proc/self/fd/0"
    };
    OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
}
