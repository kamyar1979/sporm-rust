use proc_macro2::TokenStream;
use quote::quote;
use syn::{DeriveInput, Result};

use crate::attributes::{Options, Target};

pub fn expand(item: DeriveInput) -> Result<TokenStream> {
    let name = &item.ident;
    let (impl_generics, type_generics, where_clause) = item.generics.split_for_impl();
    let driver = match Options::read(&item.attrs, Target::DatabaseName)?.driver {
        // `MySql` works without importing it.
        Some(driver) if driver.get_ident().is_some() => quote!(::sporm::#driver),
        Some(driver) => quote!(#driver),
        None => quote!(::sporm::Postgres),
    };
    Ok(quote! {
        #[automatically_derived]
        impl #impl_generics ::sporm::DatabaseName for #name #type_generics #where_clause {
            type Driver = #driver;
        }
    })
}
