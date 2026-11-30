use std::{
    ffi::CStr,
    fs::{File, OpenOptions},
    io,
    mem::MaybeUninit,
    os::{
        fd::RawFd,
        unix::{
            ffi::OsStrExt,
            fs::{MetadataExt, OpenOptionsExt},
        },
    },
    path::PathBuf,
};

unsafe extern "C" {
    fn devname_r(
        device: libc::dev_t,
        kind: libc::mode_t,
        buffer: *mut libc::c_char,
        length: libc::c_int,
    ) -> *mut libc::c_char;
}

pub(super) fn device(fd: RawFd) -> io::Result<u32> {
    if unsafe { libc::isatty(fd) } != 1 {
        return Err(io::Error::last_os_error());
    }
    let mut stat = MaybeUninit::uninit();
    if unsafe { libc::fstat(fd, stat.as_mut_ptr()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    let id = unsafe { stat.assume_init() }.st_rdev as u32;
    // /dev/tty is an indirect device, not the physical terminal's identity.
    // Its claim must conflict with stdin/stdout on that controlling terminal.
    if u64::from(id) == std::fs::metadata("/dev/tty")?.rdev() {
        let mut info = MaybeUninit::<libc::proc_bsdinfo>::uninit();
        let len = size_of::<libc::proc_bsdinfo>() as libc::c_int;
        let read = unsafe {
            libc::proc_pidinfo(
                libc::getpid(),
                libc::PROC_PIDTBSDINFO,
                0,
                info.as_mut_ptr().cast(),
                len,
            )
        };
        if read != len {
            return Err(if read <= 0 {
                io::Error::last_os_error()
            } else {
                io::Error::other("incomplete controlling terminal process information")
            });
        }
        return Ok(unsafe { info.assume_init() }.e_tdev);
    }
    Ok(id)
}

pub(super) fn open_terminal(controlling: bool) -> io::Result<File> {
    let path = if controlling {
        let terminal = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open("/dev/tty")?;
        let id = device(std::os::fd::AsRawFd::as_raw_fd(&terminal))?;
        let mut name = [0; libc::PATH_MAX as usize];
        if unsafe {
            devname_r(
                id as libc::dev_t,
                libc::S_IFCHR,
                name.as_mut_ptr(),
                name.len() as _,
            )
        }
        .is_null()
        {
            return Err(io::Error::last_os_error());
        }
        let name = unsafe { CStr::from_ptr(name.as_ptr()) };
        PathBuf::from("/dev").join(std::ffi::OsStr::from_bytes(name.to_bytes()))
    } else {
        if device(0)? != device(1)? {
            return Err(io::Error::from_raw_os_error(libc::ENOTTY));
        }
        let mut name = [0; libc::PATH_MAX as usize];
        let code = unsafe { libc::ttyname_r(0, name.as_mut_ptr(), name.len()) };
        if code != 0 {
            return Err(io::Error::from_raw_os_error(code));
        }
        let name = unsafe { CStr::from_ptr(name.as_ptr()) };
        PathBuf::from(std::ffi::OsStr::from_bytes(name.to_bytes()))
    };
    // /dev/fd/0 duplicates the inherited open-file description on Darwin.
    // Reopen the device itself so O_NONBLOCK cannot leak into Console's stdin.
    OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
}
