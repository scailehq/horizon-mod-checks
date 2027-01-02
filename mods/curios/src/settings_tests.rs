use super::*;

fn server(from: &str, to: &str) -> (Keep, Limits, Checked) {
    assert!(SERVER_TEXT.contains(from));
    let checked = check(ConfigKind::Server, &SERVER_TEXT.replace(from, to));
    (checked.get("keepCurios").and_then(keep).unwrap(), limits(&checked), checked)
}

#[test]
fn the_first_files_are_right() {
    for (kind, text) in [(ConfigKind::Common, COMMON_TEXT), (ConfigKind::Server, SERVER_TEXT), (ConfigKind::Client, CLIENT_TEXT)] {
        let checked = check(kind, text);
        assert!(checked.right && checked.text == text);
    }
    assert_eq!(client(&check(ConfigKind::Client, CLIENT_TEXT)), Client {
        draws: true,
        button: true,
        offset: [0, 0],
        creative_offset: [0, 0],
        corner: Corner::TopLeft,
    });
}

#[test]
fn wrong_values_become_right_ones() {
    let (keep, _, checked) = server("\"DEFAULT\"", "\"on\"");
    assert!(keep == Keep::On && checked.right);
    let (keep, _, checked) = server("\"DEFAULT\"", "\"maybe\"");
    assert!(keep == Keep::Default && !checked.right);
    assert_eq!(server("minimumColumns = 1", "minimumColumns = 9").1.least_columns, 8);
    assert_eq!(server("maxSlotsPerPage = 48", "maxSlotsPerPage = 0").1.most_on_a_page, 1);
    assert_eq!(server("maxSlotsPerPage = 48", "maxSlotsPerPage = 20.7").1.most_on_a_page, 20);
}

#[test]
fn only_text_stays_in_the_list_of_slots() {
    let of = |line: &str| check(ConfigKind::Common, &COMMON_TEXT.replace("slots = []", line));
    assert!(of(r#"slots = ["id=ring;size=2"]"#).right);
    let checked = of(r#"slots = ["id=ring", 3]"#);
    assert_eq!(checked.get("slots").and_then(Value::as_array).unwrap().len(), 1);
    assert!(!checked.right);
    assert!(of("slots = 3").get("slots").and_then(Value::as_array).unwrap().is_empty());
}
