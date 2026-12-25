//! Tests with a real MySQL or MariaDB, see the README.

use futures_util::{StreamExt, TryStreamExt};
use sporm::sqlx::mysql::MySqlPoolOptions;
use sporm::{Database, DatabaseName, Error, FromRow, Result, Stream};
use tokio::sync::OnceCell;

const SCHEMA: &[&str] = &[
    "DROP DATABASE IF EXISTS sporm_test",
    "CREATE DATABASE sporm_test CHARACTER SET utf8mb4",
    "CREATE TABLE sporm_test.users (id bigint PRIMARY KEY, username varchar(60) NOT NULL, name varchar(256)) ENGINE=InnoDB",
    "INSERT INTO sporm_test.users VALUES (1, 'kamyar1979', 'Kamyar'), (2, 'guest', NULL)",
    "CREATE FUNCTION sporm_test.add_numbers(a int, b int) RETURNS int DETERMINISTIC RETURN a + b",
    "CREATE FUNCTION sporm_test.`match`(`type` text, query text) RETURNS text DETERMINISTIC RETURN concat(`type`, query)",
    "CREATE FUNCTION sporm_test.nothing() RETURNS int DETERMINISTIC RETURN NULL",
    "CREATE PROCEDURE sporm_test.get_users() SELECT * FROM users WHERE id < 100 ORDER BY id",
    "CREATE PROCEDURE sporm_test.find_user(user_id bigint) SELECT * FROM users WHERE id = user_id",
    "CREATE PROCEDURE sporm_test.get_ids() SELECT id FROM users WHERE id < 100 ORDER BY id",
    "CREATE PROCEDURE sporm_test.add_user(id bigint, username varchar(60)) INSERT INTO users VALUES (id, username, NULL)",
    "CREATE PROCEDURE sporm_test.fail() SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'broken spell'",
];

#[derive(DatabaseName)]
#[sporm(driver = MySql)]
struct Main;

#[derive(Debug, PartialEq, FromRow)]
struct User {
    id: i64,
    #[sporm(name = "username")]
    login: String,
    name: Option<String>,
}

#[sporm::database(Main)]
trait TestDb {
    #[sporm(name = "add_numbers")]
    async fn add(&self, a: i32, b: i32) -> Result<i32>;
    async fn r#match(&self, r#type: &str, query: String) -> Result<String>;
    async fn nothing(&self) -> Result<Option<i32>>;

    #[sporm(procedure)]
    async fn get_users(&self) -> Result<Vec<User>>;
    #[sporm(procedure, name = "sporm_test.get_users")]
    fn stream_users(&self) -> impl Stream<Item = Result<User>> + Send;
    #[sporm(procedure)]
    async fn get_ids(&self) -> Result<Vec<i64>>;
    #[sporm(procedure)]
    async fn find_user(&self, user_id: i64) -> Result<Option<User>>;
    #[sporm(procedure)]
    async fn add_user(&self, id: i64, username: &str) -> Result<()>;
    #[sporm(procedure)]
    async fn fail(&self) -> Result<()>;
}

async fn connect() -> Database<Main> {
    static SETUP: OnceCell<()> = OnceCell::const_new();

    let url = std::env::var("SPORM_TEST_MYSQL_URL").expect("SPORM_TEST_MYSQL_URL is not set");
    SETUP
        .get_or_init(|| async {
            let db = Database::<Main>::connect(&url).await.unwrap();
            for statement in SCHEMA {
                sporm::sqlx::raw_sql(*statement).execute(db.pool()).await.unwrap();
            }
        })
        .await;
    let options: sporm::sqlx::mysql::MySqlConnectOptions = url.parse().unwrap();
    // One connection, so an unfinished call would break the next one
    MySqlPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(std::time::Duration::from_secs(5))
        .connect_with(options.database("sporm_test"))
        .await
        .unwrap()
        .into()
}

fn kamyar() -> User {
    User { id: 1, login: "kamyar1979".into(), name: Some("Kamyar".into()) }
}

#[tokio::test]
#[ignore = "needs a database"]
async fn functions() {
    let db = connect().await;
    assert_eq!(db.add(6, 7).await.unwrap(), 13);
    assert_eq!(db.r#match("a", "b".into()).await.unwrap(), "ab");
    assert_eq!(db.nothing().await.unwrap(), None);
}

#[tokio::test]
#[ignore = "needs a database"]
async fn procedures_return_rows() {
    let db = connect().await;
    for _ in 0..3 {
        let users = db.get_users().await.unwrap();
        assert_eq!(users.len(), 2);
        assert_eq!(users[0], kamyar());
        assert_eq!(users[1].name, None);
        assert_eq!(db.get_ids().await.unwrap(), [1, 2]);
        assert_eq!(db.find_user(1).await.unwrap(), Some(kamyar()));
        assert_eq!(db.find_user(404).await.unwrap(), None);
    }
}

#[tokio::test]
#[ignore = "needs a database"]
async fn streams() {
    let db = connect().await;
    let users: Vec<_> = db.stream_users().try_collect().await.unwrap();
    assert_eq!(users.len(), 2);
    for _ in 0..3 {
        let mut users = std::pin::pin!(db.stream_users());
        assert_eq!(users.next().await.unwrap().unwrap(), kamyar());
    }
    assert_eq!(db.add(1, 1).await.unwrap(), 2);
}

#[tokio::test]
#[ignore = "needs a database"]
async fn errors() {
    let db = connect().await;
    let message = db.fail().await.unwrap_err().to_string();
    assert!(message.contains("broken spell"), "{message}");
    assert_eq!(db.add(1, 1).await.unwrap(), 2);
}

#[tokio::test]
#[ignore = "needs a database"]
async fn transactions() {
    let db = connect().await;

    let transaction = db.begin().await.unwrap();
    transaction.add_user(200, "rolled back").await.unwrap();
    assert!(transaction.find_user(200).await.unwrap().is_some());
    {
        let mut users = std::pin::pin!(transaction.stream_users());
        assert!(users.next().await.unwrap().is_ok());
        assert!(matches!(transaction.add(1, 2).await, Err(Error::TransactionBusy)));
    }
    drop(transaction);
    assert!(db.find_user(200).await.unwrap().is_none());

    let transaction = db.begin().await.unwrap();
    transaction.add_user(201, "committed").await.unwrap();
    transaction.commit().await.unwrap();
    assert!(db.find_user(201).await.unwrap().is_some());
}

#[tokio::test]
async fn urls_of_another_kind_of_database_are_rejected() {
    let error = Database::<Main>::connect("postgres://localhost/test").await.unwrap_err();
    assert!(error.to_string().contains("mysql://"), "{error}");
}
