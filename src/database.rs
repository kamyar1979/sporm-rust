use std::fmt;
use std::marker::PhantomData;
use std::ops::{Deref, DerefMut};

use sqlx::Pool;
use sqlx::pool::PoolConnection;
use tokio::sync::{MappedMutexGuard, Mutex, MutexGuard};

use crate::__private::Driver;
use crate::{Error, Result};

/// The name of a database, and its kind. Derive it for an empty struct:
///
/// ```
/// #[derive(sporm::DatabaseName)]
/// struct Main;
/// ```
///
/// The kind is `Postgres`, unless you select another one with `#[sporm(driver = MySql)]`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not the name of a database",
    label = "not the name of a database",
    note = "add `#[derive(sporm::DatabaseName)]` to `{Self}`"
)]
pub trait DatabaseName {
    /// The kind of the database: [`Postgres`](sqlx::Postgres), or `MySql` for MySQL and MariaDB.
    type Driver: Driver;
}

/// Runs the calls of the `#[sporm::database]` traits: a [`Database`] or a [`Transaction`].
///
/// Accept `&impl MyDb` to write code which works with both.
pub trait Session: private::Acquire<<Self::Name as DatabaseName>::Driver> {
    /// The name of the database.
    type Name: DatabaseName;
}

impl<Name: DatabaseName> Session for Database<Name> {
    type Name = Name;
}

impl<Name: DatabaseName> Session for Transaction<Name> {
    type Name = Name;
}

/// A pool of connections to the database called `Name`. Cloning it is cheap, and shares the same pool.
///
/// The name selects the traits which can be used: `Database<Main>` has the ones with
/// `#[sporm::database(Main)]`.
pub struct Database<Name: DatabaseName> {
    pool: Pool<Name::Driver>,
    name: PhantomData<fn() -> Name>,
}

impl<Name: DatabaseName> Database<Name> {
    /// Connects to a URL like `postgres://user:password@localhost/database`, or `mysql://...`.
    ///
    /// To change the options of the pool, create it with [`sqlx`] and use [`Database::from`].
    pub async fn connect(url: &str) -> Result<Self> {
        let (scheme, _) = url.split_once(':').unwrap_or_default();
        let expected = <Name::Driver as sqlx::Database>::URL_SCHEMES;
        if !expected.contains(&scheme) {
            let message = format!("the URL of this database must start with `{}://`", expected.join("://` or `"));
            return Err(sqlx::Error::Configuration(message.into()).into());
        }
        Ok(Pool::connect(url).await?.into())
    }

    /// Starts a transaction. It is rolled back when dropped without a [`commit`](Transaction::commit).
    pub async fn begin(&self) -> Result<Transaction<Name>> {
        let transaction = self.pool.begin().await?;
        Ok(Transaction { inner: Mutex::new(transaction), name: PhantomData })
    }

    /// The pool, for queries which are not functions or procedures.
    pub fn pool(&self) -> &Pool<Name::Driver> {
        &self.pool
    }
}

impl<Name: DatabaseName> From<Pool<Name::Driver>> for Database<Name> {
    fn from(pool: Pool<Name::Driver>) -> Self {
        Self { pool, name: PhantomData }
    }
}

// Not derived, because that would need `Name: Clone` and `Name: Debug`.
impl<Name: DatabaseName> Clone for Database<Name> {
    fn clone(&self) -> Self {
        self.pool.clone().into()
    }
}

impl<Name: DatabaseName> fmt::Debug for Database<Name> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Database").field("pool", &self.pool).finish()
    }
}

/// A database transaction, started by [`Database::begin`].
///
/// Its calls must run one after another, otherwise they fail with [`Error::TransactionBusy`].
pub struct Transaction<Name: DatabaseName> {
    inner: Mutex<sqlx::Transaction<'static, Name::Driver>>,
    name: PhantomData<fn() -> Name>,
}

impl<Name: DatabaseName> Transaction<Name> {
    /// Saves the changes.
    pub async fn commit(self) -> Result<()> {
        Ok(self.inner.into_inner().commit().await?)
    }

    /// Discards the changes. Dropping the transaction does the same, but can not report errors.
    pub async fn rollback(self) -> Result<()> {
        Ok(self.inner.into_inner().rollback().await?)
    }
}

impl<Name: DatabaseName> fmt::Debug for Transaction<Name> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Transaction").finish_non_exhaustive()
    }
}

/// The connection of one call.
pub enum Connection<'a, Driver: sqlx::Database> {
    Pool(PoolConnection<Driver>),
    Transaction(MappedMutexGuard<'a, Driver::Connection>),
}

impl<Driver: sqlx::Database> Deref for Connection<'_, Driver> {
    type Target = Driver::Connection;

    fn deref(&self) -> &Driver::Connection {
        match self {
            Self::Pool(connection) => connection,
            Self::Transaction(connection) => connection,
        }
    }
}

impl<Driver: sqlx::Database> DerefMut for Connection<'_, Driver> {
    fn deref_mut(&mut self) -> &mut Driver::Connection {
        match self {
            Self::Pool(connection) => connection,
            Self::Transaction(connection) => connection,
        }
    }
}

pub(crate) mod private {
    use super::*;

    /// Not public, so that only this crate has sessions.
    pub trait Acquire<Driver: sqlx::Database>: Send + Sync {
        fn acquire(&self) -> impl Future<Output = Result<Connection<'_, Driver>>> + Send;
    }

    impl<Name: DatabaseName> Acquire<Name::Driver> for Database<Name> {
        async fn acquire(&self) -> Result<Connection<'_, Name::Driver>> {
            Ok(Connection::Pool(self.pool.acquire().await?))
        }
    }

    impl<Name: DatabaseName> Acquire<Name::Driver> for Transaction<Name> {
        async fn acquire(&self) -> Result<Connection<'_, Name::Driver>> {
            // Waiting would never end when the caller itself holds an unfinished stream.
            let transaction = self.inner.try_lock().map_err(|_| Error::TransactionBusy)?;
            Ok(Connection::Transaction(MutexGuard::map(transaction, |transaction| &mut **transaction)))
        }
    }
}
