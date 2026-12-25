# Sporm

Sporm is a small stored procedure ORM for Rust: call PostgreSQL functions and
procedures as ordinary trait methods.

It is the Rust version of [Sporm for .NET](https://github.com/kamyar1979/sporm).
A macro generates the calls when your code compiles, so there is no reflection
and no proxy at runtime. It uses [sqlx](https://github.com/launchbadge/sqlx) for
connections and types.

## Example

```sql
CREATE FUNCTION add(a integer, b integer) RETURNS integer
LANGUAGE SQL RETURN a + b;

CREATE FUNCTION find_user(user_id bigint) RETURNS SETOF users
LANGUAGE SQL AS 'SELECT * FROM users WHERE id = user_id';

CREATE PROCEDURE rename_user(user_id bigint, new_name text)
LANGUAGE SQL AS 'UPDATE users SET name = new_name WHERE id = user_id';
```

```rust,no_run
use sporm::{Database, FromRow, Result};

#[derive(Debug, FromRow)]
pub struct User {
    pub id: i64,
    #[sporm(name = "username")]
    pub login: String,
    pub name: Option<String>,
}

/// The name of the database
pub struct Main;

#[sporm::database(Main)]
pub trait MyDb {
    async fn add(&self, a: i32, b: i32) -> Result<i32>;
    async fn find_user(&self, user_id: i64) -> Result<Option<User>>;

    #[sporm(procedure)]
    async fn rename_user(&self, user_id: i64, new_name: &str) -> Result<()>;
}

# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
let db = Database::<Main>::connect("postgres://postgres:secret@localhost/example").await?;

assert_eq!(db.add(6, 7).await?, 13);

db.rename_user(1, "Kamyar").await?;
println!("{:?}", db.find_user(1).await?);
# Ok(())
# }
```

Create the `Database` once and share it: it is a pool of connections.

## More Than One Database

Each database has a type as its name, and each trait belongs to one database. The
name connects the trait to the variable:

```rust,no_run
use sporm::{Database, Result};

pub struct Shop;
pub struct Billing;

#[sporm::database(Shop)]
pub trait Products {
    async fn count_products(&self) -> Result<i64>;
}

#[sporm::database(Billing)]
pub trait Invoices {
    async fn count_invoices(&self) -> Result<i64>;
}

# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
let shop = Database::<Shop>::connect("postgres://postgres:secret@shop.example/shop").await?;
let billing = Database::<Billing>::connect("postgres://postgres:secret@billing.example/billing").await?;

shop.count_products().await?;
billing.count_invoices().await?;
// shop.count_invoices() does not compile
# Ok(())
# }
```

A database can have many traits. Several servers with the same functions, like
replicas or tenants, can share one name: connect once for each server.

## Results

The return type selects how the result is read:

| Return type | Result |
|---|---|
| `Result<()>` | nothing |
| `Result<T>` | the first row; no rows is an error |
| `Result<Option<T>>` | the first row, or `None` for no rows or `NULL` |
| `Result<Vec<T>>` | all rows |
| `impl Stream<Item = Result<T>> + Send` | rows, one by one; the method is not `async` |

`T` can be a struct with `#[derive(FromRow)]`, a tuple, or a value which sqlx can
read from one column. `Vec<u8>` is a `bytea` value, not a list.

`Result` can have your own error type, if it implements `From<sporm::Error>`.

## Names

Parameters are sent by name, so the arguments of the method must have the names
of the parameters of the function. Use `#[sporm(name = "...")]` when a function,
a parameter or a column has another name:

```rust
# struct Main;
#[sporm::database(Main)]
pub trait Accounting {
    #[sporm(name = "accounting.add")]
    async fn add_amounts(&self, #[sporm(name = "p_first")] first: i64, second: i64) -> sporm::Result<i64>;
}
```

Names are quoted, so they must have the exact case of the name in the database.
PostgreSQL uses lower case for names which were created without quotes.

## Transactions

The same traits work on a transaction. It is rolled back if you do not commit it:

```rust,no_run
# use sporm::{Database, Result};
# struct Main;
#[sporm::database(Main)]
pub trait Bank {
    async fn withdraw(&self, account: i64, amount: i64) -> Result<()>;
    async fn deposit(&self, account: i64, amount: i64) -> Result<()>;
}

// Works with a `Database`, a `Transaction`, or your own implementation in tests
async fn transfer(db: &impl Bank, from: i64, to: i64, amount: i64) -> Result<()> {
    db.withdraw(from, amount).await?;
    db.deposit(to, amount).await
}

# async fn example(db: Database<Main>) -> Result<()> {
let transaction = db.begin().await?;
transfer(&transaction, 1, 2, 100).await?;
transaction.commit().await?;
# Ok(())
# }
```

A transaction has one connection, so its calls must run one after another. A call
fails with `Error::TransactionBusy` while another call or stream is running.

## Procedures

`#[sporm(procedure)]` uses `CALL`. A procedure returns its `INOUT` parameters as a
row, so you can read them with a struct, a tuple, or a single value. Parameters
which are only `OUT` are not supported yet.

## Limits

- Only PostgreSQL, on the Tokio runtime
- `Vec<T>` always means rows. To read an array, use a struct with an array field
- Functions with an unnamed parameter can not be called

Methods with a body are left as they are, so a trait can have its own helpers.

Encrypted connections are enabled by the default `tls` feature.

## Development

```sh
cargo test
SPORM_TEST_DATABASE_URL=postgres://postgres:secret@localhost/postgres \
    cargo test -- --include-ignored
```

The tests which need a database are ignored by default. They recreate the
schemas `sporm_test` and `sporm_other`.

## License

Apache-2.0
