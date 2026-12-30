use std::{fmt, path::PathBuf};

/// Any error that an AzimuthDB operation can return.
///
/// More variants may be added in later versions, so a `match` on this type
/// outside this crate needs a wildcard (`_`) arm.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// An operating system I/O operation failed.
    Io(std::io::Error),

    /// The key was empty. Keys must be at least 1 byte long.
    EmptyKey,

    /// The key was longer than the 4 KiB limit. Nothing was written.
    KeyTooLarge {
        /// Length of the rejected key, in bytes.
        len: usize,
    },

    /// The value was longer than the 1 MiB limit. Nothing was written.
    ValueTooLarge {
        /// Length of the rejected value, in bytes.
        len: usize,
    },

    /// A database file holds damage that a torn write can't explain.
    Corruption {
        /// The damaged file.
        file: PathBuf,
        /// Byte offset in the file where the damage was found.
        offset: u64,
        /// What was wrong at that offset.
        reason: &'static str,
    },

    /// A file uses a format version that this build can't read.
    UnsupportedVersion {
        /// The file with the unknown version.
        file: PathBuf,
        /// The version number found in the file's header.
        version: u32,
    },

    /// An earlier append or sync failed, so the database refuses all writes
    /// until it is reopened.
    WritesDisabled,

    /// The directory is already open in another `Db`, in this process or
    /// another one.
    AlreadyOpen,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(_e) => write!(f, "I/O error"),
            Error::EmptyKey => write!(f, "key must not be empty"),
            Error::KeyTooLarge { len } => write!(f, "key is {len} bytes. Limit is 4 KiB "),
            Error::ValueTooLarge { len } => write!(f, "value is {len} bytes.  Limit is 1 MiB"),
            Error::Corruption {
                file,
                offset,
                reason,
            } => write!(
                f,
                "file {} is corrupt at location {offset}, due to {reason}",
                file.display()
            ),
            Error::UnsupportedVersion { file, version } => write!(
                f,
                "file {} is unsupported version {version}",
                file.display()
            ),
            Error::WritesDisabled => write!(
                f,
                "writes are disabled after an earlier write or sync failure; reopen the database"
            ),
            Error::AlreadyOpen => write!(f, "database directory is already open"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            _ => None,
        }
    }
}

// Lets `?` convert an `io::Error` into our `Error`.
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

/// A [`Result`](std::result::Result) whose error type is [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error as _;
    use std::io;

    #[test]
    fn size_errors_report_the_length() {
        let key = Error::KeyTooLarge { len: 5000 }.to_string();
        assert!(key.contains("5000"), "message was: {key}");

        let value = Error::ValueTooLarge { len: 2_000_000 }.to_string();
        assert!(value.contains("2000000"), "message was: {value}");
    }

    #[test]
    fn corruption_reports_file_offset_and_reason() {
        let message = Error::Corruption {
            file: PathBuf::from("000001.wal"),
            offset: 42,
            reason: "bad checksum",
        }
        .to_string();

        assert!(message.contains("000001.wal"), "message was: {message}");
        assert!(message.contains("42"), "message was: {message}");
        assert!(message.contains("bad checksum"), "message was: {message}");
    }

    #[test]
    fn unsupported_version_reports_file_and_version() {
        let message = Error::UnsupportedVersion {
            file: PathBuf::from("000001.wal"),
            version: 7,
        }
        .to_string();

        assert!(message.contains("000001.wal"), "message was: {message}");
        assert!(message.contains("version 7"), "message was: {message}");
    }

    #[test]
    fn question_mark_converts_io_errors() {
        fn fails() -> Result<()> {
            Err(io::Error::from(io::ErrorKind::NotFound))?;
            Ok(())
        }

        let err = fails().unwrap_err();
        assert!(matches!(err, Error::Io(e) if e.kind() == io::ErrorKind::NotFound));
    }

    #[test]
    fn only_io_errors_have_a_source() {
        let err = Error::from(io::Error::other("disk on fire"));
        let source = err.source().expect("an I/O error should have a source");
        assert_eq!(source.to_string(), "disk on fire");

        assert!(Error::EmptyKey.source().is_none());
    }

    #[test]
    fn error_can_cross_threads() {
        fn assert_send_sync<T: Send + Sync + 'static>() {}
        assert_send_sync::<Error>();
    }
}
