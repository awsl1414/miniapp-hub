use super::*;

#[test]
fn query_normalization_shares_keys_but_accepts_short_prefixes() {
    assert_eq!(
        normalize_query("# E\u{301}"),
        Ok(Some(Name {
            display: "É".into(),
            key: "é".into(),
        }))
    );
    assert_eq!(normalize_query("%"), Err(NameError::Characters));
}

const RAW_ID: &str = "11111111-2222-4333-8444-555555555555";

#[test]
fn validation_preserves_order_and_defers_key_deduplication() {
    use SelectionInput::{Id, Name};
    assert_eq!(validate_selections(&[]), Ok(vec![]));
    let selections = validate_selections(&[
        Name(" #Cafe\u{301}\t"),
        Id(RAW_ID),
        Name("CAFÉ"),
        Name("宽带"),
        Id(RAW_ID),
    ])
    .unwrap();
    let [
        Selection::Name(first),
        Selection::Id(id),
        Selection::Name(duplicate),
        Selection::Name(other),
        Selection::Id(last),
    ] = selections.as_slice()
    else {
        panic!("{selections:?}");
    };
    assert_eq!(first.display, "Café");
    assert_eq!(first.key, "café");
    assert_eq!(duplicate.display, "CAFÉ");
    assert_eq!(other.key, "宽带");
    assert_eq!(*id, Uuid::parse_str(RAW_ID).unwrap());
    assert_eq!(last, id);

    let keys = [
        &first.key,
        &first.key,
        &duplicate.key,
        &other.key,
        &first.key,
    ];
    assert_eq!(
        first_key_positions(keys.map(String::as_str)).collect::<Vec<_>>(),
        [0, 3]
    );
    assert_eq!(
        first_key_positions(["café", "宽带", "café"]).collect::<Vec<_>>(),
        [0, 1]
    );
}

#[test]
fn validation_returns_the_original_position_and_keeps_the_raw_limit() {
    use SelectionErrorKind::{InvalidId, InvalidName, TooMany};
    use SelectionInput::{Id, Name};
    assert_eq!(
        validate_selections(&[Name("宽带"), Id("not-an-id")]),
        Err(SelectionError {
            index: 1,
            kind: InvalidId
        })
    );
    assert_eq!(
        validate_selections(&[Name("宽带"), Name("#宽带"), Name("宽带#测速")]),
        Err(SelectionError {
            index: 2,
            kind: InvalidName(NameError::Characters)
        })
    );
    assert_eq!(
        validate_selections(&[Id(RAW_ID), Name("宽")]),
        Err(SelectionError {
            index: 1,
            kind: InvalidName(NameError::Length)
        })
    );
    assert_eq!(
        validate_selections(&[
            Name("宽带"),
            Name("宽带"),
            Name("宽带"),
            Name("宽带"),
            Name("宽带"),
            Name("宽带")
        ]),
        Err(SelectionError {
            index: 5,
            kind: TooMany
        })
    );
}
