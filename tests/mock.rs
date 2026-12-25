//! Database traits can be implemented by hand, to test code without a database.

use sporm::Result;

#[derive(sporm::DatabaseName)]
struct Main;

#[sporm::database(Main)]
trait Calculator {
    async fn add(&self, a: i32, b: i32) -> Result<i32>;
}

struct Fake;

impl Calculator for Fake {
    async fn add(&self, a: i32, b: i32) -> Result<i32> {
        Ok(a + b)
    }
}

async fn double(db: &impl Calculator, value: i32) -> Result<i32> {
    db.add(value, value).await
}

#[tokio::test]
async fn traits_can_be_mocked() {
    assert_eq!(double(&Fake, 4).await.unwrap(), 8);
}
