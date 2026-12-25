use syn::{Attribute, LitStr, Result};

/// The options of `#[sporm(...)]`.
#[derive(Default)]
pub struct Options {
    pub name: Option<LitStr>,
    pub procedure: bool,
}

impl Options {
    /// Reads the options, and removes their attributes.
    pub fn take(attributes: &mut Vec<Attribute>, allow_procedure: bool) -> Result<Self> {
        let options = Self::read(attributes, allow_procedure)?;
        attributes.retain(|attribute| !attribute.path().is_ident("sporm"));
        Ok(options)
    }

    pub fn read(attributes: &[Attribute], allow_procedure: bool) -> Result<Self> {
        let mut options = Self::default();
        for attribute in attributes.iter().filter(|a| a.path().is_ident("sporm")) {
            attribute.parse_nested_meta(|meta| {
                if meta.path.is_ident("name") {
                    let name: LitStr = meta.value()?.parse()?;
                    if name.value().split('.').any(str::is_empty) {
                        return Err(syn::Error::new_spanned(name, "the name can not be empty"));
                    }
                    options.name = Some(name);
                    Ok(())
                } else if allow_procedure && meta.path.is_ident("procedure") {
                    options.procedure = true;
                    Ok(())
                } else if allow_procedure {
                    Err(meta.error("expected `name = \"...\"` or `procedure`"))
                } else {
                    Err(meta.error("expected `name = \"...\"`"))
                }
            })?;
        }
        Ok(options)
    }
}
