use sporm::{Database, Result, Transaction};

struct Shop;
struct Billing;

#[sporm::database(Billing)]
trait Invoices {
    async fn count_invoices(&self) -> Result<i64>;
}

async fn wrong_database(shop: Database<Shop>, transaction: Transaction<Shop>) {
    let _ = shop.count_invoices().await;
    let _ = transaction.count_invoices().await;
}

fn main() {}
