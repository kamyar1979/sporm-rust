//! Macros of the `sporm` crate. Use them through `sporm`, not directly.

mod attributes;
mod database;
mod database_name;
mod from_row;

use proc_macro::TokenStream;
use syn::{DeriveInput, ItemTrait, parse_macro_input};

/// Implements a trait by calling the PostgreSQL functions with the names of its methods.
///
/// The argument is the name of the database: `#[sporm::database(Main)]`.
///
/// See the documentation of the `sporm` crate.
#[proc_macro_attribute]
pub fn database(attribute: TokenStream, item: TokenStream) -> TokenStream {
    let item = parse_macro_input!(item as ItemTrait);
    database::expand(attribute.into(), item).unwrap_or_else(syn::Error::into_compile_error).into()
}

/// Makes a type the name of a database.
///
/// The database is PostgreSQL. Use `#[sporm(driver = MySql)]` for MySQL and MariaDB.
#[proc_macro_derive(DatabaseName, attributes(sporm))]
pub fn database_name(item: TokenStream) -> TokenStream {
    let item = parse_macro_input!(item as DeriveInput);
    database_name::expand(item).unwrap_or_else(syn::Error::into_compile_error).into()
}

/// Reads a struct from the columns with the names of its fields.
///
/// Use `#[sporm(name = "column")]` on a field when the names are different.
#[proc_macro_derive(FromRow, attributes(sporm))]
pub fn from_row(item: TokenStream) -> TokenStream {
    let item = parse_macro_input!(item as DeriveInput);
    from_row::expand(item).unwrap_or_else(syn::Error::into_compile_error).into()
}
