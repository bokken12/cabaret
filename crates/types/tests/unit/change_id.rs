use std::{collections::BTreeSet, fmt::Write};

use cabaret_types::ChangeId;
use expect_test::expect;

const GENERATED: usize = 10_000;

#[test]
fn generated_ids_are_two_words_and_a_tail() {
    for _ in 0..GENERATED {
        let id = ChangeId::generate().to_string();
        let parts: Vec<_> = id.split('-').collect();
        let [first, second, tail] = parts[..] else { panic!("{id} is not in three parts") };
        assert!([first, second].iter().all(|word| word.chars().all(|char| char.is_ascii_lowercase())), "{id}");
        assert!(tail.len() == 8 && tail.chars().all(|char| char.is_ascii_lowercase() || char.is_ascii_digit()), "{id}");
    }
}

#[test]
fn generated_ids_differ() {
    let ids: BTreeSet<_> = (0..GENERATED).map(|_| ChangeId::generate()).collect();
    assert_eq!(ids.len(), GENERATED);
}

#[test]
fn log_names_are_flat_and_read_back() {
    let mut names = String::new();
    for id in ["fix", "fix/typo", "fix%2Ftypo", "a/b/c", "100%", "%/%25/%252F"] {
        let id: ChangeId = id.parse().unwrap();
        let name = id.log_name();
        assert_eq!(ChangeId::from_log_name(&name).unwrap(), id);
        writeln!(names, "{id} {name}").unwrap();
    }
    expect![[r#"
        fix fix
        fix/typo fix%2Ftypo
        fix%2Ftypo fix%252Ftypo
        a/b/c a%2Fb%2Fc
        100% 100%25
        %/%25/%252F %25%2F%2525%2F%25252F
    "#]]
    .assert_eq(&names);
}

#[test]
fn log_name_no_change_has_is_refused() {
    let refused =
        ["fix/typo", "100%", "a%2fb"].map(|name| format!("{:?}\n", ChangeId::from_log_name(name).unwrap_err()));
    expect![[r#"
        no change has its log at fix/typo
        no change has its log at 100%
        no change has its log at a%2fb
    "#]]
    .assert_eq(&refused.concat());
}
