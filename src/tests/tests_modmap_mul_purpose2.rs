use crate::action::Action;
use crate::event::{Event, KeyEvent, KeyValue};
use crate::tests::{assert_actions, EventHandlerForTest};
use evdev::KeyCode as Key;
use indoc::indoc;
use std::thread::sleep;
use std::time::Duration;

//
//
//
// duplicated tests. These are temporary until experimental_map/modmap are merged.
//
//
//
//

#[test]
fn test2_multipurpose_is_not_emitted_on_press() {
    assert_actions(
        indoc! {"
        experimental_map:
            - remap:
                CAPSLOCK:
                    held: A
                    alone: B
        "},
        vec![Event::key_press(Key::KEY_CAPSLOCK)],
        vec![],
    );
}

#[test]
fn test2_multipurpose_is_interrupted() {
    // Held key is emitted if another key is pressed before release
    assert_actions(
        indoc! {"
        experimental_map:
            - remap:
                CAPSLOCK:
                    held: SHIFT_L
                    alone: CAPSLOCK
        "},
        vec![
            Event::key_press(Key::KEY_CAPSLOCK),
            Event::key_press(Key::KEY_A),
            Event::key_release(Key::KEY_A),
            Event::key_release(Key::KEY_CAPSLOCK),
        ],
        vec![
            Action::KeyEvent(KeyEvent::new(Key::KEY_LEFTSHIFT, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_A, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_A, KeyValue::Release)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_LEFTSHIFT, KeyValue::Release)),
        ],
    );
}

#[test]
fn test2_two_multipurpose_keys_are_interrupted() {
    assert_actions(
        indoc! {"
        experimental_map:
            - remap:
                CAPSLOCK:
                    held: SHIFT_L
                    alone: CAPSLOCK
                    interruptable: { only: A}
                ScrollLock:
                    held: CTRL_L
                    alone: ScrollLock
                    interruptable: { only: B}
        "},
        vec![
            Event::key_press(Key::KEY_SCROLLLOCK),
            Event::key_press(Key::KEY_CAPSLOCK),
            // 2nd pressed is the 1st interrupted
            Event::key_press(Key::KEY_B),
            Event::key_press(Key::KEY_A),
        ],
        vec![
            Action::KeyEvent(KeyEvent::new(Key::KEY_LEFTCTRL, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_B, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_LEFTSHIFT, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_A, KeyValue::Press)),
        ],
    );
}

#[test]
fn test2_multipurpose_key_interruptable_evaluated_after_modmap_lookup() {
    // Not interrupted. It's unexpected because it happens after modmap dispatch.
    // expmap doesn't have key-to-key match.
    // assert_actions(
    //     indoc! {"
    //     experimental_map:
    //         - remap:
    //             A: B
    //             CAPSLOCK:
    //                 held: SHIFT_L
    //                 alone: CAPSLOCK
    //                 interruptable: { only: A}
    //     "},
    //     vec![Event::key_press(Key::KEY_CAPSLOCK), Event::key_press(Key::KEY_A)],
    //     vec![Action::KeyEvent(KeyEvent::new(Key::KEY_B, KeyValue::Press))],
    // );
}

#[test]
fn test2_multipurpose_released_without_interruption() {
    // Alone key is emitted if no other key is pressed before release
    assert_actions(
        indoc! {"
        experimental_map:
            - remap:
                CAPSLOCK:
                    held: SHIFT_L
                    alone: CAPSLOCK
        "},
        vec![
            Event::key_press(Key::KEY_CAPSLOCK),
            Event::key_release(Key::KEY_CAPSLOCK),
        ],
        vec![
            Action::KeyEvent(KeyEvent::new(Key::KEY_CAPSLOCK, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_CAPSLOCK, KeyValue::Release)),
        ],
    )
}

#[test]
fn test2_multipurpose_is_repeated_in_hold_preferred_state() {
    // Repeat is squashed when decision isn't known.
    assert_actions(
        indoc! {"
        experimental_map:
            - remap:
                CAPSLOCK:
                    held: SHIFT_L
                    alone: CAPSLOCK
        "},
        vec![
            Event::key_press(Key::KEY_CAPSLOCK),
            Event::key_repeat(Key::KEY_CAPSLOCK),
        ],
        vec![],
    )
}

#[test]
fn test2_multipurpose_released_after_timeout() {
    let mut handler = EventHandlerForTest::new(indoc! {"
        experimental_map:
            - remap:
                CAPSLOCK:
                    held: SHIFT_L
                    alone: CAPSLOCK
                    alone_timeout_millis: 10
        "});

    handler.assert(vec![Event::key_press(Key::KEY_CAPSLOCK)], vec![]);

    sleep(Duration::from_millis(20)); // To ensure the hold-action is taken.

    handler.assert(
        vec![Event::key_release(Key::KEY_CAPSLOCK)],
        vec![
            Action::KeyEvent(KeyEvent::new(Key::KEY_LEFTSHIFT, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_LEFTSHIFT, KeyValue::Release)),
        ],
    );

    handler.assert_base_state();
}

#[test]
fn test2_multipurpose_is_repeated_after_timeout() {
    let mut handler = EventHandlerForTest::new(indoc! {"
        experimental_map:
            - remap:
                CAPSLOCK:
                    # modifiers will be sorted first/last
                    # but not in expmap
                    held: [A, SHIFT_L]
                    alone: CAPSLOCK
                    alone_timeout_millis: 10
        "});

    handler.assert(vec![Event::key_press(Key::KEY_CAPSLOCK)], vec![]);

    handler.assert(vec![Event::Tick], vec![]); // has no effect

    sleep(Duration::from_millis(20)); // To ensure the hold-action is taken.

    // expmap's way to timeout, so no need for the repeat event.
    handler.assert(
        vec![Event::Tick],
        vec![
            Action::KeyEvent(KeyEvent::new(Key::KEY_A, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_LEFTSHIFT, KeyValue::Press)),
        ],
    );

    // Repeat while hold down.
    handler.assert(
        vec![Event::key_repeat(Key::KEY_CAPSLOCK)],
        vec![
            Action::KeyEvent(KeyEvent::new(Key::KEY_A, KeyValue::Repeat)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_LEFTSHIFT, KeyValue::Repeat)),
        ],
    );

    handler.assert(
        vec![Event::key_release(Key::KEY_CAPSLOCK)],
        vec![
            Action::KeyEvent(KeyEvent::new(Key::KEY_A, KeyValue::Release)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_LEFTSHIFT, KeyValue::Release)),
        ],
    );

    handler.assert_base_state();
}

#[test]
fn test2_free_hold_does_not_repeat_hold_action_before_decision() {
    assert_actions(
        indoc! {"
        experimental_map:
            - remap:
                CAPSLOCK:
                    held: SHIFT_L
                    alone: X
                    free_hold: true
        "},
        vec![
            Event::key_press(Key::KEY_CAPSLOCK),
            Event::key_repeat(Key::KEY_CAPSLOCK),
        ],
        vec![],
    );
}

#[test]
fn test2_free_hold_repeats_hold_action_after_decision() {
    assert_actions(
        indoc! {"
        experimental_map:
            - remap:
                CAPSLOCK:
                    held: X
                    alone: Y
                    free_hold: true
        "},
        vec![
            Event::key_press(Key::KEY_CAPSLOCK),
            Event::key_press(Key::KEY_A),
            Event::key_repeat(Key::KEY_CAPSLOCK),
        ],
        vec![
            Action::KeyEvent(KeyEvent::new(Key::KEY_X, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_A, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_X, KeyValue::Repeat)),
        ],
    );
}

#[test]
fn test2_multipurpose_press_all_keys_then_release_all_keys_1() {
    // Held key will emit all key presses of the held-property before the triggering key is emitted.
    assert_actions(
        indoc! {"
        experimental_map:
            - remap:
                CAPSLOCK:
                    held: [X, Y]
                    alone: A
        "},
        vec![
            Event::key_press(Key::KEY_CAPSLOCK),
            Event::key_press(Key::KEY_1),
            Event::key_release(Key::KEY_1),
            Event::key_release(Key::KEY_CAPSLOCK),
        ],
        vec![
            Action::KeyEvent(KeyEvent::new(Key::KEY_X, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_Y, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_1, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_1, KeyValue::Release)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_X, KeyValue::Release)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_Y, KeyValue::Release)),
        ],
    );
}

#[test]
fn test2_multipurpose_press_all_keys_then_release_all_keys_2() {
    // Held key will emit all key presses of the held-property before the two triggering keys are emitted.
    assert_actions(
        indoc! {"
        experimental_map:
            - remap:
                CAPSLOCK:
                    held: [X, Y]
                    alone: A
        "},
        vec![
            Event::key_press(Key::KEY_CAPSLOCK),
            Event::key_press(Key::KEY_1),
            Event::key_press(Key::KEY_2),
            Event::key_release(Key::KEY_2),
            Event::key_release(Key::KEY_1),
            Event::key_release(Key::KEY_CAPSLOCK),
        ],
        vec![
            Action::KeyEvent(KeyEvent::new(Key::KEY_X, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_Y, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_1, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_2, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_2, KeyValue::Release)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_1, KeyValue::Release)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_X, KeyValue::Release)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_Y, KeyValue::Release)),
        ],
    );
}

#[test]
fn test2_multipurpose_press_all_keys_then_release_all_keys_3() {
    // Alone key will emit all key presses before any release.
    assert_actions(
        indoc! {"
        experimental_map:
            - remap:
                CAPSLOCK:
                    held: X
                    alone: [A, B]
        "},
        vec![
            Event::key_press(Key::KEY_CAPSLOCK),
            Event::key_release(Key::KEY_CAPSLOCK),
        ],
        vec![
            Action::KeyEvent(KeyEvent::new(Key::KEY_A, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_B, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_A, KeyValue::Release)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_B, KeyValue::Release)),
        ],
    )
}

#[test]
fn test2_key_release_will_not_trigger_held() {
    assert_actions(
        indoc! {"
        experimental_map:
          - remap:
              CAPSLOCK:
                held: X
                alone: Y
        "},
        vec![
            Event::key_press(Key::KEY_CAPSLOCK),
            Event::key_release(Key::KEY_1),
            Event::key_release(Key::KEY_CAPSLOCK),
        ],
        vec![
            Action::KeyEvent(KeyEvent::new(Key::KEY_1, KeyValue::Release)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_Y, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_Y, KeyValue::Release)),
        ],
    );
}

#[test]
fn test2_the_multipurpose_output_is_used_in_keymap_1() {
    // If key is held and a match in keymap is hit, then the keymap-action is emitted followed by the interrupting key.
    // It has to be that way because keymap emits press/release already when the key is pressed.
    assert_actions(
        indoc! {"
        experimental_map:
            - remap:
                CAPSLOCK:
                    held: X
                    alone: Y
                    free_hold: true
        keymap:
            - remap:
                X: KEY_1
        "},
        vec![
            Event::key_press(Key::KEY_CAPSLOCK),
            Event::key_press(Key::KEY_A),
            Event::key_release(Key::KEY_A),
            Event::key_release(Key::KEY_CAPSLOCK),
        ],
        vec![
            Action::KeyEvent(KeyEvent::new(Key::KEY_1, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_1, KeyValue::Release)),
            Action::Delay(Duration::from_nanos(0)),
            Action::Delay(Duration::from_nanos(0)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_A, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_A, KeyValue::Release)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_X, KeyValue::Release)),
        ],
    );
}

#[test]
fn test2_the_multipurpose_output_is_used_in_keymap_2() {
    // If key is alone and a match in keymap is hit then the keymap is used.
    assert_actions(
        indoc! {"
        experimental_map:
            - remap:
                CAPSLOCK:
                    held: X
                    alone: Y
                    free_hold: true
        keymap:
            - remap:
                Y: KEY_1
        "},
        vec![
            Event::key_press(Key::KEY_CAPSLOCK),
            Event::key_release(Key::KEY_CAPSLOCK),
        ],
        vec![
            Action::KeyEvent(KeyEvent::new(Key::KEY_1, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_1, KeyValue::Release)),
            Action::Delay(Duration::from_nanos(0)),
            Action::Delay(Duration::from_nanos(0)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_Y, KeyValue::Release)),
        ],
    );
}

#[test]
fn test2_the_multipurpose_output_is_used_in_keymap_3() {
    // If key is alone while a non-modifier was already pressed.
    assert_actions(
        indoc! {"
        experimental_map:
            - remap:
                CAPSLOCK:
                    held: X
                    alone: Y
                    free_hold: true
        keymap:
            - remap:
                Y: KEY_1
        "},
        vec![
            Event::key_press(Key::KEY_A),
            Event::key_press(Key::KEY_CAPSLOCK),
            Event::key_release(Key::KEY_CAPSLOCK),
            Event::key_release(Key::KEY_A),
        ],
        vec![
            Action::KeyEvent(KeyEvent::new(Key::KEY_A, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_1, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_1, KeyValue::Release)),
            Action::Delay(Duration::from_nanos(0)),
            Action::Delay(Duration::from_nanos(0)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_Y, KeyValue::Release)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_A, KeyValue::Release)),
        ],
    );
}

#[test]
fn test2_the_multipurpose_output_is_used_in_keymap_4() {
    // Alone while a modifier was already pressed
    assert_actions(
        indoc! {"
        experimental_map:
            - remap:
                CAPSLOCK:
                    held: X
                    alone: Y
                    free_hold: true
        keymap:
            - remap:
                Y: KEY_1
        "},
        vec![
            Event::key_press(Key::KEY_LEFTCTRL),
            Event::key_press(Key::KEY_CAPSLOCK),
            Event::key_release(Key::KEY_CAPSLOCK),
            Event::key_release(Key::KEY_LEFTCTRL),
        ],
        vec![
            Action::KeyEvent(KeyEvent::new(Key::KEY_LEFTCTRL, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_1, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_1, KeyValue::Release)),
            Action::Delay(Duration::from_nanos(0)),
            Action::Delay(Duration::from_nanos(0)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_Y, KeyValue::Release)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_LEFTCTRL, KeyValue::Release)),
        ],
    );
}

#[test]
fn test2_alone_is_not_optional() {
    // The configuration is just ignored. A warning would be better.
    // Expmap fails here, because it doesn't have the catch-it-all press_release_key.
    // assert_actions(
    //     indoc! {"
    //     experimental_map:
    //       - remap:
    //           CAPSLOCK:
    //             held: X
    //     "},
    //     vec![
    //         Event::key_press(Key::KEY_CAPSLOCK),
    //         Event::key_press(Key::KEY_A),
    //         Event::key_release(Key::KEY_A),
    //         Event::key_release(Key::KEY_CAPSLOCK),
    //     ],
    //     vec![
    //         Action::KeyEvent(KeyEvent::new(Key::KEY_CAPSLOCK, KeyValue::Press)),
    //         Action::KeyEvent(KeyEvent::new(Key::KEY_A, KeyValue::Press)),
    //         Action::KeyEvent(KeyEvent::new(Key::KEY_A, KeyValue::Release)),
    //         Action::KeyEvent(KeyEvent::new(Key::KEY_CAPSLOCK, KeyValue::Release)),
    //     ],
    // );
}

#[test]
fn test2_held_is_not_optional() {
    // The configuration is just ignored. A warning would be better.
    // Expmap fails here, because it doesn't have the catch-it-all press_release_key.
    // assert_actions(
    //     indoc! {"
    //     experimental_map:
    //       - remap:
    //           CAPSLOCK:
    //             alone: X
    //     "},
    //     vec![
    //         Event::key_press(Key::KEY_CAPSLOCK),
    //         Event::key_release(Key::KEY_CAPSLOCK),
    //     ],
    //     vec![
    //         Action::KeyEvent(KeyEvent::new(Key::KEY_CAPSLOCK, KeyValue::Press)),
    //         Action::KeyEvent(KeyEvent::new(Key::KEY_CAPSLOCK, KeyValue::Release)),
    //     ],
    // );
}

#[test]
fn test2_output_key_used_as_trigger() {
    // expmap doesn't filter the press, like modmap does.
    assert_actions(
        indoc! {"
        experimental_map:
          - remap:
              CAPSLOCK:
                held: X
                alone: Y
        "},
        vec![
            Event::key_press(Key::KEY_CAPSLOCK),
            Event::key_press(Key::KEY_X),
            Event::key_release(Key::KEY_X),
            Event::key_release(Key::KEY_CAPSLOCK),
        ],
        vec![
            Action::KeyEvent(KeyEvent::new(Key::KEY_X, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_X, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_X, KeyValue::Release)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_X, KeyValue::Release)),
        ],
    );
}

#[test]
fn test2_modifiers_are_sorted_first_and_last_held() {
    // not sorted in expmap
    assert_actions(
        indoc! {"
        experimental_map:
          - remap:
              CAPSLOCK:
                held: [X, Control_L, Y]
                alone: A
        "},
        vec![
            Event::key_press(Key::KEY_CAPSLOCK),
            Event::key_press(Key::KEY_A),
            Event::key_release(Key::KEY_A),
            Event::key_release(Key::KEY_CAPSLOCK),
        ],
        vec![
            Action::KeyEvent(KeyEvent::new(Key::KEY_X, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_LEFTCTRL, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_Y, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_A, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_A, KeyValue::Release)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_X, KeyValue::Release)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_LEFTCTRL, KeyValue::Release)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_Y, KeyValue::Release)),
        ],
    );
}

#[test]
fn test2_modifiers_are_sorted_first_and_last_alone() {
    assert_actions(
        indoc! {"
        experimental_map:
          - remap:
              CAPSLOCK:
                held: A
                alone: [X, Control_L, Y]
        "},
        vec![
            Event::key_press(Key::KEY_CAPSLOCK),
            Event::key_release(Key::KEY_CAPSLOCK),
        ],
        vec![
            Action::KeyEvent(KeyEvent::new(Key::KEY_X, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_LEFTCTRL, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_Y, KeyValue::Press)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_X, KeyValue::Release)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_LEFTCTRL, KeyValue::Release)),
            Action::KeyEvent(KeyEvent::new(Key::KEY_Y, KeyValue::Release)),
        ],
    );
}

#[test]
fn test2_spurious_release_multipurpose_key() {
    assert_actions(
        indoc! {"
        experimental_map:
          - remap:
              CAPSLOCK:
                held: A
                alone: B
        "},
        vec![Event::key_release(Key::KEY_CAPSLOCK)],
        vec![Action::KeyEvent(KeyEvent::new(Key::KEY_CAPSLOCK, KeyValue::Release))],
    );
}

#[test]
fn test2_spurious_repeat_multipurpose_key() {
    assert_actions(
        indoc! {"
        experimental_map:
          - remap:
              CAPSLOCK:
                held: A
                alone: B
        "},
        vec![Event::key_repeat(Key::KEY_CAPSLOCK)],
        vec![Action::KeyEvent(KeyEvent::new(Key::KEY_CAPSLOCK, KeyValue::Repeat))],
    );
}

// mode is not implemented in expmap, yet.
//
// #[test]
// fn test2_multipurpose_key_never_pressed_but_released() {
//     assert_actions(
//         indoc! {"
//         experimental_map:
//             - mode: other_mode
//               remap:
//                 A:
//                     held: C
//                     alone: D
//         keymap:
//             - remap:
//                 M: { set_mode: other_mode }
//         "},
//         vec![
//             Event::key_press(Key::KEY_A),
//             // Change mode
//             Event::key_press(Key::KEY_M),
//             Event::key_release(Key::KEY_A),
//         ],
//         vec![
//             Action::KeyEvent(KeyEvent::new(Key::KEY_A, KeyValue::Press)),
//             Action::KeyEvent(KeyEvent::new(Key::KEY_A, KeyValue::Release)),
//         ],
//     );
// }

// #[test]
// fn test2_multipurpose_hold_by_interrupt_then_mode_change() {
//     // This fails (fatally) because `maintain_pressed_keys` is executed
//     // after `flush_timeout_keys`, so the 'subtitute-key' isn't recorded
//     // on emit/interrupt. It's also not recorded on press, because there
//     // is emit suppresed.
//     assert_actions(
//         indoc! {"
//         experimental_map:
//             - mode: other_mode
//               remap:
//                 A: E
//             - remap:
//                 A:
//                     held: C
//                     alone: D
//         keymap:
//             - remap:
//                 M: { set_mode: other_mode }
//         "},
//         vec![
//             Event::key_press(Key::KEY_A),
//             Event::key_press(Key::KEY_K),
//             // Change mode
//             Event::key_press(Key::KEY_M),
//             Event::key_release(Key::KEY_A),
//         ],
//         vec![
//             Action::KeyEvent(KeyEvent::new(Key::KEY_C, KeyValue::Press)),
//             Action::KeyEvent(KeyEvent::new(Key::KEY_K, KeyValue::Press)),
//             Action::KeyEvent(KeyEvent::new(Key::KEY_E, KeyValue::Release)),
//         ],
//     );
// }

// #[test]
// fn test2_multipurpose_hold_by_timeout_then_mode_change() {
//     assert_actions(
//         indoc! {"
//         experimental_map:
//             - mode: other_mode
//               remap:
//                 A: E
//             - remap:
//                 A:
//                     held: C
//                     alone: D
//         keymap:
//             - remap:
//                 M: { set_mode: other_mode }
//         "},
//         vec![
//             Event::key_press(Key::KEY_A),
//             Event::key_repeat(Key::KEY_A),
//             // Change mode
//             Event::key_press(Key::KEY_M),
//             Event::key_release(Key::KEY_A),
//         ],
//         vec![
//             Action::KeyEvent(KeyEvent::new(Key::KEY_C, KeyValue::Press)),
//             Action::KeyEvent(KeyEvent::new(Key::KEY_E, KeyValue::Release)),
//         ],
//     );
// }

// press/release not supported in expmap
// #[test]
// fn test2_multipurpose_press_release() {
//     assert_actions(
//         indoc! {"
//         experimental_map:
//             - remap:
//                 f10:
//                     press: A
//                 f11:
//                     held: B
//                     alone: C
//         "},
//         vec![
//             Event::key_press(Key::KEY_F11),
//             // Bug: tap/hold is pressed first, but is emitted in the middle
//             // of press/release key's events.
//             Event::key_press(Key::KEY_F10),
//         ],
//         vec![
//             Action::KeyEvent(KeyEvent::new(Key::KEY_A, KeyValue::Press)),
//             Action::KeyEvent(KeyEvent::new(Key::KEY_A, KeyValue::Release)),
//             Action::Delay(Duration::from_nanos(0)),
//             Action::Delay(Duration::from_nanos(0)),
//             Action::KeyEvent(KeyEvent::new(Key::KEY_B, KeyValue::Press)),
//             Action::KeyEvent(KeyEvent::new(Key::KEY_F10, KeyValue::Press)),
//         ],
//     );
// }
