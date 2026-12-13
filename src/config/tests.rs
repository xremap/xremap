use crate::config::{load_configs, load_first_config, Config, ConfigFiletype, IpcOptions};
use indoc::indoc;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[test]
fn test_yaml_modmap_basic() {
    yaml_assert_parse(indoc! {"
    modmap:
      - name: Global
        remap:
          Alt_L: Ctrl_L
      - remap:
          Shift_R: Win_R
        application:
          only: Google-chrome
    "})
}

#[test]
fn test_yaml_modmap_application() {
    yaml_assert_parse(indoc! {"
    modmap:
      - remap:
          Alt_L: Ctrl_L
        application:
          not:
            - Gnome-terminal
      - remap:
          Shift_R: Win_R
        application:
          only: Google-chrome
    "})
}

#[test]
fn test_yaml_modmap_application_regex() {
    yaml_assert_parse(indoc! {r"
    modmap:
      - remap:
          Alt_L: Ctrl_L
        application:
          not:
            - /^Minecraft/
            - /^Minecraft\//
            - /^Minecraft\d/
      - remap:
          Shift_R: Win_R
        application:
          only: /^Miencraft\\/
    "})
}

#[test]
fn test_yaml_modmap_multi_purpose_key_with_invalid_key() {
    // This fails silently.
    yaml_assert_parse(indoc! {"
    modmap:
      - remap:
          Space:
            alone: A
            held: SomeCustomKey
        "
    })
}

#[test]
fn test_yaml_modmap_relative_events_are_invalid_1() {
    assert_invalid_config(
        indoc! {"
        modmap:
          - remap:
              XUPSCROLL: KEY_A
        "
        },
        "Relative mouse events can't be used in modmap",
    )
}

#[test]
fn test_yaml_modmap_relative_events_are_invalid_2() {
    assert_invalid_config(
        indoc! {"
        modmap:
          - remap:
              KEY_A: XUPSCROLL
        "
        },
        "Relative mouse events can't be used in modmap",
    )
}

#[test]
fn test_yaml_modmap_relative_events_are_invalid_3() {
    assert_invalid_config(
        indoc! {"
        modmap:
          - remap:
              Space:
                alone: A
                held: XUPSCROLL
        "
        },
        "Relative mouse events can't be used in modmap",
    )
}

#[test]
fn test_yaml_modmap_any_key_is_not_valid() {
    assert_invalid_config(
        indoc! {"
        modmap:
          - remap:
              any: a
        "},
        "Any-key can't be used in modmap",
    )
}

#[test]
fn test_yaml_keymap_can_not_emit_relative_events() {
    assert_invalid_config(
        indoc! {"
        keymap:
          - remap:
              KEY_A: XUPSCROLL
        "
        },
        "Relative mouse events can't be used as output",
    )
}

#[test]
fn test_yaml_fail_on_modifier_missing_sidedness() {
    assert_invalid_config(
        indoc! {"
        modmap:
          - remap:
              WIN: Control_L
        "
        },
        "modmap[0].remap: Modifiers must have left/right specified when used as key: 'WIN' at line 3 column 7",
    );
}

#[test]
fn test_yaml_fail_on_modifier_in_modmap_match() {
    assert_invalid_config(
        indoc! {"
        modmap:
          - remap:
              C-COMMA: Control_L-C
        "
        },
        "modmap[0].remap: Unknown key 'C-COMMA' at line 3 column 7",
    );
}

#[test]
fn test_yaml_invalid_virtual_modifiers_1() {
    assert_invalid_config(
        indoc! {"
        virtual_modifiers:
            - WIN
        "
        },
        "Modifiers must have left/right specified when used as key: 'WIN'",
    );
}

#[test]
fn test_yaml_invalid_virtual_modifiers_2() {
    assert_invalid_config(
        indoc! {"
        virtual_modifiers:
            - WIN_L
        "
        },
        "Can't use 'WIN_L' as virtual modifier",
    );
}

#[test]
fn test_yaml_invalid_virtual_modifiers_3() {
    assert_invalid_config(
        indoc! {"
        virtual_modifiers:
            - XUPSCROLL
        "
        },
        "Can't use a relative-event (XUPSCROLL) as virtual modifier",
    );
}

#[test]
fn test_yaml_modmap_press_release_key() {
    yaml_assert_parse(indoc! {r#"
    modmap:
      - remap:
          Space:
            press: { launch: ["wmctrl", "-x", "-a", "code.Code"] }
            release: { launch: ["wmctrl", "-x", "-a", "nocturn.Nocturn"] }
    "#})
}

#[test]
fn test_yaml_press_release_key_wrongly_used_in_keymap() {
    assert_invalid_config(
        indoc! {"
        keymap:
          - remap:
              CapsLock:
                press: esc
                release: esc
        "
        },
        "keymap[0].remap: data did not match any variant of untagged enum VectorOrSingleOrNull at line 3 column 7",
    );
}

#[test]
fn test_yaml_modifier_is_missing_sidedness() {
    assert_invalid_config(
        indoc! {"
        keymap:
          - remap:
              CapsLock: ctrl
        "
        },
        "keymap[0].remap: data did not match any variant of untagged enum VectorOrSingleOrNull at line 3 column 7",
    );
}

#[test]
fn test_yaml_key_is_unknown() {
    assert_invalid_config(
        indoc! {"
        keymap:
          - remap:
              CapsLock: escape
        "
        },
        "keymap[0].remap: data did not match any variant of untagged enum VectorOrSingleOrNull at line 3 column 7",
    );
}

#[test]
fn test_yaml_keymap_array() {
    yaml_assert_parse(indoc! {"
    keymap:
      - remap:
          C-w:
            - Shift-C-w
            - C-x
    "})
}

#[test]
fn test_yaml_keymap_remap_timeout_as_sequence() {
    yaml_assert_parse(indoc! {"
    keymap:
      - remap:
          C-x:
            remap:
              s: C-w
              C-s:
                remap:
                  x: C-z
            timeout_key: [Down,Up]
            timeout_millis: 1000
    "})
}

#[test]
fn test_yaml_keymap_remap_timeout_key_invalid() {
    assert_invalid_config(
        indoc! {"
    keymap:
      - remap:
          C-x:
            timeout_key: invalid_key
            remap:
              s: C-w
    "},
        "keymap[0].remap: data did not match any variant of untagged enum VectorOrSingleOrNull at line 3 column 7",
    );
}

#[test]
fn test_yaml_keymap_remap_timeout_invalid() {
    assert_invalid_config(
        indoc! {"
    keymap:
      - remap:
          C-x:
            timeout_millis: k
            remap:
              s: C-w
    "},
        "keymap[0].remap: data did not match any variant of untagged enum VectorOrSingleOrNull at line 3 column 7",
    );
}

#[test]
fn test_yaml_keymap_remap_property_invalid() {
    // Fails silently
    yaml_assert_parse(indoc! {"
    keymap:
      - remap:
          C-x:
            not_valid_property: k
            remap:
              s: C-w
    "});
}

#[test]
fn test_yaml_keymap_launch() {
    yaml_assert_parse(indoc! {r#"
    keymap:
      - remap:
          KEY_GRAVE:
            launch:
              - "/bin/sh"
              - "-c"
              - "date > /tmp/hotkey_test"
    "#})
}

#[test]
fn test_yaml_keymap_mode() {
    yaml_assert_parse(indoc! {"
    default_mode: insert
    keymap:
      - mode: insert
        remap:
          Esc: { set_mode: normal }
      - mode: normal
        remap:
          i: { set_mode: insert }
          h: Left
          j: Down
          k: Up
          l: Right
    "})
}

#[test]
fn test_yaml_shared_data_anchor() {
    yaml_assert_parse(indoc! {"
    shared:
      terminals: &terminals
        - Gnome-terminal
        - Kitty

    modmap:
      - remap:
          Alt_L: Ctrl_L
        application:
          not: *terminals
      - remap:
          Shift_R: Win_R
        application:
          only: Google-chrome
    "})
}

#[test]
fn test_yaml_fail_on_data_outside_of_config_model() {
    let errmsg = Config::new_from_str(indoc! {"
    terminals: &terminals
      - Gnome-terminal
      - Kitty

    modmap:
      - remap:
          Alt_L: Ctrl_L
        application:
          not: *terminals
      - remap:
          Shift_R: Win_R
        application:
          only: Google-chrome
    "})
    .unwrap_err()
    .to_string();

    assert!(errmsg.contains("unknown field `terminals`"));
}

#[test]
fn test_toml_modmap_basic() {
    toml_assert_parse(indoc! {"
    [[modmap]]
    name = \"Global\"
    [modmap.remap]
    Alt_L = \"Ctrl_L\"

    [[modmap]]
    [modmap.remap]
    Shift_R = \"Win_R\"

    [modmap.application]
    only = \"Google-chrome\"
    "})
}

#[test]
fn test_toml_modmap_application() {
    toml_assert_parse(indoc! {"
    [[modmap]]
    [modmap.remap]
    Alt_L = \"Ctrl_L\"

    [modmap.application]
    not = [ \"Gnome-terminal\" ]

    [[modmap]]
    [modmap.remap]
    Shift_R = \"Win_R\"

    [modmap.application]
    only = \"Google-chrome\"

    "})
}

#[test]
fn test_toml_modmap_application_regex() {
    toml_assert_parse(indoc! {r#"
    [[modmap]]
    [modmap.remap]
    Alt_L = "Ctrl_L"

    [modmap.application]
    not = [ "/^Minecraft/", "/^Minecraft\\//", "/^Minecraft\\d/" ]

    [[modmap]]
    [modmap.remap]
    Shift_R = "Win_R"

    [modmap.application]
    only = "/^Miencraft\\\\/"

    "#})
}

#[test]
fn test_toml_modmap_multi_purpose_key() {
    toml_assert_parse(indoc! {"
    [[modmap]]
    [modmap.remap.Space]
    hold = [ \"Shift_L\" ]
    tap = \"Space\"

    [[modmap]]
    [modmap.remap.Muhenkan]
    hold = [ \"Alt_L\", \"Shift_L\" ]
    tap = [ \"Muhenkan\" ]
    tap_timeout_millis = 500
    "})
}

#[test]
fn test_toml_modmap_multi_purpose_key_multi_key() {
    toml_assert_parse(indoc! {"
    [[modmap]]
    [modmap.remap.Space]
    hold = [ \"Shift_L\" ]
    tap = [ \"Shift_L\", \"A\" ]

    [[modmap]]
    [modmap.remap.Muhenkan]
    hold = [ \"Alt_L\", \"Shift_L\" ]
    tap = [ \"Muhenkan\" ]
    tap_timeout_millis = 500
    "})
}
#[test]
fn test_toml_virtual_modifiers() {
    toml_assert_parse(indoc! {"
    virtual_modifiers = [ \"CapsLock\" ]
    "})
}

#[test]
fn test_toml_modmap_press_release_key() {
    toml_assert_parse(indoc! {r#"
    [[modmap]]
    [modmap.remap.Space.press]
    launch = [ "wmctrl", "-x", "-a", "code.Code" ]
    [modmap.remap.Space.release]
    launch = ["wmctrl", "-x", "-a", "nocturn.Nocturn"]
    "#})
}

#[test]
fn test_toml_keymap_basic() {
    toml_assert_parse(indoc! {"
    [[keymap]]
    name = \"Global\"
    [keymap.remap]
    Alt-Enter = \"Ctrl-Enter\"

    [[keymap]]
    [keymap.remap]
    M-S = \"C-S\"
    "})
}

#[test]
fn test_toml_keymap_lr_modifiers() {
    toml_assert_parse(indoc! {"
    [[keymap]]
    name = \"Global\"
    [keymap.remap]
    Alt_L-Enter = \"Ctrl_L-Enter\"

    [[keymap]]
    [keymap.remap]
    M_R-S = \"C_L-S\"
    "})
}

#[test]
fn test_toml_keymap_application() {
    toml_assert_parse(indoc! {"
    [[keymap]]
    [keymap.remap]
    Alt-Enter = \"Ctrl-Enter\"
    [keymap.application]
    not = \"Gnome-terminal\"
    [[keymap]]
    [keymap.remap]
    Alt-S = \"Ctrl-S\"
    [keymap.application]
    only = \"Gnome-terminal\"
    "})
}

#[test]
fn test_toml_keymap_array() {
    toml_assert_parse(indoc! {"
    [[keymap]]
    [keymap.remap]
    C-w = [\"Shift-C-w\", \"C-x\"]
    "})
}

#[test]
fn test_toml_keymap_remap() {
    toml_assert_parse(indoc! {"
    [[keymap]]
    [keymap.remap.C-x]
    timeout_key = \"Down\"
    timeout_millis = 1_000

    [keymap.remap.C-x.remap]
    s = \"C-w\"

    [keymap.remap.C-x.remap.C-s.remap]
    x = \"C-z\"
    "})
}
#[test]
fn test_toml_keymap_remap_timeout_key_sequence() {
    toml_assert_parse(indoc! {"
    [[keymap]]
    [keymap.remap.C-x]
    timeout_key = [ \"Down\", \"UP\" ]
    timeout_millis = 1_000

    [keymap.remap.C-x.remap]
    s = \"C-w\"

    [keymap.remap.C-x.remap.C-s.remap]
    x = \"C-z\"
    "})
}

#[test]
fn test_toml_keymap_launch() {
    toml_assert_parse(indoc! {r#"
    [[keymap]]
    [keymap.remap.KEY_GRAVE]
    launch = [ "/bin/sh", "-c", "date > /tmp/hotkey_test" ]
    "#})
}

#[test]
fn test_toml_keymap_mode() {
    toml_assert_parse(indoc! {"
    default_mode = \"insert\"

    [[keymap]]
    mode = \"instert\"

    [keymap.remap.Esc]
    set_mode = \"normal\"

    [[keymap]]
    mode = \"normal\"

    [keymap.remap]
    h = \"Left\"
    j = \"Down\"
    k = \"Up\"
    l = \"Right\"

    [keymap.remap.i]
    set_mode = \"insert\"

    "})
}

#[test]
fn test_toml_keymap_mark() {
    toml_assert_parse(indoc! {"
    [[keymap]]
    [keymap.remap]
    C-g = [ \"esc\", { set_mark = false } ]

    [keymap.remap.C-space]
    set_mark = true

    [keymap.remap.C-b]
    with_mark = \"left\"

    [keymap.remap.M-b]
    with_mark = \"C-left\"
    "})
}

#[test]
fn test_toml_shared_data_anchor() {
    toml_assert_parse(indoc! {"
    [shared]
    terminals = [ \"Gnome-terminal\", \"Kitty\" ]

    [[shared.modmap]]
    [shared.modmap.remap]
    Alt_L = \"Ctrl_L\"

    [shared.modmap.application]
    not = \"terminals\"

    [[shared.modmap]]
    [shared.modmap.remap]
    Shift_R = \"Win_R\"

    [shared.modmap.application]
    only = \"Google-chrome\"
    "})
}

#[test]
fn test_toml_fail_on_data_outside_of_config_model() {
    let errmsg = load_first_config(
        indoc! {"
    terminals = [ \"Gnome-terminal\", \"Kitty\" ]

    [[modmap]]
    [modmap.remap]
    Alt_L = \"Ctrl_L\"

    [modmap.application]
    not = [ \"Gnome-terminal\", \"Kitty\" ]

    [[modmap]]
    [modmap.remap]
    Shift_R = \"Win_R\"

    [modmap.application]
    only = \"Google-chrome\"
    "},
        ConfigFiletype::Toml,
    )
    .unwrap_err()
    .to_string();

    assert!(errmsg.contains("unknown field `terminals`"));
}

#[test]
fn test_toml_no_keymap_action() {
    toml_assert_parse(indoc! {"
    [[keymap]]
    [keymap.remap]
    f12 = []
    "})
}

fn toml_assert_parse(toml: &str) {
    let result = load_first_config(toml, ConfigFiletype::Toml);
    if let Err(e) = result {
        panic!("{}", e)
    }
}

fn yaml_assert_parse(yaml: &str) {
    let result = Config::new_from_str(yaml);
    if let Err(e) = result {
        panic!("{}", e)
    }
}

pub fn assert_invalid_config(config: &str, expected: &str) {
    let errmsg = Config::new_from_str(config).unwrap_err().to_string();
    assert_eq!(&errmsg, expected);
}

/// Single-value options may live in any file. Matching the list sections,
/// where earlier rules win, the first file that sets an option wins; later
/// files only fill options still unset.
#[test]
fn test_load_configs_first_scalar_setting_wins() {
    let dir = std::env::temp_dir().join(format!("xremap-merge-scalars-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let first = dir.join("first.yml");
    let second = dir.join("second.yml");

    // The first file that sets an option wins.
    std::fs::write(&first, "keypress_delay_ms: 10\nnotifications: true\n").unwrap();
    std::fs::write(&second, "keypress_delay_ms: 25\n").unwrap();
    let config = load_configs(&[PathBuf::from(&first), PathBuf::from(&second)]).unwrap();
    assert_eq!(config.keypress_delay_ms, 10);
    assert!(config.notifications);

    // A later file fills options the earlier files did not set.
    std::fs::write(&second, "keypress_delay_ms: 25\nbypass: true\n").unwrap();
    let config = load_configs(&[PathBuf::from(&first), PathBuf::from(&second)]).unwrap();
    assert_eq!(config.keypress_delay_ms, 10);
    assert!(config.bypass.0);

    // Options that appear only in the second file apply.
    std::fs::write(&first, "keymap: []\n").unwrap();
    std::fs::write(&second, "keypress_delay_ms: 30\n").unwrap();
    let config = load_configs(&[PathBuf::from(&first), PathBuf::from(&second)]).unwrap();
    assert_eq!(config.keypress_delay_ms, 30);

    // A section option follows the same rule as a whole.
    std::fs::write(&first, "emulate_key_repeat: { delay_ms: 100 }\n").unwrap();
    std::fs::write(&second, "emulate_key_repeat: { delay_ms: 300, interval_ms: 10 }\n").unwrap();
    let config = load_configs(&[PathBuf::from(&first), PathBuf::from(&second)]).unwrap();
    let key_repeat = config.emulate_key_repeat.unwrap();
    assert_eq!(key_repeat.delay, Duration::from_millis(100));
    assert_eq!(key_repeat.interval, Duration::from_millis(33));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn test_emulate_key_repeat_disabled_by_default() {
    let config = Config::new_from_str("keymap: []").unwrap();
    assert!(config.emulate_key_repeat.is_none());

    let config = Config::new_from_str("emulate_key_repeat: false").unwrap();
    assert!(config.emulate_key_repeat.is_none());
}

#[test]
fn test_emulate_key_repeat_defaults() {
    let config = Config::new_from_str("emulate_key_repeat: true").unwrap();
    let options = config.emulate_key_repeat.expect("key repeat should be enabled");
    assert_eq!(options.delay, Duration::from_millis(250));
    assert_eq!(options.interval, Duration::from_millis(33));
}

#[test]
fn test_emulate_key_repeat_explicit() {
    let config = Config::new_from_str(indoc! {"
        emulate_key_repeat:
          delay_ms: 200
          interval_ms: 12
        "})
    .unwrap();
    let options = config.emulate_key_repeat.expect("key repeat should be enabled");
    assert_eq!(options.delay, Duration::from_millis(200));
    assert_eq!(options.interval, Duration::from_millis(12));

    // Each option has its own default.
    let config = Config::new_from_str(indoc! {"
        emulate_key_repeat:
          interval_ms: 12
        "})
    .unwrap();
    let options = config.emulate_key_repeat.expect("key repeat should be enabled");
    assert_eq!(options.delay, Duration::from_millis(250));
    assert_eq!(options.interval, Duration::from_millis(12));
}

#[test]
fn test_emulate_key_repeat_rejects_zero() {
    assert_invalid_config(
        indoc! {"
        emulate_key_repeat:
          interval_ms: 0
        "},
        "emulate_key_repeat: delay_ms and interval_ms must be greater than 0",
    );
    assert_invalid_config(
        indoc! {"
        emulate_key_repeat:
          delay_ms: 0
        "},
        "emulate_key_repeat: delay_ms and interval_ms must be greater than 0",
    );
}

#[test]
fn test_emulate_key_repeat_rejects_unknown_option() {
    assert_invalid_config(
        indoc! {"
        emulate_key_repeat:
          delay: 200
        "},
        "emulate_key_repeat: unknown field `delay`, expected `delay_ms` or `interval_ms` at line 2 column 3",
    );
    assert_invalid_config(
        "emulate_key_repeat: 200",
        "emulate_key_repeat: invalid type: integer `200`, expected true, false or a map with delay_ms and interval_ms at line 1 column 21",
    );
}

#[test]
fn test_ipc_config_defaults() {
    let config = Config::new_from_str(indoc! {"
        keymap:
          - remap:
              f13: { set_mode: normal }
        ipc:
          socket: true
        "})
    .unwrap();
    let ipc = config.ipc.expect("ipc should be enabled");
    assert_eq!(ipc.socket, crate::ipc_server::default_socket_path());
    assert!(!ipc.inject, "injection is off by default");
}

#[test]
fn test_ipc_config_explicit() {
    let config = Config::new_from_str(indoc! {"
        ipc:
          socket: /tmp/my.sock
          inject: true
        "})
    .unwrap();
    let ipc = config.ipc.expect("ipc should be enabled");
    assert_eq!(ipc.socket, Path::new("/tmp/my.sock"));
    assert!(ipc.inject);
}

#[test]
fn test_ipc_disabled_without_section() {
    let config = Config::new_from_str(indoc! {"
        keymap:
          - remap:
              f13: { set_mode: normal }
        "})
    .unwrap();
    assert!(config.ipc.is_none(), "no ipc section means no IPC server");
}

#[test]
fn test_ipc_socket_false_disables() {
    let config = Config::new_from_str(indoc! {"
        ipc:
          socket: false
        "})
    .unwrap();
    assert!(config.ipc.is_none(), "socket: false explicitly disables IPC");
}

/// Two config files are the normal setup for people who keep a shared and a
/// machine-specific file, so every top-level section must survive the merge.
#[test]
fn test_load_configs_keeps_ipc_from_the_second_file() {
    let dir = std::env::temp_dir().join(format!("xremap-merge-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let first = dir.join("first.yml");
    let second = dir.join("second.yml");
    std::fs::write(
        &first,
        indoc! {"
        modmap:
          - remap:
              CapsLock: Esc
        "},
    )
    .unwrap();
    std::fs::write(
        &second,
        indoc! {"
        ipc:
          socket: /tmp/xremap-merge-test.sock
        "},
    )
    .unwrap();

    let config = load_configs(&[PathBuf::from(&first), PathBuf::from(&second)]).unwrap();
    assert_eq!(
        config.ipc,
        Some(IpcOptions {
            socket: PathBuf::from("/tmp/xremap-merge-test.sock"),
            inject: false
        })
    );
    // The modmap of the first file is still there.
    assert_eq!(config.modmaps.len(), 1);

    std::fs::remove_dir_all(&dir).ok();
}

/// The `ipc` section follows the same first-wins rule as the single-value
/// options, per field.
#[test]
fn test_load_configs_ipc_fields_merge_first_wins() {
    let dir = std::env::temp_dir().join(format!("xremap-merge-ipc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let first = dir.join("first.yml");
    let second = dir.join("second.yml");

    // The first file's socket wins; the second file fills `inject`.
    std::fs::write(&first, "ipc:\n  socket: /tmp/one.sock\n").unwrap();
    std::fs::write(&second, "ipc:\n  socket: /tmp/two.sock\n  inject: true\n").unwrap();
    let config = load_configs(&[PathBuf::from(&first), PathBuf::from(&second)]).unwrap();
    assert_eq!(
        config.ipc,
        Some(IpcOptions {
            socket: PathBuf::from("/tmp/one.sock"),
            inject: true
        })
    );

    // An `ipc` section only in the second file still applies.
    std::fs::write(&first, "keymap: []\n").unwrap();
    let config = load_configs(&[PathBuf::from(&first), PathBuf::from(&second)]).unwrap();
    assert_eq!(
        config.ipc,
        Some(IpcOptions {
            socket: PathBuf::from("/tmp/two.sock"),
            inject: true
        })
    );

    std::fs::remove_dir_all(&dir).ok();
}
