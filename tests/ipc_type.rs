#![cfg(feature = "device-test")]

use crate::common::xremap_controller::XremapController;

mod common;

#[test]
#[cfg(feature = "ipc-type")]
pub fn e2e_hello_ipc_type() -> anyhow::Result<()> {
    use crate::common::assert_events;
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

    ctrl.kill()
}

#[test]
#[cfg(not(feature = "ipc-type"))]
pub fn e2e_ipc_type_requires_the_feature() -> anyhow::Result<()> {
    // Without `ipc-type` the tppe-command stays in the wire format but
    // reports that this build cannot type.
    let ctrl = XremapController::builder()
        .ipc_inject(true)
        .config_with_ipc("")?
        .build()?;

    assert_eq!(
        "err type support is not compiled in (build with `--features ipc-type`)\n",
        ctrl.ipc_client_failure(vec!["type", "hi"])?
    );
    ctrl.kill()
}
