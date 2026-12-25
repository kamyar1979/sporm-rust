use syn::{Attribute, LitStr, Path, Result};

/// The options of `#[sporm(...)]`.
#[derive(Default)]
pub struct Options {
    pub name: Option<LitStr>,
    /// Call a procedure, not a function.
    pub procedure: bool,
    /// Leave the parameter out when it is `None`.
    pub default: bool,
    /// The kind of the database.
    pub driver: Option<Path>,
}

/// What the attribute is on.
#[derive(Clone, Copy, PartialEq)]
pub enum Target {
    Method,
    Parameter,
    Field,
    DatabaseName,
}

impl Options {
    /// Reads the options, and removes their attributes.
    pub fn take(attributes: &mut Vec<Attribute>, target: Target) -> Result<Self> {
        let options = Self::read(attributes, target)?;
        attributes.retain(|attribute| !attribute.path().is_ident("sporm"));
        Ok(options)
    }

    pub fn read(attributes: &[Attribute], target: Target) -> Result<Self> {
        let mut options = Self::default();
        for attribute in attributes.iter().filter(|a| a.path().is_ident("sporm")) {
            attribute.parse_nested_meta(|meta| {
                if target != Target::DatabaseName && meta.path.is_ident("name") {
                    let name: LitStr = meta.value()?.parse()?;
                    if name.value().split('.').any(str::is_empty) {
                        return Err(syn::Error::new_spanned(name, "the name can not be empty"));
                    }
                    options.name = Some(name);
                } else if target == Target::Method && meta.path.is_ident("procedure") {
                    options.procedure = true;
                } else if target == Target::Parameter && meta.path.is_ident("default") {
                    options.default = true;
                } else if target == Target::DatabaseName && meta.path.is_ident("driver") {
                    options.driver = Some(meta.value()?.parse()?);
                } else {
                    return Err(meta.error(match target {
                        Target::Method => "expected `name = \"...\"` or `procedure`",
                        Target::Parameter => "expected `name = \"...\"` or `default`",
                        Target::Field => "expected `name = \"...\"`",
                        Target::DatabaseName => "expected `driver = Postgres` or `driver = MySql`",
                    }));
                }
                Ok(())
            })?;
        }
        Ok(options)
    }
}
