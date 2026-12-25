//! Tests with a real database, see the README.

use futures_util::{StreamExt, TryStreamExt};
use sporm::sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sporm::{Database, DatabaseName, Error, FromRow, Result, Stream};
use tokio::sync::OnceCell;

const SCHEMA: &str = r#"
DROP SCHEMA IF EXISTS sporm_test CASCADE;
CREATE SCHEMA sporm_test;
SET search_path = sporm_test;
CREATE TABLE users (id bigint PRIMARY KEY, username text NOT NULL, name text);
INSERT INTO users VALUES (1, 'kamyar1979', 'Kamyar'), (2, 'guest', NULL);
CREATE FUNCTION add(a integer, b integer) RETURNS integer LANGUAGE sql AS 'SELECT a + b';
CREATE FUNCTION nothing() RETURNS integer LANGUAGE sql AS 'SELECT NULL::integer';
CREATE FUNCTION get_users() RETURNS SETOF users LANGUAGE sql AS 'SELECT * FROM users WHERE id < 100 ORDER BY id';
CREATE FUNCTION find_user(user_id bigint) RETURNS SETOF users LANGUAGE sql AS 'SELECT * FROM users WHERE id = user_id';
CREATE FUNCTION find_one(user_id bigint) RETURNS users LANGUAGE sql AS 'SELECT * FROM users WHERE id = user_id';
CREATE FUNCTION numbers(count integer) RETURNS SETOF integer LANGUAGE sql AS 'SELECT generate_series(1, count)';
CREATE FUNCTION names() RETURNS SETOF text LANGUAGE sql AS 'SELECT name FROM users WHERE id < 100 ORDER BY id';
CREATE FUNCTION limits(OUT low integer, OUT high integer) LANGUAGE sql AS 'SELECT 1, 9';
CREATE FUNCTION bytes(value text) RETURNS bytea LANGUAGE sql AS 'SELECT convert_to(value, ''UTF8'')';
CREATE FUNCTION total("values" bigint[]) RETURNS bigint LANGUAGE sql AS 'SELECT sum(v)::bigint FROM unnest("values") v';
CREATE FUNCTION "match"("type" text, query text) RETURNS text LANGUAGE sql AS 'SELECT "type" || query';
CREATE FUNCTION mixed(p_value integer) RETURNS integer LANGUAGE sql AS 'SELECT p_value * 2';
CREATE FUNCTION add_user(id bigint, username text) RETURNS void LANGUAGE sql AS 'INSERT INTO users VALUES (id, username)';
CREATE FUNCTION fail() RETURNS integer LANGUAGE plpgsql AS 'BEGIN RAISE EXCEPTION ''broken spell''; END';
CREATE PROCEDURE rename_user(user_id bigint, new_name text) LANGUAGE sql AS 'UPDATE users SET name = new_name WHERE id = user_id';
CREATE PROCEDURE double(INOUT value integer) LANGUAGE plpgsql AS 'BEGIN value := value * 2; END';
CREATE FUNCTION page(first integer, size integer DEFAULT 10, label text DEFAULT 'none') RETURNS text LANGUAGE sql
    AS 'SELECT first || ''/'' || size || ''/'' || coalesce(label, ''null'')';
CREATE PROCEDURE reset_name(user_id bigint, new_name text DEFAULT 'reset') LANGUAGE sql
    AS 'UPDATE users SET name = new_name WHERE id = user_id';
DROP SCHEMA IF EXISTS sporm_other CASCADE;
CREATE SCHEMA sporm_other;
CREATE FUNCTION sporm_other.add(a integer, b integer) RETURNS integer LANGUAGE sql AS 'SELECT a + b + 1000';
"#;

#[derive(Debug, PartialEq, FromRow)]
struct User {
    id: i64,
    #[sporm(name = "username")]
    login: String,
    name: Option<String>,
}

#[derive(Debug)]
struct AppError(String);

impl From<Error> for AppError {
    fn from(error: Error) -> Self {
        Self(error.to_string())
    }
}

#[derive(DatabaseName)]
struct Main;
#[derive(DatabaseName)]
struct Other;

#[sporm::database(Other)]
trait OtherDb {
    async fn add(&self, a: i32, b: i32) -> Result<i32>;
}

#[sporm::database(Main)]
trait TestDb {
    async fn add(&self, a: i32, b: i32) -> Result<i32>;
    async fn nothing(&self) -> Result<Option<i32>>;
    #[sporm(name = "nothing")]
    async fn required(&self) -> Result<i32>;

    async fn get_users(&self) -> Result<Vec<User>>;
    #[sporm(name = "get_users")]
    fn stream_users(&self) -> impl Stream<Item = Result<User>> + Send;
    #[sporm(name = "numbers")]
    fn stream_numbers(&self, count: i32) -> impl Stream<Item = Result<i32, AppError>> + Send;

    async fn find_user(&self, user_id: i64) -> Result<Option<User>>;
    #[sporm(name = "find_user")]
    async fn get_user(&self, user_id: i64) -> Result<User>;
    async fn find_one(&self, user_id: i64) -> Result<Option<User>>;

    async fn numbers(&self, count: i32) -> Result<Vec<i32>>;
    async fn names(&self) -> Result<Vec<Option<String>>>;
    async fn limits(&self) -> Result<(i32, i32)>;
    async fn bytes(&self, value: &str) -> Result<Vec<u8>>;
    async fn total(&self, values: &[i64]) -> Result<i64>;

    // Rust keywords, and an argument with the name of a variable of the generated code
    async fn r#match(&self, r#type: &str, query: String) -> Result<String>;
    #[sporm(name = "sporm_test.mixed")]
    async fn with_names(&self, #[sporm(name = "p_value")] value: i32) -> Result<i32>;

    async fn add_user(&self, id: i64, username: &str) -> Result<()>;
    async fn fail(&self) -> Result<i32, AppError>;

    #[sporm(procedure)]
    async fn rename_user(&self, user_id: i64, new_name: Option<&str>) -> Result<()>;
    #[sporm(procedure)]
    async fn double(&self, value: i32) -> Result<i32>;

    async fn page(
        &self,
        first: i32,
        #[sporm(default)] size: Option<i32>,
        #[sporm(default)] label: Option<Option<&str>>,
    ) -> Result<String>;
    #[sporm(procedure)]
    async fn reset_name(&self, user_id: i64, #[sporm(default, name = "new_name")] name: Option<String>) -> Result<()>;

    async fn add_three(&self, a: i32, b: i32, c: i32) -> Result<i32> {
        self.add(self.add(a, b).await?, c).await
    }

    #[cfg(any())]
    async fn disabled(&self) -> Result<MissingType>;
}

async fn connect() -> Database<Main> {
    connect_to("sporm_test").await
}

/// Each schema is used like a separate database.
async fn connect_to<Name: DatabaseName<Driver = sporm::Postgres>>(schema: &str) -> Database<Name> {
    static SETUP: OnceCell<()> = OnceCell::const_new();

    let url = std::env::var("SPORM_TEST_DATABASE_URL").expect("SPORM_TEST_DATABASE_URL is not set");
    let options: PgConnectOptions = url.parse().expect("SPORM_TEST_DATABASE_URL is not valid");
    SETUP
        .get_or_init(|| async {
            let db = Database::<Main>::connect(&url).await.unwrap();
            sporm::sqlx::raw_sql(SCHEMA).execute(db.pool()).await.unwrap();
        })
        .await;
    PgPoolOptions::new()
        .max_connections(2)
        .acquire_timeout(std::time::Duration::from_secs(5))
        .connect_with(options.options([("search_path", schema)]))
        .await
        .unwrap()
        .into()
}

fn kamyar() -> User {
    User { id: 1, login: "kamyar1979".into(), name: Some("Kamyar".into()) }
}

#[tokio::test]
#[ignore = "needs a database"]
async fn values() {
    let db = connect().await;
    assert_eq!(db.add(6, 7).await.unwrap(), 13);
    assert_eq!(db.add_three(1, 2, 3).await.unwrap(), 6);
    assert_eq!(db.nothing().await.unwrap(), None);
    assert!(db.required().await.is_err());
    assert_eq!(db.limits().await.unwrap(), (1, 9));
    assert_eq!(db.bytes("hi").await.unwrap(), b"hi");
    assert_eq!(db.total(&[1, 2, 3]).await.unwrap(), 6);
}

#[tokio::test]
#[ignore = "needs a database"]
async fn two_databases_can_have_the_same_functions() {
    let main = connect().await;
    let other = connect_to::<Other>("sporm_other").await;
    assert_eq!(main.add(1, 2).await.unwrap(), 3);
    assert_eq!(other.add(1, 2).await.unwrap(), 1003);

    let (main, other) = (main.begin().await.unwrap(), other.begin().await.unwrap());
    assert_eq!(main.add(1, 2).await.unwrap(), 3);
    assert_eq!(other.add(1, 2).await.unwrap(), 1003);
}

#[tokio::test]
#[ignore = "needs a database"]
async fn rows() {
    let db = connect().await;
    let users = db.get_users().await.unwrap();
    assert_eq!(users.len(), 2);
    assert_eq!(users[0], kamyar());
    assert_eq!(users[1].name, None);
    assert_eq!(db.numbers(3).await.unwrap(), [1, 2, 3]);
    assert_eq!(db.numbers(0).await.unwrap(), []);
    assert_eq!(db.names().await.unwrap(), [Some("Kamyar".to_string()), None]);
}

#[tokio::test]
#[ignore = "needs a database"]
async fn single_and_missing_rows() {
    let db = connect().await;
    assert_eq!(db.find_user(1).await.unwrap(), Some(kamyar()));
    assert_eq!(db.find_user(404).await.unwrap(), None);
    assert_eq!(db.get_user(1).await.unwrap(), kamyar());
    assert!(matches!(db.get_user(404).await, Err(Error::Database(sporm::sqlx::Error::RowNotFound))));
    // Not a set, so PostgreSQL returns a row of nulls
    assert_eq!(db.find_one(1).await.unwrap(), Some(kamyar()));
    assert_eq!(db.find_one(404).await.unwrap(), None);
}

#[tokio::test]
#[ignore = "needs a database"]
async fn streams() {
    let db = connect().await;
    let users: Vec<_> = db.stream_users().try_collect().await.unwrap();
    assert_eq!(users.len(), 2);

    // Unfinished streams must give their connection back to the pool, which has only two
    for _ in 0..10 {
        let mut numbers = std::pin::pin!(db.stream_numbers(10_000));
        assert_eq!(numbers.next().await.unwrap().unwrap(), 1);
    }
    assert_eq!(db.add(1, 1).await.unwrap(), 2);
}

#[tokio::test]
#[ignore = "needs a database"]
async fn names() {
    let db = connect().await;
    assert_eq!(db.r#match("a", "b".into()).await.unwrap(), "ab");
    assert_eq!(db.with_names(4).await.unwrap(), 8);
}

#[tokio::test]
#[ignore = "needs a database"]
async fn procedures() {
    let db = connect().await;
    assert_eq!(db.double(21).await.unwrap(), 42);

    db.add_user(100, "renamed").await.unwrap();
    db.rename_user(100, Some("New")).await.unwrap();
    assert_eq!(db.get_user(100).await.unwrap().name.as_deref(), Some("New"));
    db.rename_user(100, None).await.unwrap();
    assert_eq!(db.get_user(100).await.unwrap().name, None);
}

#[tokio::test]
#[ignore = "needs a database"]
async fn default_values() {
    let db = connect().await;
    assert_eq!(db.page(1, None, None).await.unwrap(), "1/10/none");
    assert_eq!(db.page(1, Some(5), None).await.unwrap(), "1/5/none");
    assert_eq!(db.page(1, None, Some(Some("a"))).await.unwrap(), "1/10/a");
    // `NULL` is a value, not the default
    assert_eq!(db.page(1, Some(5), Some(None)).await.unwrap(), "1/5/null");

    db.add_user(300, "default").await.unwrap();
    db.reset_name(300, None).await.unwrap();
    assert_eq!(db.get_user(300).await.unwrap().name.as_deref(), Some("reset"));
    db.reset_name(300, Some("given".into())).await.unwrap();
    assert_eq!(db.get_user(300).await.unwrap().name.as_deref(), Some("given"));
}

#[tokio::test]
async fn urls_of_another_kind_of_database_are_rejected() {
    let error = Database::<Main>::connect("mysql://localhost/test").await.unwrap_err();
    assert!(error.to_string().contains("postgres://"), "{error}");
}

#[tokio::test]
#[ignore = "needs a database"]
async fn errors() {
    let db = connect().await;
    let AppError(message) = db.fail().await.unwrap_err();
    assert!(message.contains("broken spell"), "{message}");
}

#[tokio::test]
#[ignore = "needs a database"]
async fn transactions() {
    let db = connect().await;

    let transaction = db.begin().await.unwrap();
    transaction.add_user(200, "dropped").await.unwrap();
    assert!(transaction.find_user(200).await.unwrap().is_some());
    assert!(db.find_user(200).await.unwrap().is_none());
    drop(transaction);
    assert!(db.find_user(200).await.unwrap().is_none());

    let transaction = db.begin().await.unwrap();
    transaction.add_user(201, "rolled back").await.unwrap();
    transaction.rollback().await.unwrap();
    assert!(db.find_user(201).await.unwrap().is_none());

    let transaction = db.begin().await.unwrap();
    transaction.add_user(202, "committed").await.unwrap();
    transaction.commit().await.unwrap();
    assert!(db.find_user(202).await.unwrap().is_some());
}

#[tokio::test]
#[ignore = "needs a database"]
async fn busy_transactions_fail_instead_of_waiting_forever() {
    let db = connect().await;
    let transaction = db.begin().await.unwrap();
    {
        let mut users = std::pin::pin!(transaction.stream_users());
        assert!(users.next().await.unwrap().is_ok());
        assert!(matches!(transaction.add(1, 2).await, Err(Error::TransactionBusy)));
    }
    assert_eq!(transaction.add(1, 2).await.unwrap(), 3);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a database"]
async fn calls_can_be_spawned_from_generic_code() {
    async fn sum(db: impl TestDb + Clone + Send + Sync + 'static) -> i32 {
        let tasks = (0..20).map(|i| {
            let db = db.clone();
            tokio::spawn(async move { db.add(i, 1).await.unwrap() })
        });
        let mut sum = 0;
        for task in tasks.collect::<Vec<_>>() {
            sum += task.await.unwrap();
        }
        sum
    }
    assert_eq!(sum(connect().await).await, 210);
}
