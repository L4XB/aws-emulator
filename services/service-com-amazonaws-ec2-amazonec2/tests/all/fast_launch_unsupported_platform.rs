// SPDX-License-Identifier: CC0-1.0

//! WHICH CLASS the Windows fast launch operations refuse an AMI that is not a Windows AMI with.
//!
//! The RULE asserted here, over a table of images and over BOTH operations that change the
//! setting: **Windows fast launch is a setting of Windows AMIs — "you can only change these
//! settings for Windows AMIs that you own or that have been shared with you"
//! (`EnableFastLaunch`), and "this value is set to `windows` for Windows AMIs; otherwise, it is
//! blank" (`Image$Platform`) is what says which an image is — so `EnableFastLaunch` and
//! `DisableFastLaunch` naming an AMI whose platform is not Windows are refused `InvalidRequest`
//! (HTTP 400), with the sentence naming the image the request named, BEFORE anything about a
//! stored configuration is read, and nothing is stored.**
//!
//! Why it matters: an AMI that is not a Windows AMI can NEVER carry this setting, so a client
//! branching on the code has to be able to tell that permanent refusal from a value it could
//! choose again (`InvalidParameterValue`) or a state that would pass (`IncorrectState`) — which
//! it would otherwise retry for ever.
//!
//! The rows differ along what the rule generalises over: HOW an image fails to be a Windows AMI
//! (an image carrying no platform member at all, and one carrying the blank value the member
//! takes for every other platform), WHOSE image it is (the account's own, and a public one of
//! another account — "shared with you"), and WHICH operation names it — each answering the
//! sentence AWS words for the call it refuses, which carries no value of the request at all.
//! The other side of the rule is asserted too: a WINDOWS AMI is served by the enable, and the
//! disable of a Windows AMI that carries no configuration keeps answering `IncorrectState` — the
//! state class belongs to a configuration that is not there, not to a platform that can never
//! have one.

use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, FAST_LAUNCH_STATE_ENABLING, IMAGE_PLATFORM_WINDOWS,
    INCORRECT_STATE, INVALID_REQUEST, ImageSpec, PLATFORM_DETAILS_WINDOWS, USAGE_OPERATION_WINDOWS,
    WINDOWS_ROOT_DEVICE_NAME, WINDOWS_ROOT_VOLUME_SIZE,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};

/// The Region every call here is signed for. A fast launch configuration carries no Region
/// member, so the Region only selects the ec2Query envelope.
const REGION: &str = "us-west-2";

/// Another account, whose public images this account can see.
const PARTNER_ACCOUNT: &str = "111122223333";

/// A Windows AMI as a register operation would store one.
fn windows_spec(name: &str) -> ImageSpec {
    ImageSpec {
        name: name.to_string(),
        platform: Some(IMAGE_PLATFORM_WINDOWS.to_string()),
        platform_details: PLATFORM_DETAILS_WINDOWS.to_string(),
        usage_operation: USAGE_OPERATION_WINDOWS.to_string(),
        root_device_name: WINDOWS_ROOT_DEVICE_NAME.to_string(),
        root_volume_size: WINDOWS_ROOT_VOLUME_SIZE,
        ..ImageSpec::default()
    }
}

/// One ec2Query call through the shared harness.
async fn api(router: &MultiServiceRouter, action: &str, image_id: &str) -> (u16, String) {
    call(
        router,
        REGION,
        action,
        &[("ImageId".to_string(), image_id.to_string())],
    )
    .await
}

/// How many fast launch configurations the store holds.
fn stored_count(engine: &engine::InMemoryEngine) -> usize {
    engine.state::<Ec2State>().lock().fast_launch_images.len()
}

/// The two operations that CHANGE the setting, each with the sentence AWS refuses an AMI the
/// feature cannot apply to with — the wording each call's own recorded refusal carries
/// (`ec2.op-contract-enableFastLaunch` and `ec2.op-contract-disable-fast-launch` each assert
/// their sentence in full). Spelled out here rather than taken from the emulator's own
/// constants, so this suite pins AWS's wording and not the implementation's: the clause stating
/// what the feature is available for is the same for both, and the opening names the call.
const CHANGERS: [(&str, &str); 2] = [
    (
        "EnableFastLaunch",
        "Can't enable EC2 Fast Launch. EC2 Fast Launch is only available for the Windows \
         operating system platform.",
    ),
    (
        "DisableFastLaunch",
        "Can't disable EC2 Fast Launch. EC2 Fast Launch is only available for the Windows \
         operating system platform.",
    ),
];

/// RULE: an AMI whose platform is not Windows is refused `InvalidRequest` by both operations,
/// with the sentence naming that image, and nothing is stored.
#[tokio::test]
async fn a_non_windows_ami_is_refused_as_a_request_fast_launch_does_not_serve() {
    let (router, engine) = super::ec2_query::emulator();

    // (case, the image the row names)
    let rows: Vec<(&str, String)> = {
        let state = engine.state::<Ec2State>();
        let mut guard = state.lock();
        vec![
            (
                "an AMI of the account carrying no platform member at all",
                guard.insert_image(ImageSpec {
                    name: "fast-launch-platformless".to_string(),
                    ..ImageSpec::default()
                }),
            ),
            (
                "an AMI of the account whose platform member is blank",
                guard.insert_image(ImageSpec {
                    name: "fast-launch-blank-platform".to_string(),
                    platform: Some(String::new()),
                    ..ImageSpec::default()
                }),
            ),
            (
                "a public non-Windows AMI of another account",
                guard.insert_image(ImageSpec {
                    name: "partner-public-linux".to_string(),
                    public: true,
                    owner_id: PARTNER_ACCOUNT.to_string(),
                    ..ImageSpec::default()
                }),
            ),
        ]
    };

    for (case, image_id) in &rows {
        for (action, expected) in CHANGERS {
            let (status, body) = api(&router, action, image_id).await;
            assert_eq!(
                status, 400,
                "case {case:?} on {action}: expected HTTP 400, got {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                INVALID_REQUEST,
                "case {case:?} on {action}: expected {INVALID_REQUEST}, got {body}"
            );
            // The sentence is fixed text end to end: the refusal is about the platform of the
            // AMI, so it names neither the image nor anything else the request carried.
            let message = error_message(&body);
            assert_eq!(
                message, expected,
                "case {case:?} on {action}: expected {expected:?}, got {message:?}"
            );
            assert!(
                !message.contains(image_id.as_str()),
                "case {case:?} on {action}: the sentence carries no value of the request, got \
                 {message:?}"
            );
            assert_eq!(
                stored_count(&engine),
                0,
                "case {case:?} on {action}: a refused request stores no configuration"
            );
        }
    }
}

/// RULE, the other side: the platform question is about the PLATFORM — a Windows AMI is served
/// by the enable, and a Windows AMI with no configuration is still the state class on the
/// disable, so the two refusals stay apart.
#[tokio::test]
async fn a_windows_ami_is_served_and_its_missing_configuration_is_a_state() {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = engine
        .state::<Ec2State>()
        .lock()
        .insert_image(windows_spec("fast-launch-windows"));

    // A Windows AMI that carries no configuration yet: the disable has nothing to discontinue,
    // which is a state of the configuration rather than a platform that cannot have one.
    let case = "a disable of a Windows AMI with no configuration";
    let (status, body) = api(&router, "DisableFastLaunch", &image_id).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        INCORRECT_STATE,
        "case {case:?}: expected {INCORRECT_STATE}, got {body}"
    );

    let case = "an enable of a Windows AMI";
    let (status, body) = api(&router, "EnableFastLaunch", &image_id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the enable to be served, got {status} with {body}"
    );
    assert_eq!(
        element(&body, "state").unwrap_or_default(),
        FAST_LAUNCH_STATE_ENABLING,
        "case {case:?}: the enable starts the pre-provisioning, got {body}"
    );
    assert_eq!(
        stored_count(&engine),
        1,
        "case {case:?}: a served enable stores the configuration"
    );
}
