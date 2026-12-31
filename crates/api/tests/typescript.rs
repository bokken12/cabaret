use std::{env, fs, path::Path};

/// The UI is checked against these types, so they are to be those the core answers with.
#[test]
fn generated_types_are_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/api.generated.ts");
    let current = cabaret_api::typescript();
    if env::var_os("UPDATE_EXPECT").is_some() {
        fs::write(&path, &current).unwrap();
    }
    assert!(fs::read_to_string(&path).unwrap() == current, "ui/src/api.generated.ts is stale: run `pnpm generate`");
}
