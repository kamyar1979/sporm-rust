#[sporm::database]
trait MissingDatabase {
    async fn add(&self, a: i32, b: i32) -> sporm::Result<i32>;
}

fn main() {}
