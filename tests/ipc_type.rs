#![cfg(feature = "device-test")]

mod common;

#[cfg(feature = "ipc-type")]
fn locale_available() -> bool {
    std::fs::exists("/usr/share/X11/locale").unwrap_or_default()
}

#[test]
#[cfg(feature = "ipc-type")]
pub fn e2e_hello_ipc_type() -> anyhow::Result<()> {
    use crate::common::assert_events;
    use crate::common::xremap_controller::XremapController;
    use evdev::KeyCode;
    use indoc::indoc;

    let mut ctrl = XremapController::builder()
        .ipc_inject(true)
        .config_with_ipc("")?
        .allow_stdio_errors(true)
        .build()?;

    assert_eq!("ok\n", ctrl.ipc_client(vec!["type", "hi"])?);

    assert_events(
        ctrl.fetch_until_key(KeyCode::KEY_I)?,
        indoc! {"
            h:1
            h:0
            i:1
            i:0
        "},
    );

    assert_eq!(
        "err text too long (max 4096 characters)\n",
        ctrl.ipc_client_failure(vec!["type", &"a".repeat(4097)])?
    );

    // Character unsupported with layout methods
    assert_eq!(
        "err cannot type '中' with methods 'keys,compose'\n",
        ctrl.ipc_client_failure(vec!["type", "--method", "keys,compose", "中"])?
    );

    // Invalid method
    ctrl.ipc_client_with(vec!["type", "--method", "bogus", "x"], None)?
        .wait_for_output()?
        .stderr
        .contains("possible values: keys, compose, unicode");

    // Leading and trailing space is preserved
    assert_eq!("ok\n", ctrl.ipc_client(vec!["type", " a b "])?);

    assert_events(
        ctrl.fetch()?,
        indoc! {"
            space:1
            space:0
            a:1
            a:0
            space:1
            space:0
            b:1
            b:0
            space:1
            space:0
        "},
    );

    // Newlines and tabs are turned into keys.
    assert_eq!("ok\n", ctrl.ipc_client(vec!["type", "a\tb\n"])?);

    assert_events(
        ctrl.fetch_until_key(KeyCode::KEY_ENTER)?,
        indoc! {"
            a:1
            a:0
            tab:1
            tab:0
            b:1
            b:0
            enter:1
            enter:0
        "},
    );

    // Use stdin
    let stdio = ctrl
        .ipc_client_with(vec!["type", "--stdin"], Some("x".into()))?
        .wait_for_output()?;
    assert_eq!("ok\n", stdio.stdout);

    assert_events(
        ctrl.fetch_until_key(KeyCode::KEY_X)?,
        indoc! {"
            x:1
            x:0
        "},
    );

    ctrl.kill()
}

#[test]
#[cfg(feature = "ipc-type")]
pub fn e2e_ipc_type_more() -> anyhow::Result<()> {
    use crate::common::assert_events;
    use crate::common::xremap_controller::XremapController;
    use evdev::KeyCode;
    use indoc::indoc;
    use xremap::private::typist_available;

    if !typist_available() {
        // These tests can't run without keymap.
        return Ok(());
    }

    let mut ctrl = XremapController::builder()
        .ipc_inject(true)
        .config_with_ipc("")?
        .allow_stdio_errors(true)
        .build()?;

    // Combos needed for output
    assert_eq!("ok\n", ctrl.ipc_client(vec!["type", "aA"])?);

    assert_events(
        ctrl.fetch_until_key(KeyCode::KEY_LEFTSHIFT)?,
        indoc! {"
            a:1
            a:0
            leftshift:1
            a:1
            a:0
            leftshift:0
        "},
    );

    // Fallback to unicode method by default
    assert_eq!("ok\n", ctrl.ipc_client(vec!["type", "中"])?);

    assert_events(
        ctrl.fetch_until_key(KeyCode::KEY_ENTER)?,
        indoc! {"
            leftctrl:1
            leftshift:1
            u:1
            u:0
            leftshift:0
            leftctrl:0
            4:1
            4:0
            e:1
            e:0
            2:1
            2:0
            d:1
            d:0
            enter:1
            enter:0
        "},
    );

    // Only use unicode method
    assert_eq!("ok\n", ctrl.ipc_client(vec!["type", "--method", "unicode", "a"])?);

    assert_events(
        ctrl.fetch_until_key(KeyCode::KEY_ENTER)?,
        indoc! {"
            leftctrl:1
            leftshift:1
            u:1
            u:0
            leftshift:0
            leftctrl:0
            6:1
            6:0
            1:1
            1:0
            enter:1
            enter:0
        "},
    );
    ctrl.kill()
}

#[cfg(feature = "ipc-type")]
#[test]
pub fn e2e_xkbcommon_layout() -> anyhow::Result<()> {
    use crate::common::assert_events;
    use crate::common::xremap_controller::XremapController;
    use evdev::KeyCode;
    use indoc::indoc;

    if !locale_available() {
        return Ok(());
    }
    let mut ctrl = XremapController::builder()
        .env_var("LC_ALL", "en_US.UTF-8")
        .allow_stdio_errors(true)
        .ipc_inject(true)
        .config_with_ipc("")?
        .build()?;

    // `de` has a dead_acute key: `´` then `e` gives `é`.
    assert_eq!("ok\n", ctrl.ipc_client(vec!["type", "--layout", "de", "--variant", "", "é"])?);
    // A three-part sequence: dead_circumflex + dead_acute + a = ấ.
    assert_eq!("ok\n", ctrl.ipc_client(vec!["type", "--layout", "de", "--variant", "", "ấ"])?);

    assert_events(
        ctrl.fetch_until_key(KeyCode::KEY_A)?,
        indoc! {"
            equal:1
            equal:0
            e:1
            e:0
            equal:1
            equal:0
            rightalt:1
            apostrophe:1
            apostrophe:0
            rightalt:0
            a:1
            a:0
            "},
    );

    // Plain `us` has no dead keys, so `é` is not reachable with real keys.
    assert_eq!("ok\n", ctrl.ipc_client(vec!["type", "--layout", "us", "--variant", "", "é"])?);
    // `us(intl)` does.
    assert_eq!("ok\n", ctrl.ipc_client(vec!["type", "--layout", "us", "--variant", "intl", "é"])?);

    assert_events(
        ctrl.fetch_until_key(KeyCode::KEY_E)?,
        indoc! {"
            leftctrl:1
            leftshift:1
            u:1
            u:0
            leftshift:0
            leftctrl:0
            e:1
            e:0
            9:1
            9:0
            enter:1
            enter:0
            rightalt:1
            e:1
            e:0
            rightalt:0
            "},
    );

    assert_eq!(
        "err cannot compile XKB keymap for layout 'foo'\n",
        ctrl.ipc_client_failure(vec!["type", "--layout", "foo", "bar"])?
    );
    assert_eq!(
        "err cannot compile XKB keymap for layout 'us'\n",
        ctrl.ipc_client_failure(vec!["type", "--layout", "us", "--variant", "foo", "bar"])?
    );

    ctrl.kill()
}

#[cfg(feature = "ipc-type")]
#[test]
pub fn e2e_xkbcommon_custom_compose_file() -> anyhow::Result<()> {
    use crate::common::assert_events;
    use crate::common::xremap_controller::XremapController;
    use evdev::KeyCode;
    use indoc::indoc;

    if !locale_available() {
        return Ok(());
    }
    let file = std::env::temp_dir().join(format!("xremap-compose-{}", fastrand::u64(..)));
    std::fs::write(
        &file,
        indoc! {"
                <dead_acute> <e> : \"中文\"
                <dead_acute> <a> : \"字\"
                "},
    )?;

    let mut ctrl = XremapController::builder()
        .env_var("XCOMPOSEFILE", &file.to_string_lossy())
        .env_var("LC_ALL", "en_US.UTF-8")
        .allow_stdio_errors(true)
        .ipc_inject(true)
        .config_with_ipc("")?
        .build()?;

    // One-char sequence works
    assert_eq!(
        "ok\n",
        ctrl.ipc_client(vec![
            "type",
            "--method",
            "keys,compose",
            "--layout",
            "de",
            "--variant",
            "",
            "字"
        ])?
    );

    assert_events(
        ctrl.fetch_until_key(KeyCode::KEY_A)?,
        indoc! {"
            equal:1
            equal:0
            leftctrl:1
            leftctrl:0
            a:1
            a:0
        "},
    );

    // Two-char sequence is ignored.
    assert_eq!(
        "err cannot type '中' with methods 'keys,compose'\n",
        ctrl.ipc_client_failure(vec![
            "type",
            "--method",
            "keys,compose",
            "--layout",
            "de",
            "--variant",
            "",
            "中文"
        ])?
    );

    ctrl.kill()
}
