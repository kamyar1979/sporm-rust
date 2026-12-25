//! Used by the generated code. Not a public API.

use std::marker::PhantomData;

use async_stream::try_stream;
use futures_core::Stream;
use sqlx::{AssertSqlSafe, ColumnIndex, Decode as SqlDecode, FromRow, Row, Type, ValueRef};

use crate::{DatabaseName, Error, Result, Session};

type Query<Driver> = sqlx::query::Query<'static, Driver, <Driver as sqlx::Database>::Arguments>;

type DecodeFn<Driver, T> = fn(&<Driver as sqlx::Database>::Row) -> sqlx::Result<T>;

/// The databases which sporm supports.
pub trait Driver: sqlx::Database {
    /// Parameters are sent by name, so the ones with a default value can be left out.
    ///
    #[cfg_attr(feature = "mysql", doc = "```compile_fail")]
    #[cfg_attr(not(feature = "mysql"), doc = "```ignore")]
    /// #[derive(sporm::DatabaseName)]
    /// #[sporm(driver = MySql)]
    /// struct Main;
    ///
    /// #[sporm::database(Main)]
    /// trait MyDb {
    ///     async fn f(&self, #[sporm(default)] a: Option<i32>) -> sporm::Result<i32>;
    /// }
    /// ```
    const HAS_NAMED_PARAMETERS: bool;
    /// Functions can return rows, not only one value.
    ///
    #[cfg_attr(feature = "mysql", doc = "```compile_fail")]
    #[cfg_attr(not(feature = "mysql"), doc = "```ignore")]
    /// #[derive(sporm::DatabaseName)]
    /// #[sporm(driver = MySql)]
    /// struct Main;
    ///
    /// #[sporm::database(Main)]
    /// trait MyDb {
    ///     async fn f(&self) -> sporm::Result<Vec<i32>>;
    /// }
    /// ```
    const HAS_ROW_FUNCTIONS: bool;

    /// The macro does not know the kind of the database, so it generates the call for all of them.
    fn query(postgres: &'static str, mysql: &'static str) -> Query<Self>;

    fn execute(
        session: &impl Session<Name: DatabaseName<Driver = Self>>,
        query: Query<Self>,
    ) -> impl Future<Output = Result<()>> + Send;

    fn fetch_one<T>(
        session: &impl Session<Name: DatabaseName<Driver = Self>>,
        query: Query<Self>,
        decode: DecodeFn<Self, T>,
    ) -> impl Future<Output = Result<T>> + Send;

    fn fetch_optional<T>(
        session: &impl Session<Name: DatabaseName<Driver = Self>>,
        query: Query<Self>,
        decode: DecodeFn<Self, T>,
    ) -> impl Future<Output = Result<Option<T>>> + Send;

    fn fetch_all<T>(
        session: &impl Session<Name: DatabaseName<Driver = Self>>,
        query: Query<Self>,
        decode: DecodeFn<Self, T>,
    ) -> impl Future<Output = Result<Vec<T>>> + Send;

    fn fetch<T: Send, E: From<Error> + Send>(
        session: &impl Session<Name: DatabaseName<Driver = Self>>,
        query: Query<Self>,
        decode: DecodeFn<Self, T>,
    ) -> impl Stream<Item = Result<T, E>> + Send;
}

/// Implements the functions for one kind of database. A generic implementation would need to repeat many
/// bounds of sqlx.
macro_rules! driver {
    ($driver:ty, $select:expr, named_parameters: $named:literal, row_functions: $rows:literal) => {
        impl Driver for $driver {
            const HAS_NAMED_PARAMETERS: bool = $named;
            const HAS_ROW_FUNCTIONS: bool = $rows;

            fn query(postgres: &'static str, mysql: &'static str) -> Query<Self> {
                let select: fn(&'static str, &'static str) -> &'static str = $select;
                sqlx::query(select(postgres, mysql))
            }

            async fn execute(
                session: &impl Session<Name: DatabaseName<Driver = Self>>,
                query: Query<Self>,
            ) -> Result<()> {
                let mut connection = session.acquire().await?;
                query.execute(&mut *connection).await?;
                Ok(())
            }

            async fn fetch_one<T>(
                session: &impl Session<Name: DatabaseName<Driver = Self>>,
                query: Query<Self>,
                decode: DecodeFn<Self, T>,
            ) -> Result<T> {
                let mut connection = session.acquire().await?;
                let row = query.fetch_one(&mut *connection).await?;
                Ok(decode(&row)?)
            }

            async fn fetch_optional<T>(
                session: &impl Session<Name: DatabaseName<Driver = Self>>,
                query: Query<Self>,
                decode: DecodeFn<Self, T>,
            ) -> Result<Option<T>> {
                let mut connection = session.acquire().await?;
                match query.fetch_optional(&mut *connection).await? {
                    Some(row) if !is_null(&row)? => Ok(Some(decode(&row)?)),
                    _ => Ok(None),
                }
            }

            async fn fetch_all<T>(
                session: &impl Session<Name: DatabaseName<Driver = Self>>,
                query: Query<Self>,
                decode: DecodeFn<Self, T>,
            ) -> Result<Vec<T>> {
                let mut connection = session.acquire().await?;
                let rows = query.fetch_all(&mut *connection).await?;
                Ok(rows.iter().map(decode).collect::<sqlx::Result<_>>()?)
            }

            fn fetch<T: Send, E: From<Error> + Send>(
                session: &impl Session<Name: DatabaseName<Driver = Self>>,
                query: Query<Self>,
                decode: DecodeFn<Self, T>,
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
        }
    };
}

driver!(sqlx::Postgres, |postgres, _| postgres, named_parameters: true, row_functions: true);
#[cfg(feature = "mysql")]
driver!(sqlx::MySql, |_, mysql| mysql, named_parameters: false, row_functions: false);

/// A PostgreSQL function which returns one composite value, returns a row of nulls for `NULL`.
fn is_null<R: Row>(row: &R) -> sqlx::Result<bool>
where
    usize: ColumnIndex<R>,
{
    for index in 0..row.len() {
        if !row.try_get_raw(index)?.is_null() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Selects the way to read `T`, because models and values implement different traits.
///
/// The generated code calls `(&&Decode::<T, Driver>::new()).decode(row)`. The compiler looks for the method
/// on the type with the most references first, so it prefers [`DecodeRow`] to [`DecodeValue`].
pub struct Decode<T, Driver>(PhantomData<(T, Driver)>);

impl<T, Driver> Decode<T, Driver> {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(PhantomData)
    }
}

pub trait DecodeRow<T, Driver: sqlx::Database> {
    fn decode(&self, row: &Driver::Row) -> sqlx::Result<T>;
}

impl<T, Driver: sqlx::Database> DecodeRow<T, Driver> for &Decode<T, Driver>
where
    T: for<'r> FromRow<'r, Driver::Row>,
{
    fn decode(&self, row: &Driver::Row) -> sqlx::Result<T> {
        T::from_row(row)
    }
}

pub trait DecodeValue<T, Driver: sqlx::Database> {
    fn decode(&self, row: &Driver::Row) -> sqlx::Result<T>;
}

impl<T, Driver: sqlx::Database> DecodeValue<T, Driver> for Decode<T, Driver>
where
    T: for<'r> SqlDecode<'r, Driver> + Type<Driver>,
    usize: ColumnIndex<Driver::Row>,
{
    fn decode(&self, row: &Driver::Row) -> sqlx::Result<T> {
        row.try_get(0)
    }
}

/// Creates a PostgreSQL call without the parameters which use their default value.
///
/// `start` is the call up to its parameters. The parameters are quoted names, and whether they have a value.
pub fn query_with_defaults<D: Driver>(start: &'static str, parameters: &[(&'static str, bool)]) -> Query<D> {
    sqlx::query(AssertSqlSafe(call_with_defaults(start, parameters)))
}

fn call_with_defaults(start: &str, parameters: &[(&str, bool)]) -> String {
    let parameters: Vec<_> = parameters
        .iter()
        .filter(|(_, has_value)| *has_value)
        .enumerate()
        .map(|(index, (name, _))| format!("{name} => ${}", index + 1))
        .collect();
    format!("{start}({})", parameters.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parameters_without_value_are_left_out() {
        let call = |a, b, c| call_with_defaults("CALL \"f\"", &[("\"a\"", a), ("\"b\"", b), ("\"c\"", c)]);
        assert_eq!(call(true, true, true), r#"CALL "f"("a" => $1, "b" => $2, "c" => $3)"#);
        assert_eq!(call(true, false, true), r#"CALL "f"("a" => $1, "c" => $2)"#);
        assert_eq!(call(false, false, false), r#"CALL "f"()"#);
    }
}
