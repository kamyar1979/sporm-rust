use std::fmt;

/// The result of a database call.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// The reason why a database call failed.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The database, the connection, or reading the result failed.
    Database(sqlx::Error),
    /// The transaction is already running another call, or a stream of it is not finished.
    ///
    /// A transaction has only one connection, so its calls must run one after another.
    TransactionBusy,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(error) => error.fmt(f),
            Self::TransactionBusy => {
                f.write_str("the transaction is busy: finish its running call or stream before the next call")
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            // `Display` already shows the message of the driver, so continue with its cause.
            Self::Database(error) => error.source(),
            Self::TransactionBusy => None,
        }
    }
}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}
