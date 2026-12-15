use std::fs::{File, OpenOptions};
#[cfg(unix)]
use std::os::fd::{FromRawFd, IntoRawFd, OwnedFd};
#[cfg(windows)]
use std::os::windows::io::{FromRawHandle, IntoRawHandle, OwnedHandle, RawHandle};

use crate::function::Opts;
use crate::types::list::{Array, List};
use crate::utils;

use utils::error::{Error, Status, err};
use utils::symbols::build_rc;

#[cfg(windows)]
fn open_rest(f: File) -> Status<List> {
    let handle = f.into_raw_handle();
    Ok(List::from(handle))
}

#[cfg(unix)]
fn open_rest(f: File) -> Status<List> {
    let fd = f.into_raw_fd();
    Ok(List::from(fd))
}

#[cfg(all(not(windows), not(unix)))]
fn open_rest(_: File) -> Status<List> {
    err!(Internal, "Unsupported operating system.")
}

#[inline(always)]
pub(crate) fn open_monad(a: List, _: &Opts) -> Status<List> {
    let path = a.as_str()?;
    let file = OpenOptions::new().read(true).write(true).open(path)?;
    open_rest(file)
}

#[inline(always)]
pub(crate) fn open_dyad(a: List, b: List, _: &Opts) -> Status<List> {
    let fl;

    match &a {
        List::Integers(i)
            if let [f] = i.list()
                && *f <= 0b_1111_i64 =>
        {
            fl = *f as u8
        }
        List::Booleans(b) if let [f] = b.list() => fl = *f as u8,
        List::String(c)
            if let [f] = c.list()
                && *f <= 0b_1111_u8 =>
        {
            fl = *f
        }
        List::String(c) => {
            let s = unsafe { str::from_utf8_unchecked(c.list()) };
            let mut n = 0;
            if s.contains('r') {
                n = n | 1;
            } // read
            if s.contains('w') {
                n = n | (1 << 1);
            } // write
            if s.contains('c') {
                n = n | (1 << 2);
            } // create
            if s.contains('a') {
                n = n | (1 << 3);
            } // append
            fl = n
        }
        _ => return err!(Value, "Invalid flags provided."),
    }
    let file = OpenOptions::new()
        .read(fl & 1 == 1)
        .write(fl >> 1 & 1 == 1)
        .create(fl >> 2 & 1 == 1)
        .append(fl >> 3 & 1 == 1)
        .open(b.as_str()?)?;
    open_rest(file)
}

#[inline(always)]
pub(crate) fn close_monad(a: List, _: &Opts) -> Status<List> {
    #[cfg(windows)]
    {
        let handle: Status<_> = (&a).into();
        drop(unsafe { OwnedHandle::from_raw_handle(handle?) });
        Ok(List::empty().into())
    }
    #[cfg(unix)]
    {
        let fd: Status<_> = (&a).into();
        drop(unsafe { OwnedFd::from_raw_fd(fd?) });
        Ok(List::empty().into())
    }
    #[cfg(all(not(windows), not(unix)))]
    {
        err!(Internal, "Unsupported operating system.")
    }
}

#[inline(always)]
pub(crate) fn close_dyad(_: List, _: List, _: &Opts) -> Status<List> {
    return err!(Argument, "Only one argument supported for '[]Fs.open'");
}

#[inline(always)]
pub(crate) fn read_monad(a: List, _: &Opts) -> Status<List> {
    read_rest(&a, None)
}

#[inline(always)]
pub(crate) fn read_dyad(a: List, b: List, _: &Opts) -> Status<List> {
    let Ok([size]) = b.listi() else {
        return err!(Value, "Invalid buffer size provided to '[]Fs.read'");
    };
    read_rest(&a, Some(*size as usize))
}

#[cfg(windows)]
fn read_rest(a: &List, size: Option<usize>) -> Status<List> {
    let data = match a.into() {
        Ok(handle) => utils::with_file(handle, |file| {
            let v = utils::read_bytes(file, size)?;
            let rc = build_rc(v.len(), |b| {
                b.extend(&v[..]);
                Ok(())
            })?;
            Ok::<_, Error>(Array::<u8>::new(rc, 1, smallvec::smallvec![v.len()]))
        }),
        _ if matches!(a, List::String(_)) => {
            let mut file = File::open(a.as_str()?)?;
            let v = utils::read_bytes(&mut file, size)?;
            let rc = build_rc(v.len(), |b| {
                b.extend(&v[..]);
                Ok(())
            })?;
            Ok::<_, Error>(Array::new(rc, 1, smallvec::smallvec![v.len()]))
        }
        _ => err!(Value, "Expected file handle or literal path."),
    };
    Ok(List::String(data?))
}

#[cfg(unix)]
fn read_rest(a: &List, size: Option<usize>) -> Status<List> {
    let data = match a.into() {
        Ok(fd) => utils::with_file(fd, |file| {
            let v = utils::read_bytes(file, size)?;
            let rc = build_rc(v.len(), |b| {
                b.extend(&v[..]);
                Ok(())
            })?;
            Ok::<_, utils::error::Error>(Array::<u8>::new(rc, 1, smallvec::smallvec![v.len()]))
        }),
        _ if matches!(a, List::String(_)) => {
            let mut file = File::open(a.as_str()?)?;
            let v = utils::read_bytes(&mut file, size)?;
            let rc = build_rc(v.len(), |b| {
                b.extend(&v[..]);
                Ok(())
            })?;
            Ok::<_, Error>(Array::new(rc, 1, smallvec::smallvec![v.len()]))
        }
        _ => err!(Value, "Expected file descriptor or literal path."),
    };
    Ok(List::String(data?))
}

#[cfg(all(not(windows), not(unix)))]
fn read_rest(_: &List, _: Option<usize>) -> Status<List> {
    err!(Internal, "Unsupported operating system.")
}
