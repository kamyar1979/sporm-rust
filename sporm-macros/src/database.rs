use proc_macro2::{Span, TokenStream};
use quote::{quote, quote_spanned};
use syn::ext::IdentExt;
use syn::spanned::Spanned;
use syn::{
    Error, FnArg, GenericArgument, GenericParam, Ident, ItemTrait, Pat, PathArguments, Result, ReturnType, Signature,
    TraitItem, Type, TypeParamBound, parse_quote,
};

use crate::attributes::Options;

/// How to read the result of a call.
enum Output {
    /// `Result<()>`
    Nothing,
    /// `Result<T>`
    One(Type),
    /// `Result<Option<T>>`
    Optional(Type),
    /// `Result<Vec<T>>`
    All(Type),
    /// `impl Stream<Item = Result<T>>`
    Stream(Type),
}

pub fn expand(attribute: TokenStream, mut item: ItemTrait) -> Result<TokenStream> {
    if attribute.is_empty() {
        return Err(Error::new(
            Span::call_site(),
            "name the database of this trait: declare `struct Main;` and use `#[sporm::database(Main)]`",
        ));
    }
    let database: Type = syn::parse2(attribute)?;
    if !item.generics.params.is_empty() {
        return Err(Error::new_spanned(&item.generics, "database traits can not be generic"));
    }
    if let Some(unsafety) = &item.unsafety {
        return Err(Error::new_spanned(unsafety, "database traits can not be unsafe"));
    }

    let mut methods = Vec::new();
    let mut errors: Option<Error> = None;
    for trait_item in &mut item.items {
        let result = match trait_item {
            // Methods with a body are ordinary Rust code.
            TraitItem::Fn(method) if method.default.is_some() => continue,
            TraitItem::Fn(method) => expand_method(method),
            TraitItem::Const(item) if item.default.is_some() => continue,
            other => Err(Error::new_spanned(other, "database traits can only have methods")),
        };
        match (result, &mut errors) {
            (Ok(method), _) => methods.push(method),
            (Err(error), Some(errors)) => errors.combine(error),
            (Err(error), None) => errors = Some(error),
        }
    }
    if let Some(errors) = errors {
        return Err(errors);
    }

    let name = &item.ident;
    let supertraits = item.supertraits.iter();
    let where_clause = &item.generics.where_clause;
    Ok(quote! {
        #item

        #[automatically_derived]
        #[allow(clippy::all)]
        impl<__Session: ::sporm::Session<Name = #database> #(+ #supertraits)*> #name for __Session #where_clause {
            #(#methods)*
        }
    })
}

/// Generates the implementation of a method, and changes its declaration if it is async.
fn expand_method(method: &mut syn::TraitItemFn) -> Result<TokenStream> {
    let options = Options::take(&mut method.attrs, true)?;
    let signature = &mut method.sig;

    if let Some(parameter) = signature.generics.params.iter().find(|p| !matches!(p, GenericParam::Lifetime(_))) {
        return Err(Error::new_spanned(parameter, "database methods can not have generic types"));
    }
    match signature.inputs.first() {
        Some(FnArg::Receiver(receiver)) if receiver.reference.is_some() && receiver.mutability.is_none() => {}
        _ => return Err(Error::new_spanned(&signature.ident, "database methods must take `&self`")),
    }

    let output = Output::parse(signature)?;

    // Hygienic, so it can not collide with an argument named `query`.
    let query = Ident::new("query", Span::mixed_site());
    let mut arguments = Vec::new();
    let mut parameters = Vec::new();
    for input in signature.inputs.iter_mut() {
        let FnArg::Typed(input) = input else { continue };
        let options = Options::take(&mut input.attrs, false)?;
        let Pat::Ident(pattern) = &*input.pat else {
            return Err(Error::new_spanned(&input.pat, "database methods need simple argument names"));
        };
        parameters.push(match options.name {
            Some(name) => name.value(),
            None => pattern.ident.unraw().to_string(),
        });
        let argument = &pattern.ident;
        // The span makes errors about unsupported types point to the type.
        arguments.push(quote_spanned!(input.ty.span()=> let #query = #query.bind(#argument);));
    }

    let function = match options.name {
        Some(name) => name.value(),
        None => signature.ident.unraw().to_string(),
    };
    let sql = sql(&function, &parameters, options.procedure);

    let build_query = quote! {
        let #query = ::sporm::__private::query(#sql);
        #(#arguments)*
    };
    let run = |function: &str, decode: Option<&Type>| {
        let function = Ident::new(function, Span::call_site());
        let decode = decode.map(|ty| {
            // Finds the best way to read the type: as a row, or else as the value of its first column.
            let decode = quote_spanned!(ty.span()=> (&&::sporm::__private::Decode::<#ty>::new()).decode(row));
            quote!(, |row| {
                #[allow(unused_imports)]
                use ::sporm::__private::{DecodeRow as _, DecodeValue as _};
                #decode
            })
        });
        quote!(::sporm::__private::#function(self, #query #decode))
    };
    let (call, is_stream) = match &output {
        Output::Nothing => (run("execute", None), false),
        Output::One(ty) => (run("fetch_one", Some(ty)), false),
        Output::Optional(ty) => (run("fetch_optional", Some(ty)), false),
        Output::All(ty) => (run("fetch_all", Some(ty)), false),
        Output::Stream(ty) => (run("fetch", Some(ty)), true),
    };

    if !is_stream {
        // The same as an async method, but its future can always be spawned.
        signature.asyncness = None;
        let ReturnType::Type(_, output) = &signature.output else { unreachable!("the output is checked") };
        signature.output = parse_quote!(-> impl ::core::future::Future<Output = #output> + ::core::marker::Send);
    }
    let body = if is_stream {
        quote!(#build_query #call)
    } else {
        quote! {
            async move {
                #build_query
                #call.await.map_err(::core::convert::Into::into)
            }
        }
    };
    let conditions = method.attrs.iter().filter(|attribute| attribute.path().is_ident("cfg"));
    Ok(quote! {
        #(#conditions)*
        #signature { #body }
    })
}

impl Output {
    fn parse(signature: &Signature) -> Result<Self> {
        const ASYNC: &str = "async database methods must return a `Result`";
        const SYNC: &str = "database methods must be async, or return `impl Stream<Item = Result<T>> + Send`";

        if signature.asyncness.is_none() {
            let ReturnType::Type(_, output) = &signature.output else {
                return Err(Error::new_spanned(&signature.ident, SYNC));
            };
            let row = stream_item(output).and_then(|item| generic_argument(item, "Result"));
            return match row {
                Some(row) => Ok(Self::Stream(row.clone())),
                None => Err(Error::new_spanned(output, SYNC)),
            };
        }

        let ReturnType::Type(_, output) = &signature.output else {
            return Err(Error::new_spanned(&signature.ident, ASYNC));
        };
        let Some(value) = generic_argument(output, "Result") else {
            return Err(Error::new_spanned(output, ASYNC));
        };
        Ok(if matches!(value, Type::Tuple(tuple) if tuple.elems.is_empty()) {
            Self::Nothing
        } else if let Some(value) = generic_argument(value, "Option") {
            Self::Optional(value.clone())
        } else if let Some(item) = generic_argument(value, "Vec").filter(|item| !is_byte(item)) {
            Self::All(item.clone())
        } else {
            Self::One(value.clone())
        })
    }
}

/// Gets `T` from types like `name<T>` and `path::name<T, E>`.
fn generic_argument<'a>(ty: &'a Type, name: &str) -> Option<&'a Type> {
    let Type::Path(path) = ty else { return None };
    let segment = path.path.segments.last().filter(|segment| segment.ident == name)?;
    let PathArguments::AngleBracketed(arguments) = &segment.arguments else { return None };
    arguments.args.iter().find_map(|argument| match argument {
        GenericArgument::Type(ty) => Some(ty),
        _ => None,
    })
}

/// Gets `T` from `impl Stream<Item = T>`.
fn stream_item(ty: &Type) -> Option<&Type> {
    let Type::ImplTrait(ty) = ty else { return None };
    ty.bounds.iter().find_map(|bound| {
        let TypeParamBound::Trait(bound) = bound else { return None };
        let segment = bound.path.segments.last().filter(|segment| segment.ident == "Stream")?;
        let PathArguments::AngleBracketed(arguments) = &segment.arguments else { return None };
        arguments.args.iter().find_map(|argument| match argument {
            GenericArgument::AssocType(item) if item.ident == "Item" => Some(&item.ty),
            _ => None,
        })
    })
}

/// `Vec<u8>` is a `bytea` value, not a list of rows.
fn is_byte(ty: &Type) -> bool {
    matches!(ty, Type::Path(path) if path.path.is_ident("u8"))
}

fn quote_name(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn sql(function: &str, parameters: &[String], procedure: bool) -> String {
    let function = function.split('.').map(quote_name).collect::<Vec<_>>().join(".");
    let parameters = parameters
        .iter()
        .enumerate()
        .map(|(index, name)| format!("{} => ${}", quote_name(name), index + 1))
        .collect::<Vec<_>>()
        .join(", ");
    let command = if procedure { "CALL" } else { "SELECT * FROM" };
    format!("{command} {function}({parameters})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn functions_are_selected_and_procedures_are_called() {
        let parameters = ["a".to_string(), "order".to_string()];
        assert_eq!(sql("add", &parameters, false), r#"SELECT * FROM "add"("a" => $1, "order" => $2)"#);
        assert_eq!(sql("accounting.add", &[], true), r#"CALL "accounting"."add"()"#);
    }

    #[test]
    fn names_are_escaped() {
        assert_eq!(sql(r#"a"b; drop"#, &[], false), r#"SELECT * FROM "a""b; drop"()"#);
    }

    #[test]
    fn return_types_select_the_output() {
        let parse = |signature: &str| Output::parse(&syn::parse_str(signature).unwrap());
        assert!(matches!(parse("async fn f() -> Result<()>"), Ok(Output::Nothing)));
        assert!(matches!(parse("async fn f() -> sporm::Result<i32>"), Ok(Output::One(_))));
        assert!(matches!(parse("async fn f() -> Result<Option<User>, E>"), Ok(Output::Optional(_))));
        assert!(matches!(parse("async fn f() -> Result<std::vec::Vec<User>>"), Ok(Output::All(_))));
        assert!(matches!(parse("async fn f() -> Result<Vec<u8>>"), Ok(Output::One(_))));
        assert!(matches!(parse("fn f() -> impl Stream<Item = Result<User>> + Send"), Ok(Output::Stream(_))));
        assert!(parse("async fn f() -> i32").is_err());
        assert!(parse("fn f() -> Result<i32>").is_err());
    }
}
