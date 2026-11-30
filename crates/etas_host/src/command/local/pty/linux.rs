use std::{
    fs::File,
    io::{self, Read, Write},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    process::Stdio,
    sync::Arc,
};
use tokio::{
    io::unix::AsyncFd,
    process::{Child, Command},
};

use super::{error, supervisor};
use crate::{CommandIsolationReport, HostError, PtySize, sandbox::platform::PreparedIsolation};

pub(super) type Master = AsyncFd<File>;

fn winsize(size: PtySize) -> Result<libc::winsize, HostError> {
    let (Ok(cols @ 1..), Ok(rows @ 1..)) = (size.cols.try_into(), size.rows.try_into()) else {
        return Err(error("invalid_input"));
    };
    Ok(libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    })
}

pub(super) fn resize(fd: &File, size: PtySize) -> Result<(), HostError> {
    let size = winsize(size)?;
    if unsafe { libc::ioctl(fd.as_raw_fd(), libc::TIOCSWINSZ, &size) } == -1 {
        return Err(error("io"));
    }
    Ok(())
}

pub(super) struct Spawned {
    pub master: Arc<Master>,
    pub stop: File,
    pub report: tokio::net::unix::pipe::Receiver,
    pub child: Child,
    pub isolation: CommandIsolationReport,
}

pub(super) fn spawn(
    mut command: Command,
    size: PtySize,
    isolation: PreparedIsolation,
) -> Result<Spawned, HostError> {
    winsize(size)?;
    let (master, slave) = open_pair().map_err(pty_open_error)?;
    resize(&slave, size)?;
    // Linux devpts initializes a new slave with kernel terminal defaults.
    // Establish the required input, echo and interrupt modes before exec.
    let mut modes = std::mem::MaybeUninit::<libc::termios>::uninit();
    unsafe {
        if libc::tcgetattr(slave.as_raw_fd(), modes.as_mut_ptr()) == -1 {
            return Err(error("io"));
        }
        let mut modes = modes.assume_init();
        modes.c_lflag |= libc::ICANON | libc::ECHO | libc::ISIG;
        if libc::tcsetattr(slave.as_raw_fd(), libc::TCSANOW, &modes) == -1 {
            return Err(error("io"));
        }
    }
    let master = Arc::new(AsyncFd::new(master).map_err(|_| error("io"))?);
    let (control, stop) = pipe().map_err(|_| error("io"))?;
    let (report, result) = pipe().map_err(|_| error("io"))?;
    let report =
        tokio::net::unix::pipe::Receiver::from_owned_fd(report).map_err(|_| error("io"))?;
    command
        .stdin(Stdio::from(slave.try_clone().map_err(|_| error("io"))?))
        .stdout(Stdio::from(slave.try_clone().map_err(|_| error("io"))?))
        .stderr(Stdio::from(slave));
    supervisor::configure(&mut command, control, result.into());
    super::super::descriptors::configure(&mut command)?;
    let activation = isolation.install(&mut command);
    let child = command.spawn().map_err(|e| {
        if e.raw_os_error() == Some(libc::EOPNOTSUPP) {
            error("unsupported")
        } else {
            error("io")
        }
    })?;
    Ok(Spawned {
        master,
        stop,
        report,
        child,
        isolation: activation.after_spawn(),
    })
}

fn pipe() -> io::Result<(OwnedFd, File)> {
    let mut fds = [-1; 2];
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } < 0 {
        return Err(io::Error::last_os_error());
    }
    // pipe2 initialized two separately owned, close-on-exec descriptors.
    Ok(unsafe { (OwnedFd::from_raw_fd(fds[0]), File::from_raw_fd(fds[1])) })
}

fn pty_open_error(cause: io::Error) -> HostError {
    match cause.raw_os_error() {
        Some(libc::ENOSYS | libc::ENODEV | libc::ENOENT | libc::ENOTTY) => error("unsupported"),
        _ => error("io"),
    }
}

fn open_pair() -> io::Result<(File, File)> {
    // Both ends are close-on-exec from creation. Opening the peer via its
    // master also avoids pathname lookups or process-wide cwd changes.
    unsafe {
        let fd =
            libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_NONBLOCK | libc::O_CLOEXEC);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let master = OwnedFd::from_raw_fd(fd);
        if libc::grantpt(fd) == -1 || libc::unlockpt(fd) == -1 {
            return Err(io::Error::last_os_error());
        }
        let slave = libc::ioctl(
            fd,
            libc::TIOCGPTPEER,
            libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC,
        );
        if slave < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((File::from(master), File::from_raw_fd(slave)))
    }
}

pub(super) async fn read(master: &Master, buffer: &mut [u8]) -> io::Result<usize> {
    master
        .async_io(tokio::io::Interest::READABLE, |fd| {
            match (&*fd).read(buffer) {
                // Linux uses EIO for the master after the final slave closes.
                Err(e) if e.raw_os_error() == Some(libc::EIO) => Ok(0),
                result => result,
            }
        })
        .await
}

pub(super) async fn write(master: &Master, bytes: &[u8]) -> io::Result<usize> {
    master
        .async_io(tokio::io::Interest::WRITABLE, |fd| (&*fd).write(bytes))
        .await
}
