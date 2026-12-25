use super::*;

fn frame(state: &mut Keyboard) -> Vec<ui::Action> {
    let events = tarot_ui::keyboard::take_pointer_frame(&mut state.events);
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(360.0, 240.0),
        )),
        events,
        focused: true,
        time: Some(state.context.cumulative_frame_nr() as f64 / 60.0),
        ..Default::default()
    };
    tarot_ui::theme::install(&state.context);
    let mut actions = Vec::new();
    let _ = state.context.run(input, |ctx| {
        actions = state.ui.show(ctx, false, false);
    });
    actions
}

#[test]
fn context_reset_cancels_held_and_queued_clicks_but_keeps_the_next_click() {
    for delivered_press in [false, true] {
        let (_server, client) = UnixStream::pair().unwrap();
        let connection = Connection::from_socket(client).unwrap();
        let queue = connection.new_event_queue();
        let mut state = Keyboard::new(connection, queue.handle(), false);
        for _ in 0..3 {
            assert!(frame(&mut state).is_empty());
        }
        let x = egui::pos2(106.14286, 165.0);
        let down = |state: &mut Keyboard, id| {
            state
                .contacts
                .down(id, x, Second::Finishes, &mut state.events);
        };
        if !delivered_press {
            // A complete tap that was never drawn is discarded too.
            down(&mut state, 7);
            state.contacts.up(7, &mut state.events);
        }
        down(&mut state, 0);
        if delivered_press {
            assert!(frame(&mut state).is_empty());
        }
        state.frame_pending = true;
        let frame_number = state.context.cumulative_frame_nr();
        state.reset_context_input();
        assert_eq!(state.contacts.len(), 1);
        assert!(state.frame_pending);
        assert_eq!(state.context.cumulative_frame_nr(), frame_number);
        while !state.events.is_empty() {
            assert!(frame(&mut state).is_empty());
        }
        // The old finger's late release must not commit the key it held.
        state.contacts.up(0, &mut state.events);
        assert!(frame(&mut state).is_empty());
        down(&mut state, 0);
        state.contacts.up(0, &mut state.events);
        assert_eq!(frame(&mut state), vec![ui::Action::Text("x".into())]);
    }
}

/// Firefox enables text input again after each touch in its field, twice in one batch.
#[test]
fn a_held_key_types_when_the_same_field_is_enabled_again() {
    // Text and purpose at first, then with the second activation; whether the key survives.
    let cases = [
        (Some("abc"), 0, Some("abc"), 0, true),
        (Some(""), 0, Some(""), 0, true),
        (None, 8, None, 8, true),
        (Some("abc"), 0, Some("other"), 0, false),
        (Some("abc"), 0, None, 0, false),
        (None, 0, None, 0, false),
        (Some("abc"), 0, Some("abc"), 7, false),
    ];
    for (text, purpose, again, purpose_again, typed) in cases {
        let (_server, client) = UnixStream::pair().unwrap();
        let connection = Connection::from_socket(client).unwrap();
        let queue = connection.new_event_queue();
        let mut state = Keyboard::new(connection, queue.handle(), false);
        let activate = |state: &mut Keyboard, text: Option<&str>, purpose| {
            state.pending_active = Some(true);
            state.pending_type = Some((0, purpose));
            state.pending_surrounding = text.map(|text| Surrounding {
                text: text.into(),
                cursor: 0,
                anchor: 0,
            });
        };
        activate(&mut state, text, purpose);
        state.apply_context();
        for _ in 0..3 {
            assert!(frame(&mut state).is_empty());
        }
        let x = egui::pos2(106.14286, 165.0);
        state
            .contacts
            .down(0, x, Second::Finishes, &mut state.events);
        assert!(frame(&mut state).is_empty());
        activate(&mut state, again, purpose_again);
        state.apply_context();
        while !state.events.is_empty() {
            assert!(frame(&mut state).is_empty());
        }
        state.contacts.up(0, &mut state.events);
        let expected = if typed {
            vec![ui::Action::Text("x".into())]
        } else {
            vec![]
        };
        assert_eq!(frame(&mut state), expected, "{text:?} {again:?}");
        assert_eq!(state.serial, 2);
    }
}

#[test]
fn a_swiped_word_is_erased_at_once_only_where_the_field_confirms_plain_text() {
    let field = |text: &str, cursor: usize, anchor: usize| Surrounding {
        text: text.into(),
        cursor,
        anchor,
    };
    assert!(field("say hello", 9, 9).erasable(6));
    assert!(!field("say hello", 9, 4).erasable(5), "selection");
    assert!(!field("hello", 5, 5).erasable(6), "older than the word");
    assert!(!field("caf\u{e9} hello", 11, 11).erasable(7), "other text");
    assert_eq!(field("say hello", 9, 9).before(), "say hello");
    assert_eq!(field("say hello", 3, 3).before(), "say");
    assert_eq!(field("say hello", 9, 4).before(), "say ", "selection");
    assert_eq!(field("h\u{e9}", 2, 2).before(), "", "inside a character");
}
