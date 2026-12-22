use std::collections::BTreeSet;

use cabaret_types::ChangeId;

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
