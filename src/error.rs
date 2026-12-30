use std::{fmt, path::PathBuf};

// Error class for AzimuthDB

#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    Io(std::io::Error),
    EmptyKey,
    KeyTooLarge {
        len: usize,
    },
    ValueTooLarge {
        len: usize,
    },
    Corruption {
        file: PathBuf,
        offset: u64,
        reason: &'static str,
    },
    UnsupportedVersion {
        file: PathBuf,
        version: u32,
    },
    WritesDisabled,
    AlreadyOpen,
}

// Implement Display for our Error class to allow Errors to be printed
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "I/O error: {e}"),
            Error::EmptyKey => write!(f, "Key must not be empty"),
            Error::KeyTooLarge { len } => write!(f, "Key is {len} bytes. Limit is 4 KiB "),
            Error::ValueTooLarge { len } => write!(f, "Value is {len} bytes.  Limit is 1 MiB"),
            Error::Corruption {
                file,
                offset,
                reason,
            } => write!(
                f,
                "File {} is corrupt at location {offset}, due to {reason}",
                file.display()
            ),
            Error::UnsupportedVersion { file, version } => write!(
                f,
                "File {} is unsupported version {version}",
                file.display()
            ),
            Error::WritesDisabled => write!(f, "Writes are currently disabled"),
            Error::AlreadyOpen => write!(f, "Already open"),
        }
    }
}

// Implement the standard Error class for portability
impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            _ => None,
        }
    }
}

// Implement ability to use ? nomenclature
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

// Alias to allow us to type less
pub type Result<T> = std::result::Result<T, Error>;
