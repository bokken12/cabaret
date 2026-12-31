//! The types of every call and its response, as TypeScript.

use std::collections::BTreeMap;

use ts_rs::{Config, TS, TypeVisitor};

use crate::Call;

pub(crate) struct Declarations {
    config: Config,
    /// By name, each with its docs.
    types: BTreeMap<String, String>,
    calls: Vec<String>,
}

impl Declarations {
    pub(crate) fn call<C: Call>(&mut self, name: &str) {
        self.visit::<C>();
        self.visit::<C::Response>();
        let (request, response) = (C::name(&self.config), C::Response::name(&self.config));
        self.calls.push(format!("  {name}: {{ request: {request}; response: {response} }};\n"));
    }
}

impl TypeVisitor for Declarations {
    fn visit<T: TS + 'static + ?Sized>(&mut self) {
        // Only types with a declaration of their own have somewhere to be written to.
        if T::output_path().is_none() {
            T::visit_generics(self);
            return;
        }
        let name = T::ident(&self.config);
        if self.types.contains_key(&name) {
            return;
        }
        let docs = T::docs().unwrap_or_default();
        self.types.insert(name, format!("{docs}export {}\n", T::decl(&self.config)));
        T::visit_dependencies(self);
    }
}

pub fn typescript() -> String {
    // JSON's numbers are JavaScript's, and none here outgrow them.
    let config = Config::new().with_large_int("number");
    let mut declarations = Declarations { config, types: BTreeMap::new(), calls: Vec::new() };
    crate::declare(&mut declarations);
    let Declarations { types, calls, .. } = declarations;
    let types: Vec<String> = types.into_values().collect();
    format!(
        "// Generated from crates/api by `pnpm generate`.\n\n{}\n/** Everything the core can be asked, by name. */\nexport type Calls = {{\n{}}};\n",
        types.join("\n"),
        calls.concat()
    )
}
