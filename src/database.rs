use std::fmt;
use std::marker::PhantomData;
use std::ops::{Deref, DerefMut};

use sqlx::pool::PoolConnection;
use sqlx::{PgConnection, PgPool, Postgres};
use tokio::sync::{MappedMutexGuard, Mutex, MutexGuard};

use crate::{Error, Result};

/// Runs the calls of the `#[sporm::database]` traits: a [`Database`] or a [`Transaction`].
///
/// Accept `&impl MyDb` to write code which works with both.
pub trait Session: private::Acquire {
    /// The type which names the database.
    type Name;
}

impl<Name> Session for Database<Name> {
    type Name = Name;
}

impl<Name> Session for Transaction<Name> {
    type Name = Name;
}

/// A pool of connections to the database called `Name`. Cloning it is cheap, and shares the same pool.
///
/// `Name` is any type of yours, like `struct Main;`. It selects the traits which can be used:
/// the ones with `#[sporm::database(Main)]`.
pub struct Database<Name> {
    pool: PgPool,
    name: PhantomData<fn() -> Name>,
}

impl<Name> Database<Name> {
    /// Connects to a URL like `postgres://user:password@localhost/database`.
    ///
    /// To change the options of the pool, create it with [`sqlx`] and use [`Database::from`].
    pub async fn connect(url: &str) -> Result<Self> {
        Ok(PgPool::connect(url).await?.into())
    }

    /// Starts a transaction. It is rolled back when dropped without a [`commit`](Transaction::commit).
    pub async fn begin(&self) -> Result<Transaction<Name>> {
        let transaction = self.pool.begin().await?;
        Ok(Transaction { inner: Mutex::new(transaction), name: PhantomData })
    }

    /// The pool, for queries which are not functions or procedures.
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }
}

impl<Name> From<PgPool> for Database<Name> {
    fn from(pool: PgPool) -> Self {
        Self { pool, name: PhantomData }
    }
}

// Not derived, because that would need `Name: Clone` and `Name: Debug`.
impl<Name> Clone for Database<Name> {
    fn clone(&self) -> Self {
        self.pool.clone().into()
    }
}

impl<Name> fmt::Debug for Database<Name> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Database").field("pool", &self.pool).finish()
    }
}

/// A database transaction, started by [`Database::begin`].
///
/// Its calls must run one after another, otherwise they fail with [`Error::TransactionBusy`].
pub struct Transaction<Name> {
    inner: Mutex<sqlx::Transaction<'static, Postgres>>,
    name: PhantomData<fn() -> Name>,
}

impl<Name> Transaction<Name> {
    /// Saves the changes.
    pub async fn commit(self) -> Result<()> {
        Ok(self.inner.into_inner().commit().await?)
    }

    /// Discards the changes. Dropping the transaction does the same, but can not report errors.
    pub async fn rollback(self) -> Result<()> {
        Ok(self.inner.into_inner().rollback().await?)
    }
}

impl<Name> fmt::Debug for Transaction<Name> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Transaction").finish_non_exhaustive()
    }
}

/// The connection of one call.
pub enum Connection<'a> {
    Pool(PoolConnection<Postgres>),
    Transaction(MappedMutexGuard<'a, PgConnection>),
}

impl Deref for Connection<'_> {
    type Target = PgConnection;

    fn deref(&self) -> &PgConnection {
        match self {
            Self::Pool(connection) => connection,
            Self::Transaction(connection) => connection,
        }
    }
}

impl DerefMut for Connection<'_> {
    fn deref_mut(&mut self) -> &mut PgConnection {
        match self {
            Self::Pool(connection) => connection,
            Self::Transaction(connection) => connection,
        }
    }
}

pub(crate) mod private {
    use super::*;

    /// Not public, so that only this crate has sessions.
    pub trait Acquire: Send + Sync {
        fn acquire(&self) -> impl Future<Output = Result<Connection<'_>>> + Send;
    }

    impl<Name> Acquire for Database<Name> {
        async fn acquire(&self) -> Result<Connection<'_>> {
            Ok(Connection::Pool(self.pool.acquire().await?))
        }
    }

    impl<Name> Acquire for Transaction<Name> {
        async fn acquire(&self) -> Result<Connection<'_>> {
            // Waiting would never end when the caller itself holds an unfinished stream.
            let transaction = self.inner.try_lock().map_err(|_| Error::TransactionBusy)?;
            Ok(Connection::Transaction(MutexGuard::map(transaction, |transaction| &mut **transaction)))
        }
    }
}
