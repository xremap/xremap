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
