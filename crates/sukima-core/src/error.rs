//! Errors shared by the crates that read books.

/// Anything that can go wrong while a book is read or stored.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The file could not be read or written.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    /// The file is not a format Sukima imports.
    #[error("unsupported format: {0}")]
    Unsupported(String),

    /// The file claims a format but its contents do not hold together.
    #[error("corrupt book: {0}")]
    Corrupt(String),

    /// The text could not be decoded.
    #[error("text encoding: {0}")]
    Encoding(String),

    /// A source answered with something Sukima does not understand.
    #[error("unexpected response: {0}")]
    Protocol(String),
}

/// [`Error`] with the default type parameter, for the common case.
pub type Result<T, E = Error> = std::result::Result<T, E>;
