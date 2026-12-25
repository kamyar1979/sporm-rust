//! Traits can only be used with the database which they name.
//!
//! This checks which types implement the traits, instead of comparing compiler errors, because the
//! text of those errors changes between Rust versions.

use std::marker::PhantomData;

use sporm::{Database, Result, Transaction};

#[derive(sporm::DatabaseName)]
struct Shop;
#[derive(sporm::DatabaseName)]
struct Billing;

#[sporm::database(Billing)]
#[allow(dead_code)]
trait Invoices {
    async fn count_invoices(&self) -> Result<i64>;
}

struct HasInvoices<T>(PhantomData<T>);

/// Used for the types without the constant below, which has priority.
trait Otherwise {
    const YES: bool = false;
}

impl<T> Otherwise for HasInvoices<T> {}

impl<T: Invoices> HasInvoices<T> {
    const YES: bool = true;
}

#[test]
fn traits_belong_to_one_database() {
    let billing = [HasInvoices::<Database<Billing>>::YES, HasInvoices::<Transaction<Billing>>::YES];
    let shop = [HasInvoices::<Database<Shop>>::YES, HasInvoices::<Transaction<Shop>>::YES];
    assert_eq!(billing, [true, true]);
    assert_eq!(shop, [false, false]);
}
