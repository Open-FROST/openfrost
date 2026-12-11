//! Unit tests verifying drop-hook wiping and single-glyph painting for [`SecureTextField`].

use std::panic::{catch_unwind, AssertUnwindSafe};

use ofw_secret::{watch, DropSnapshot};

use super::buffer::SecureBuffer;
use super::SecureTextField;
use crate::access::{A11yKey, NodeIdMap};
use crate::app::App;
use crate::event::{Event, Key, Mods};
use crate::geometry::Size;
use crate::render::{take_draw_glyph_calls, take_draw_text_calls};
use crate::theme::Theme;

fn key_down(key: Key) -> Event {
    Event::Key {
        key,
        mods: Mods::NONE,
        down: true,
    }
}

#[test]
fn backspace_and_drop_wipe_deleted_tail_and_full_capacity() {
    const CAP: usize = 16;
    watch::take();
    {
        let mut buf = SecureBuffer::new(CAP);
        assert!(buf.insert_at_selection("hunter2"));
        assert!(buf.delete_backward());
        buf.set_caret(2, false);
        assert!(buf.delete_forward());
        assert_eq!(buf.as_bytes(), b"huter");
    }
    let record = watch::take();
    assert_eq!(record.len(), 1);
    assert_eq!(&record[0].before()[..5], b"huter");
    assert_eq!(&record[0].before()[5..], &[0; CAP - 5]);
    assert_eq!(
        record[0].after(),
        DropSnapshot {
            len: 0,
            bytes: vec![0; CAP],
        }
    );
}

#[test]
fn clear_wipes_all_capacity_bytes_and_stays_usable() {
    const CAP: usize = 12;
    watch::take();
    {
        let mut field = SecureTextField::new(CAP);
        assert!(field.buf.insert_at_selection("secret1234"));
        field.clear();
        assert!(field.is_empty());
        assert!(field.buf.insert_at_selection("ok"));
        assert_eq!(field.with_secret(|b| b.to_vec()), b"ok");
    }
    let record = watch::take();
    assert_eq!(record.len(), 1);
    assert_eq!(&record[0].before()[..2], b"ok");
    assert_eq!(&record[0].before()[2..], &[0; CAP - 2]);
    assert_eq!(
        record[0].after(),
        DropSnapshot {
            len: 0,
            bytes: vec![0; CAP],
        }
    );
}

#[test]
fn panic_unwind_wipes_secure_field_buffer() {
    const CAP: usize = 16;
    watch::take();
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut ids = NodeIdMap::new();
        let id = ids.id_for_key(A11yKey::widget("unwind"));
        let field = SecureTextField::new(CAP).with_id(id);
        let mut app = App::with_id_map(Box::new(field), Theme::light(), ids);
        let _ = app.set_focus(Some(id));
        app.handle(Event::Text("unwind-pw".into()));
        app.handle(key_down(Key::Backspace));
        panic!("simulated unwind");
    }));
    assert!(result.is_err());
    let record = watch::take();
    assert_eq!(record.len(), 1);
    assert_eq!(&record[0].before()[..8], b"unwind-p");
    assert_eq!(&record[0].before()[8..], &[0; CAP - 8]);
    assert_eq!(
        record[0].after(),
        DropSnapshot {
            len: 0,
            bytes: vec![0; CAP],
        }
    );
}

#[test]
fn hidden_draws_zero_glyphs_and_reveal_draws_single_glyphs_without_draw_text() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("reveal"));
    let field = SecureTextField::new(32).with_id(id).with_name("Password");
    let mut app = App::with_id_map(Box::new(field), Theme::light(), ids);
    app.resize(Size::new(260.0, 60.0), 1.0);
    let _ = app.set_focus(Some(id));
    app.handle(Event::Text("hunter2".into()));

    let _ = (take_draw_glyph_calls(), take_draw_text_calls());
    let _ = app.render();
    assert_eq!((take_draw_glyph_calls(), take_draw_text_calls()), (0, 0));

    let _ = app.update_root(|root, _| {
        let sec = (root as &mut dyn std::any::Any)
            .downcast_mut::<SecureTextField>()
            .unwrap();
        sec.set_reveal(true);
    });
    let _ = (take_draw_glyph_calls(), take_draw_text_calls());
    let _ = app.render();
    assert_eq!((take_draw_glyph_calls(), take_draw_text_calls()), (7, 0));
    assert_eq!(
        app.glyph_cache_debug(),
        "GlyphCache { glyphs: {}, bytes: 0 }"
    );
}

#[test]
fn unfittable_multibyte_replacement_refuses_atomically() {
    watch::take();
    {
        let mut buf = SecureBuffer::new(4);
        assert!(buf.insert_at_selection("abcd"));
        buf.set_selection(1, 3);
        assert!(!buf.insert_at_selection("😀"));
        assert_eq!(buf.as_bytes(), b"abcd");
    }
    let record = watch::take();
    assert_eq!(record.len(), 1);
    assert_eq!(
        record[0].after(),
        DropSnapshot {
            len: 0,
            bytes: vec![0; 4],
        }
    );
}
