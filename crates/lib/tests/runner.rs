//! Single test binary, whose `integration` tests drive a `Cabaret` on a fixture repo.

mod integration;

/// A test file in a subfolder runs only if its `mod.rs` declares it.
#[test]
fn no_forgotten_test_files() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/integration");
    let declared = std::fs::read_to_string(root.join("mod.rs")).unwrap();
    for entry in std::fs::read_dir(&root).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        let Some(module) = name.strip_suffix(".rs") else { continue };
        if module == "mod" {
            continue;
        }
        assert!(
            declared.contains(&format!("mod {module};")),
            "tests/integration/{name} is not declared in tests/integration/mod.rs, so it never runs"
        );
    }
}
