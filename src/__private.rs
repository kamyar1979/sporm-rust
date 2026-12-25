//! Used by the generated code. Not a public API.

use std::marker::PhantomData;

use async_stream::try_stream;
use futures_core::Stream;
use sqlx::postgres::{PgArguments, PgRow};
use sqlx::{Decode as SqlDecode, FromRow, Postgres, Row, Type, ValueRef};

use crate::{Error, Result, Session};

pub type Query = sqlx::query::Query<'static, Postgres, PgArguments>;

type DecodeFn<T> = fn(&PgRow) -> sqlx::Result<T>;

pub fn query(sql: &'static str) -> Query {
    sqlx::query(sql)
}

pub async fn execute(session: &impl Session, query: Query) -> Result<()> {
    let mut connection = session.acquire().await?;
    query.execute(&mut *connection).await?;
    Ok(())
}

pub async fn fetch_one<T>(session: &impl Session, query: Query, decode: DecodeFn<T>) -> Result<T> {
    let mut connection = session.acquire().await?;
    let row = query.fetch_one(&mut *connection).await?;
    Ok(decode(&row)?)
}

pub async fn fetch_optional<T>(session: &impl Session, query: Query, decode: DecodeFn<T>) -> Result<Option<T>> {
    let mut connection = session.acquire().await?;
    match query.fetch_optional(&mut *connection).await? {
        Some(row) if !is_null(&row)? => Ok(Some(decode(&row)?)),
        _ => Ok(None),
    }
}

pub async fn fetch_all<T>(session: &impl Session, query: Query, decode: DecodeFn<T>) -> Result<Vec<T>> {
    let mut connection = session.acquire().await?;
    let rows = query.fetch_all(&mut *connection).await?;
    Ok(rows.iter().map(decode).collect::<sqlx::Result<_>>()?)
}

pub fn fetch<T: Send, E: From<Error> + Send>(
    session: &impl Session,
    query: Query,
    decode: DecodeFn<T>,
) -> impl Stream<Item = Result<T, E>> + Send {
    try_stream! {
        let mut connection = session.acquire().await?;
        let rows = query.fetch(&mut *connection);
        for await row in rows {
            let row = row.map_err(Error::from)?;
            yield decode(&row).map_err(Error::from)?;
        }
    }
}

/// A function which returns one composite value, returns a row of nulls for `NULL`.
fn is_null(row: &PgRow) -> sqlx::Result<bool> {
    for index in 0..row.len() {
        if !row.try_get_raw(index)?.is_null() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Selects the way to read `T`, because models and values implement different traits.
///
/// The generated code calls `(&&Decode::<T>::new()).decode(row)`. The compiler looks for the method on
/// the type with the most references first, so it prefers [`DecodeRow`] to [`DecodeValue`].
pub struct Decode<T>(PhantomData<T>);

impl<T> Decode<T> {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(PhantomData)
    }
}

pub trait DecodeRow<T> {
    fn decode(&self, row: &PgRow) -> sqlx::Result<T>;
}

impl<T: for<'r> FromRow<'r, PgRow>> DecodeRow<T> for &Decode<T> {
    fn decode(&self, row: &PgRow) -> sqlx::Result<T> {
        T::from_row(row)
    }
}

pub trait DecodeValue<T> {
    fn decode(&self, row: &PgRow) -> sqlx::Result<T>;
}

impl<T: for<'r> SqlDecode<'r, Postgres> + Type<Postgres>> DecodeValue<T> for Decode<T> {
    fn decode(&self, row: &PgRow) -> sqlx::Result<T> {
        row.try_get(0)
    }
}
