use proc_macro2::TokenStream;
use quote::quote;
use syn::ext::IdentExt;
use syn::{Data, DeriveInput, Error, Fields, Result};

use crate::attributes::Options;

pub fn expand(item: DeriveInput) -> Result<TokenStream> {
    let name = &item.ident;
    if !item.generics.params.is_empty() {
        return Err(Error::new_spanned(&item.generics, "generic models are not supported"));
    }
    let Data::Struct(data) = &item.data else {
        return Err(Error::new_spanned(name, "only structs can be read from rows"));
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(Error::new_spanned(name, "only structs with named fields can be read from rows"));
    };

    let fields = fields
        .named
        .iter()
        .map(|field| {
            let options = Options::read(&field.attrs, false)?;
            let field = field.ident.as_ref().expect("the field is named");
            let column = match options.name {
                Some(name) => name.value(),
                None => field.unraw().to_string(),
            };
            Ok(quote!(#field: ::sporm::sqlx::Row::try_get(row, #column)?))
        })
        .collect::<Result<Vec<_>>>()?;

    Ok(quote! {
        #[automatically_derived]
        impl ::sporm::sqlx::FromRow<'_, ::sporm::sqlx::postgres::PgRow> for #name {
            fn from_row(row: &::sporm::sqlx::postgres::PgRow) -> ::core::result::Result<Self, ::sporm::sqlx::Error> {
                ::core::result::Result::Ok(Self { #(#fields),* })
            }
        }
    })
}
