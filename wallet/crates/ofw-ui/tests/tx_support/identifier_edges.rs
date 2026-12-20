use super::{model, node, App, Size, Theme, TxDiagram, TxModel, PART_CHARS};

fn linear(tx: TxModel, width: f32) -> App {
    let mut app = App::new(
        Box::new(TxDiagram::new(tx).force_linear(true)),
        Theme::light(),
    );
    app.resize(Size::new(width, 400.0), 1.0);
    app.a11y_snapshot().validate().unwrap();
    app
}

#[test]
fn long_blank_identifiers_paint_the_same_fallbacks_as_empty_ones() {
    let mut empty = model("5120aa");
    empty.inputs[0].outpoint.clear();
    empty.outputs[0].address = None;
    let mut blank = empty.clone();
    blank.inputs[0].outpoint = " ".repeat(161);
    blank.outputs[0].address = Some(" ".repeat(PART_CHARS + 1));
    let mut actual = linear(blank, 520.0);
    let snap = actual.a11y_snapshot();
    assert!(!node(&snap, "Script").bounds.is_empty());
    assert!(!snap
        .nodes
        .iter()
        .any(|n| matches!(n.name.as_str(), "Outpoint" | "Address")));
    assert!(actual.render().pixels() == linear(empty, 520.0).render().pixels());
}

#[test]
fn long_blank_prefixes_leave_the_same_pixels_and_cells_as_the_bare_identifier() {
    let plain = model("5120aa");
    let mut padded = plain.clone();
    let prefix = " ".repeat(PART_CHARS + 1);
    padded.inputs[0].outpoint.insert_str(0, &prefix);
    padded.outputs[0]
        .address
        .as_mut()
        .unwrap()
        .insert_str(0, &prefix);
    let mut expected = linear(plain, 520.0);
    let mut actual = linear(padded, 520.0);
    for name in ["Outpoint", "Address"] {
        assert_eq!(
            node(&expected.a11y_snapshot(), name).text,
            node(&actual.a11y_snapshot(), name).text
        );
    }
    assert!(actual.render().pixels() == expected.render().pixels());
}

#[test]
fn leading_hidden_breaks_stay_visible_and_script_prefixes_match_the_line() {
    let mut tx = model(&format!("{}5120aa", " ".repeat(PART_CHARS)));
    tx.inputs[0].outpoint = " \n\u{2028}x".into();
    tx.outputs[0].address = None;
    let snap = linear(tx, 520.0).a11y_snapshot();
    assert_eq!(node(&snap, "Outpoint").text.as_ref().unwrap().value, "◊◊x");
    let script = node(&snap, "Script").text.as_ref().unwrap();
    assert_eq!(script.value, "5120aa");
    assert!(script.char_bounds.iter().all(|b| !b.is_empty()));
}

#[test]
fn middle_ellipsis_keeps_combining_marks_with_their_base() {
    for (value, base, width) in [("bbeeee\u{0301}b", 5, 76.0), ("bb\u{0301}eeeeeb", 1, 80.0)] {
        let mut tx = model("5120aa");
        tx.outputs[0].address = Some(value.into());
        let snap = linear(tx, width).a11y_snapshot();
        let text = node(&snap, "Address").text.as_ref().unwrap();
        let cells = &text.char_bounds;
        assert_eq!(cells[base].h, cells[base + 1].h, "{value}");
        assert!(cells.last().unwrap().w > 0.0, "{value} {cells:?}");
        assert!(cells[1].w > 0.0);
    }
}

#[test]
fn unpainted_identifier_keeps_text_without_hit_geometry() {
    let snap = linear(model("5120aa"), 41.0).a11y_snapshot();
    let outpoint = node(&snap, "Outpoint");
    let text = outpoint.text.as_ref().unwrap();
    assert_eq!(text.value, "deadbeef:0");
    assert!(outpoint.bounds.is_empty());
    assert!(text.char_bounds.is_empty());
}

#[test]
fn input_overflow_counts_characters_without_guessing_the_encoding() {
    let limit = PART_CHARS * super::MAX_PARTS;
    for (value, omitted) in [
        (format!("tb1p{}", "x".repeat(limit)), "4 more characters"),
        ("a".repeat(limit + 2), "2 more characters"),
    ] {
        let mut tx = model("5120aa");
        tx.inputs[0].address_or_script = value;
        let snap = linear(tx, 520.0).a11y_snapshot();
        let last = snap
            .nodes
            .iter()
            .find(|n| n.name.starts_with("Address or script, part 4"))
            .unwrap();
        assert!(
            last.name.ends_with(&format!("{omitted} not shown")),
            "{}",
            last.name
        );
    }
}

#[test]
fn paint_caps_remove_the_whole_accented_character() {
    for (name, cap) in [("Outpoint", 160), ("Address", PART_CHARS)] {
        let mut tx = model("5120aa");
        let value = format!("{}e\u{0301}z", "a".repeat(cap - 2));
        let key = if name == "Outpoint" {
            tx.inputs[0].outpoint = value;
            "Outpoint"
        } else {
            tx.outputs[0].address = Some(value);
            "Address, part 1 of 2"
        };
        let snap = linear(tx, 760.0).a11y_snapshot();
        let cells = &node(&snap, key).text.as_ref().unwrap().char_bounds;
        assert!(cells[cap - 3].w > 0.0);
        assert_eq!(cells[cap - 2].h, 0.0, "{name} shows a bare base");
        assert_eq!(cells[cap - 1].h, 0.0, "{name} shows an orphan mark");
    }
}

#[test]
fn identifier_parts_preserve_the_accent_with_its_base() {
    let mut tx = model("5120aa");
    let prefix = "a".repeat(PART_CHARS - 1);
    tx.outputs[0].address = Some(format!("{prefix}e\u{0301}x"));
    let snap = linear(tx, 760.0).a11y_snapshot();
    let first = node(&snap, "Address, part 1 of 2").text.as_ref().unwrap();
    let second = node(&snap, "Address, part 2 of 2").text.as_ref().unwrap();
    assert_eq!(second.value, "e\u{0301}x");
    assert_eq!(first.value, prefix);
    assert_eq!(first.char_bounds.len(), PART_CHARS - 1);
    assert!(first.char_bounds.last().unwrap().w > 0.0);
}

#[test]
fn visible_range_includes_the_final_painted_accent() {
    let mut tx = model("5120aa");
    tx.outputs[0].address = Some("e\u{0301}".into());
    let snap = linear(tx, 760.0).a11y_snapshot();
    let address = node(&snap, "Address");
    let text = address.text.as_ref().unwrap();
    let clip = address.clip.unwrap_or(address.bounds);
    let last = text
        .char_bounds
        .iter()
        .rposition(|rect| rect.intersect(clip).is_some());
    assert_eq!(last, Some(1));
    assert_eq!(text.range_bounds((0, 2)), text.range_bounds((0, 1)));
}

#[test]
fn identifier_parts_back_up_over_all_marks_outside_the_display_filter() {
    for (group, kept) in [
        ("か\u{3099}", 1),
        ("ב\u{05b0}", 1),
        ("क\u{093e}", 1),
        ("e\u{301}\u{05b0}", 2),
    ] {
        let mut tx = model("5120aa");
        let prefix = "a".repeat(PART_CHARS - kept);
        tx.inputs[0].address_or_script = format!("{prefix}{group}x");
        let snap = linear(tx, 760.0).a11y_snapshot();
        let first = node(&snap, "Address or script, part 1 of 2");
        let second = node(&snap, "Address or script, part 2 of 2");
        assert_eq!(second.text.as_ref().unwrap().value, format!("{group}x"));
        assert_eq!(first.text.as_ref().unwrap().value, prefix);
    }
}

#[test]
fn a_capped_outpoint_has_no_cell_for_an_unvoiced_base() {
    let mut tx = model("5120aa");
    tx.inputs[0].outpoint = format!("{}か\u{3099}z", "a".repeat(158));
    let snap = linear(tx, 760.0).a11y_snapshot();
    let cells = &node(&snap, "Outpoint").text.as_ref().unwrap().char_bounds;
    assert!(!cells[157].is_empty());
    assert!(cells[158..].iter().all(|cell| cell.is_empty()));
}

#[test]
fn a_mark_sequence_larger_than_one_part_reports_the_omitted_suffix_once() {
    for prefix in ["", "x"] {
        let mut tx = model("5120aa");
        let marks = "\u{3099}".repeat(PART_CHARS);
        tx.inputs[0].address_or_script = format!("{prefix}か{marks}z");
        let snap = linear(tx, 760.0).a11y_snapshot();
        let mut parts = snap
            .nodes
            .iter()
            .filter(|n| n.name.starts_with("Address or script"));
        let part = parts.next().unwrap();
        assert!(parts.next().is_none());
        assert_eq!(
            part.name,
            format!(
                "Address or script, {} more characters not shown",
                PART_CHARS + 2
            )
        );
        assert_eq!(part.text.as_ref().unwrap().value, prefix);
    }
}
