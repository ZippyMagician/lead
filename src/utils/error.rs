use std::borrow::Cow;
use std::error;
use std::fmt::{self, Display};
use std::io;
use std::num::{ParseFloatError, ParseIntError};

#[derive(Clone, Debug)]
pub enum Error {
    NaN(Cow<'static, str>),
    MemoryFault(Cow<'static, str>),
    Syntax(Cow<'static, str>),
    Domain(Cow<'static, str>),
    Rank(Cow<'static, str>),
    Argument(Cow<'static, str>),
    Scope(Cow<'static, str>),
    Box,
    Value(Cow<'static, str>),
    Internal(Cow<'static, str>),
    // TODO: whatever else I need
}

#[macro_export]
macro_rules! err {
    ($type:ident, $msg:expr; ?) => {
        $crate::utils::error::Error::$type($msg.into())
    };

    ($type:ident, $msg:expr) => {
        Err($crate::utils::error::Error::$type($msg.into()))
    };

    ($type:ident, $msg:expr; !) => {
        $crate::utils::error::print_error($crate::utils::error::Error::$type($msg.into()))
    };

    ($type:ident) => {
        Err($crate::utils::error::Error::$type)
    };

    ($type:ident; !) => {
        $crate::utils::error::print_error($crate::utils::error::Error::$type)
    };
}

pub(crate) use err;

pub type Status<T = ()> = Result<T, Error>;

impl Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use Error::*;

        match self {
            MemoryFault(s) => write!(f, "MEMORY [-1]: {s}"),
            NaN(s) => write!(f, "NUMERIC [0]: {s}"),
            Syntax(s) => write!(f, "SYNTAX [1]: {s}"),
            Domain(s) => write!(f, "DOMAIN [2]: {s}"),
            Box => write!(f, "BOX [3]"),
            Value(s) => write!(f, "VALUE [4]: {s}"),
            Argument(s) => write!(f, "ARG [5]: {s}"),
            Scope(s) => write!(f, "SCOPE [6]: {s}"),
            Rank(s) => write!(f, "RANK [7]: {s}"),
            Internal(s) => write!(f, "INTERNAL [-1]: {s}"),
        }
    }
}

pub fn print_error(error: Error) -> ! {
    println!("{error}");
    std::process::exit(1);
}

impl error::Error for Error {}

impl From<ParseIntError> for Error {
    #[inline(always)]
    fn from(_: ParseIntError) -> Self {
        Self::NaN(Cow::Borrowed("Invalid integer."))
    }
}

impl From<ParseFloatError> for Error {
    #[inline(always)]
    fn from(_: ParseFloatError) -> Self {
        Self::NaN(Cow::Borrowed("Invalid float."))
    }
}

impl From<io::Error> for Error {
    #[inline(always)]
    fn from(value: io::Error) -> Self {
        Error::Internal(Cow::Owned(value.to_string().into()))
    }
}

impl From<std::str::Utf8Error> for Error {
    #[inline(always)]
    fn from(value: std::str::Utf8Error) -> Self {
        Error::Value(Cow::Owned(value.to_string()))
    }
}

use std::num::TryFromIntError;
impl From<TryFromIntError> for Error {
    #[inline(always)]
    fn from(_: TryFromIntError) -> Self {
        Error::Value(Cow::Borrowed("Invalid integer coersion"))
    }
}

impl<T> From<Error> for Status<T>
where
    T: Clone,
{
    fn from(value: Error) -> Self {
        Err(value)
    }
}
