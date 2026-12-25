use proc_macro2::TokenStream;
use quote::quote;
use syn::ext::IdentExt;
use syn::{Data, DeriveInput, Error, Fields, Result};

use crate::attributes::{Options, Target};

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

    let types = fields.named.iter().map(|field| &field.ty);
    let bounds = quote! {
        #(#types: ::sporm::sqlx::Decode<'__row, __Row::Database> + ::sporm::sqlx::Type<__Row::Database>,)*
    };
    let fields = fields
        .named
        .iter()
        .map(|field| {
            let options = Options::read(&field.attrs, Target::Field)?;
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
        impl<'__row, __Row: ::sporm::sqlx::Row> ::sporm::sqlx::FromRow<'__row, __Row> for #name
        where
            &'static str: ::sporm::sqlx::ColumnIndex<__Row>,
            #bounds
        {
            fn from_row(row: &'__row __Row) -> ::core::result::Result<Self, ::sporm::sqlx::Error> {
                ::core::result::Result::Ok(Self { #(#fields),* })
            }
        }
    })
}
