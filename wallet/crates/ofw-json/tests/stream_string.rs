use ofw_json::{parse_extract, Limits, Quoted, Value};

#[test]
fn extract_one_top_level_string_and_preserve_the_remaining_object() {
    let mut out = String::new();
    let data = br#"{"a":{"x":"nested"},"\u0078":"a\\\n\uD83C\uDF0A","b":"z"}"#;
    let obj = parse_extract(data, Limits::default(), "x", &mut |s| out.push_str(s)).unwrap();
    assert_eq!(out, "a\\\n🌊");
    assert_eq!(obj.to_string(), r#"{"a":{"x":"nested"},"x":"","b":"z"}"#);
    assert_eq!(Quoted(&out).to_string(), Value::String(out).to_string());
}

#[test]
fn extracted_values_still_obey_all_syntax_and_size_checks() {
    for bad in [
        r#"{"x":"a","x":"b"}"#,
        r#"{"x":"\uD800"}"#,
        r#"{"x":"ok"} trailing"#,
    ] {
        assert!(parse_extract(bad.as_bytes(), Limits::default(), "x", &mut |_| {}).is_err());
    }
    let limits = Limits {
        max_values: 1,
        ..Limits::default()
    };
    assert!(parse_extract(br#"{"x":"a"}"#, limits, "x", &mut |_| panic!()).is_err());
    let obj = parse_extract(br#"{"x":false}"#, Limits::default(), "x", &mut |_| panic!()).unwrap();
    assert_eq!(obj.get("x"), Some(&Value::Bool(false)));
}
