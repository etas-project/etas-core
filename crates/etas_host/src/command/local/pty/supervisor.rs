//! One Linux subreaper per terminal. Orphans return here even if a shell
//! creates new process groups or a job starts a new session. The embedding
//! process never changes its own SIGCHLD disposition or reaps unrelated jobs.
use std::{
    io,
    mem::MaybeUninit,
    os::fd::{AsRawFd, OwnedFd, RawFd},
};
use tokio::process::Command;

pub(super) const STOPPED: i32 = 1 << 24;
pub(super) const FAILED: i32 = -1;

pub(super) fn configure(command: &mut Command, control: OwnedFd, result: OwnedFd) {
    // After fork, this path uses only raw system calls and stack buffers.
    unsafe {
        command.pre_exec(move || launch(control.as_raw_fd(), result.as_raw_fd()));
    }
}

fn launch(control: RawFd, result: RawFd) -> io::Result<()> {
    unsafe {
        let mut mask = MaybeUninit::uninit();
        libc::sigemptyset(mask.as_mut_ptr());
        let mut mask = mask.assume_init();
        libc::sigaddset(&mut mask, libc::SIGCHLD);
        let mut old = MaybeUninit::uninit();
        if libc::sigprocmask(libc::SIG_BLOCK, &mask, old.as_mut_ptr()) == -1
            || libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) == -1
        {
            return Err(io::Error::from_raw_os_error(libc::EOPNOTSUPP));
        }
        let old = old.assume_init();
        let signals = libc::signalfd(-1, &mask, libc::SFD_CLOEXEC | libc::SFD_NONBLOCK);
        let children = libc::open(
            c"/proc/thread-self/children".as_ptr(),
            libc::O_RDONLY | libc::O_CLOEXEC,
        );
        if signals < 0 || children < 0 {
            return Err(io::Error::from_raw_os_error(libc::EOPNOTSUPP));
        }
        // The supervisor must be able to reap children even when its caller
        // ignored SIGCHLD. Restore the original disposition in the exec child.
        let mut previous = MaybeUninit::uninit();
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = libc::SIG_DFL;
        if libc::sigaction(libc::SIGCHLD, &action, previous.as_mut_ptr()) == -1 {
            return Err(io::Error::last_os_error());
        }
        let root = libc::fork();
        if root < 0 {
            return Err(io::Error::last_os_error());
        }
        if root == 0 {
            if libc::sigaction(libc::SIGCHLD, previous.as_ptr(), std::ptr::null_mut()) == -1
                || libc::sigprocmask(libc::SIG_SETMASK, &old, std::ptr::null_mut()) == -1
                || libc::setsid() == -1
                || libc::ioctl(0, libc::TIOCSCTTY, 0) == -1
            {
                return Err(io::Error::last_os_error());
            }
            return Ok(());
        }

        // Release all host descriptors (including the standard library's
        // spawn-error pipe and every reference to the slave or master).
        libc::dup2(control, 0);
        libc::dup2(children, 1);
        libc::dup2(signals, 2);
        libc::dup2(result, 3);
        if libc::syscall(libc::SYS_close_range, 4u32, u32::MAX, 0u32) < 0 {
            let max = libc::sysconf(libc::_SC_OPEN_MAX);
            for fd in 4..max {
                libc::close(fd as RawFd);
            }
        }
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
        publish(run(root));
        libc::_exit(0);
    }
}

fn publish(status: i32) {
    let status = status.to_le();
    unsafe {
        libc::write(3, (&status as *const i32).cast(), size_of::<i32>());
    }
}

fn clock_ms() -> i128 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe {
        libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t);
    }
    i128::from(t.tv_sec) * 1000 + i128::from(t.tv_nsec) / 1_000_000
}

fn run(root: libc::pid_t) -> i32 {
    let mut outcome = None;
    let mut cleanup_start = None;
    let mut reported_failure = false;
    let mut fds = [
        libc::pollfd {
            fd: 0,
            events: libc::POLLIN,
            revents: 0,
        },
        libc::pollfd {
            fd: 2,
            events: libc::POLLIN,
            revents: 0,
        },
    ];
    loop {
        loop {
            let mut status = 0;
            let pid = unsafe { libc::waitpid(-1, &mut status, libc::WNOHANG) };
            if pid == root {
                outcome.get_or_insert(status);
            }
            if pid > 0 {
                continue;
            }
            if pid < 0 {
                match io::Error::last_os_error().raw_os_error() {
                    Some(libc::EINTR) => continue,
                    Some(libc::ECHILD) => return outcome.unwrap_or(FAILED),
                    _ => return FAILED,
                }
            }
            break;
        }
        if outcome.is_some() {
            let since = *cleanup_start.get_or_insert_with(clock_ms);
            let attempted = kill_children();
            if (!attempted || clock_ms() - since >= 2000) && !reported_failure {
                // Expose a fixed failure promptly; keep trying until there are
                // no children left, even if the owner has already gone away.
                publish(FAILED);
                reported_failure = true;
            }
        }
        // If the peer requests stop, first recheck waitpid: a root that had
        // already exited keeps its natural status. A child reparented during
        // cleanup can be silent, so rescan on a short bounded interval too.
        fds[0].fd = if outcome.is_none() { 0 } else { -1 };
        let timeout = if outcome.is_some() { 10 } else { -1 };
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), 2, timeout) };
        if ready < 0 {
            if io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            return FAILED;
        }
        if fds[0].revents != 0 && outcome.is_none() {
            let mut status = 0;
            let result = unsafe { libc::waitpid(root, &mut status, libc::WNOHANG) };
            if result == -1 && io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            outcome = Some(if result == root { status } else { STOPPED });
        }
        if fds[1].revents != 0 {
            let mut notification = MaybeUninit::<libc::signalfd_siginfo>::uninit();
            unsafe {
                libc::read(
                    2,
                    notification.as_mut_ptr().cast(),
                    size_of::<libc::signalfd_siginfo>(),
                );
            }
        }
    }
}

fn kill_children() -> bool {
    // All listed PIDs are *direct*, unreaped children of this single-threaded
    // supervisor. They cannot be recycled between this read and kill. When
    // they die their children become our direct children on the next pass.
    if unsafe { libc::lseek(1, 0, libc::SEEK_SET) } == -1 {
        return false;
    }
    let mut buf = [0u8; 4096];
    let mut pid = 0;
    loop {
        let n = unsafe { libc::read(1, buf.as_mut_ptr().cast(), buf.len()) };
        if n < 0 {
            if io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            return false;
        }
        if n == 0 {
            break;
        }
        for &b in &buf[..n as usize] {
            if b.is_ascii_digit() {
                pid = pid * 10 + i32::from(b - b'0');
            } else if pid > 0 {
                if !kill(pid) {
                    return false;
                }
                pid = 0;
            }
        }
    }
    pid == 0 || kill(pid)
}

fn kill(pid: i32) -> bool {
    (unsafe { libc::kill(pid, libc::SIGKILL) == 0 })
        || io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}
