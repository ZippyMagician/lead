use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Seek, SeekFrom, Write};
#[cfg(unix)]
use std::os::fd::{FromRawFd, IntoRawFd, OwnedFd};
#[cfg(windows)]
use std::os::windows::io::{FromRawHandle, IntoRawHandle, OwnedHandle, RawHandle};
use std::rc::Rc;

use crate::function::Opts;
use crate::types::Type;
use crate::types::list::{Array, List};
use crate::types::scalar::{self, Boxed, Scalar};
use crate::utils;

use utils::error::{Error, Status, err};
use utils::list::iter_ints;
use utils::symbols::build_rc;

use smallvec::smallvec;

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
    err!(Internal, "'[]Fs.open' unsupported operating system.")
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
        _ => return err!(Value, "'[]Fs.open' invalid flags provided."),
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
        Ok(Array::scalar(true).into())
    }
    #[cfg(unix)]
    {
        let fd: Status<_> = (&a).into();
        drop(unsafe { OwnedFd::from_raw_fd(fd?) });
        Ok(Array::scalar(true).into())
    }
    #[cfg(all(not(windows), not(unix)))]
    {
        err!(Internal, "'[]Fs.close' unsupported operating system.")
    }
}

#[inline(always)]
pub(crate) fn close_dyad(_: List, _: List, _: &Opts) -> Status<List> {
    return err!(Argument, "'[]Fs.close' only 1 arg supported.");
}

#[inline(always)]
pub(crate) fn read_monad(a: List, _: &Opts) -> Status<List> {
    read_rest(&a, None)
}

#[inline(always)]
pub(crate) fn read_dyad(a: List, b: List, _: &Opts) -> Status<List> {
    let Ok([size]) = a.listi() else {
        return err!(Value, "'[]Fs.read' invalid buffer size provided.");
    };
    read_rest(&b, Some(*size as usize))
}

#[cfg(any(windows, unix))]
fn read_rest(a: &List, size: Option<usize>) -> Status<List> {
    let data = match a.into() {
        Ok(descriptor) => utils::with_file(descriptor, |file| {
            let v = utils::read_bytes(file, size)?;
            let rc = build_rc(v.len(), |b| {
                b.extend(&v[..]);
                Ok(())
            })?;
            Ok::<_, utils::error::Error>(Array::new(rc, 1, smallvec![v.len()]))
        }),
        _ if a.get_type() == b'C' => {
            let mut file = File::open(a.as_str()?)?;
            let v = utils::read_bytes(&mut file, size)?;
            let rc = build_rc(v.len(), |b| {
                b.extend(&v[..]);
                Ok(())
            })?;
            Ok::<_, Error>(Array::new(rc, 1, smallvec![v.len()]))
        }
        _ => {
            if cfg!(unix) {
                err!(Value, "'[]Fs.read' expected file descriptor or literal path.")
            } else {
                err!(Value, "'[]Fs.read' expected file handle or literal path.")
            }
        }
    };
    Ok(List::String(data?))
}

#[cfg(all(not(windows), not(unix)))]
fn read_rest(_: &List, _: Option<usize>) -> Status<List> {
    err!(Internal, "'[]Fs.read' unsupported operating system.")
}

#[cfg(any(windows, unix))]
pub(crate) fn lines_monad(a: List, o: &Opts) -> Status<List> {
    let data: Status<Rc<[Boxed]>> = match (&a).into() {
        Ok(descriptor) => utils::with_file(descriptor, |file| {
            BufReader::new(file)
                .lines()
                .map(|line| scalar::boxed(o.a, List::string(line?.as_str())))
                .collect()
        }),
        _ if a.get_type() == b'C' => {
            let file = File::open(a.as_str()?)?;
            BufReader::new(file)
                .lines()
                .map(|line| scalar::boxed(o.a, List::string(line?.as_str())))
                .collect()
        }
        _ => {
            if cfg!(windows) {
                return err!(Value, "'[]Fs.lines' expected file handle or literal path.");
            } else {
                return err!(Value, "'[]Fs.lines' expected file descriptor or literal path.");
            }
        }
    };

    let data = data?;
    let size = data.len();
    Ok(List::Boxes(Array::new(data, 1, smallvec![size])))
}

#[cfg(all(not(windows), not(unix)))]
pub(crate) fn lines_monad(_: List, _: &Opts) -> Status<List> {
    err!(Internal, "'[]Fs.lines' unsupported operating system.")
}

pub(crate) fn lines_dyad(_: List, _: List, _: &Opts) -> Status<List> {
    err!(Argument, "'[]Fs.lines' takes only 1 arg.")
}

pub(crate) fn seek_monad(_: List, _: &Opts) -> Status<List> {
    err!(Argument, "'[]Fs.seek' takes 2 args.")
}

#[cfg(any(windows, unix))]
pub(crate) fn seek_dyad(a: List, b: List, _: &Opts) -> Status<List> {
    let pos = match a.len() {
        1 => SeekFrom::Current(iter_ints!(a, |it| it.next().unwrap())),
        2 => {
            let (dir, dist) = iter_ints!(a, |it| (it.next().unwrap(), it.next().unwrap()));
            match dir {
                -1 => SeekFrom::End(dist),
                0 => SeekFrom::Current(dist),
                1 if dist >= 0 => SeekFrom::Start(dist as u64),
                _ => return err!(Domain, "'[]Fs.seek' invalid direction/distance."),
            }
        }
        _ => return err!(Domain, "'[]Fs.seek' invalid direction/distance."),
    };

    match (&b).into() {
        Ok(descriptor) => utils::with_file(descriptor, |file| {
            file.seek(pos).map(|n| Array::scalar(n as i64)).map_err(|e| e.into())
        }),
        _ => {
            if cfg!(windows) {
                return err!(Value, "'[]Fs.seek' expected file handle or literal path.");
            } else {
                return err!(Value, "'[]Fs.seek' expected file descriptor or literal path.");
            }
        }
    }
}

#[cfg(all(not(windows), not(unix)))]
pub(crate) fn seek_dyad(_: List, _: List, _: &Opts) -> Status<List> {
    err!(Internal, "'[]Fs.seek' unsupported operating system.")
}

pub(crate) fn write_monad(_: Type, _: &Opts) -> Status<Type> {
    err!(Internal, "'[]Fs.write' expected 2 args.")
}

#[cfg(any(windows, unix))]
pub(crate) fn write_dyad(a: Type, b: Type, _: &Opts) -> Status<Type> {
    match a.as_list()?.into() {
        Ok(descriptor) => Ok(Array::scalar(utils::with_file(descriptor, |file| match b {
            Type::List(List::String(s)) => file.write(s.list()),
            other => {
                let fmt = other.to_string();
                file.write(fmt.as_bytes())
            }
        })? as i64)
        .into()),
        _ if matches!(a, Type::List(List::String(_))) => unsafe {
            let mut file = File::open(a.as_list_unchecked().as_str()?)?;
            Ok(Array::scalar(match b {
                Type::List(List::String(s)) => file.write(s.list()),
                other => {
                    let fmt = other.to_string();
                    file.write(fmt.as_bytes())
                }
            }? as i64)
            .into())
        },
        _ => {
            if cfg!(windows) {
                return err!(Value, "'[]Fs.write' expected file handle or literal path.");
            } else {
                return err!(Value, "'[]Fs.write' expected file descriptor or literal path.");
            }
        }
    }
}

#[cfg(all(not(windows), not(unix)))]
pub(crate) fn write_dyad(a: Type, b: Type, _: &Opts) -> Status<Type> {
    err!(Internal, "'[]Fs.write' unsupported operating system.")
}
