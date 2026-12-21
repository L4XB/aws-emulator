// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for HOW SageMaker's update and start operations word the refusals
//! they answer: the resource a request ADDRESSED and could not be resolved, and the one
//! member of a space that no update may change.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, via the
//! `Emulator` harness `inference_deployment_lifecycle` owns, so what these tests exercise
//! is what a real SDK client gets.
//!
//! The rules under test:
//!
//! * a call that addresses ONE VERSION of an image by its number names that version in its
//!   not-found refusal — `ImageVersion with ARN <image-version arn> does not exist`, the ARN
//!   built from the request's `ImageName` and `Version` — whether the missing part is the
//!   version or the image it would belong to, because the parent's absence is still the
//!   addressed version's absence; a selection that determines no version ARN (an alias, or
//!   the latest version) falls back to naming the image;
//! * a `NotebookInstanceName` this account holds no record for is answered by the calls that
//!   only RESOLVE that record — the describe, the start and the update — with the bare
//!   sentinel token `RecordNotFound`, carrying nothing of the request, while the calls that
//!   act on the running compute instance (the stop, the delete) name the instance's ARN;
//! * an `UpdateSpace` asking for an app type other than the one the space holds is refused
//!   with the service's own fixed sentence for that unsupported update.
//!
//! Each table spans what its rule generalises over rather than one recorded call: which
//! operation resolves the reference, the Region signed for, the shape and case of the name,
//! the version number (including the published bound `ImageVersionNumber range 0..`),
//! whether the parent resource exists at all, and which app type an update asks for.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, Emulator, ACCOUNT};
use crate::studio_user_profiles::seed_studio_domain;

/// A role ARN inside `RoleArn`'s modelled pattern, for the image creates below.
const IMAGE_ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/SageMakerExecution";

/// The whole message a call that addressed ONE version of an image answers when nothing is
/// stored for it. A literal on purpose: this suite is what pins the wording, so it does not
/// ask the implementation what it is. The fixed text is `ImageVersion with ARN ` and ` does
/// not exist`; the only variable part is the version's own ARN.
fn image_version_absent(version_arn: &str) -> String {
    format!("ImageVersion with ARN {version_arn} does not exist")
}

/// The whole message a call answers when the resource it could resolve nothing of is the
/// IMAGE. A literal for the same reason.
fn image_absent(image_arn: &str) -> String {
    format!("Image with ARN {image_arn} does not exist")
}

/// The ARN `ImageVersionArn`'s modelled pattern gives version `version` of the image `name`
/// in `region`: `…:image-version/<name>/<version>`, with the image name LOWERCASED, which
/// that pattern (`image-version/[a-z0-9]([-.]?[a-z0-9])*/[0-9]+`) is what requires.
fn image_version_arn(region: &str, name: &str, version: i64) -> String {
    format!(
        "arn:aws:sagemaker:{region}:{ACCOUNT}:image-version/{}/{version}",
        name.to_lowercase()
    )
}

/// The ARN `ImageArn`'s modelled pattern gives the image `name` in `region`, which keeps the
/// name's own case.
fn image_arn(region: &str, name: &str) -> String {
    format!("arn:aws:sagemaker:{region}:{ACCOUNT}:image/{name}")
}

/// The ARN `NotebookInstanceArn`'s documented form gives the instance `name` in `region`.
fn notebook_instance_arn(region: &str, name: &str) -> String {
    format!("arn:aws:sagemaker:{region}:{ACCOUNT}:notebook-instance/{name}")
}

/// Create the image `name` in `region`, required to succeed.
async fn create_image(emulator: &Emulator, region: &str, name: &str) {
    let (status, created) = emulator
        .call_in(
            region,
            "CreateImage",
            &json!({ "ImageName": name, "RoleArn": IMAGE_ROLE_ARN }),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup {name}/{region}: expected HTTP 200 from CreateImage, got {status} with {created}"
    );
}

/// Add one version to the image `name` in `region`, required to succeed.
async fn create_image_version(emulator: &Emulator, region: &str, name: &str, token: &str) {
    let (status, created) = emulator
        .call_in(
            region,
            "CreateImageVersion",
            &json!({
                "ImageName": name,
                "ClientToken": token,
                "BaseImage": "123456789012.dkr.ecr.us-east-1.amazonaws.com/kernels:1",
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup {name}/{region}: expected HTTP 200 from CreateImageVersion, got {status} with \
         {created}"
    );
}

/// One row of the image-version table: how much of the image exists and which version the
/// request addresses.
struct VersionRow {
    case: &'static str,
    region: &'static str,
    image_name: &'static str,
    /// How many versions the image holds before the call; `None` means the image itself was
    /// never created.
    versions_held: Option<usize>,
    /// The `Version` the refused call addresses.
    version: i64,
}

/// RULE: a call that addresses one version of an image by its NUMBER names that version's
/// own ARN in its not-found refusal, whether the image holds no such version or no image is
/// stored under the name at all.
#[tokio::test]
async fn an_image_version_addressed_by_number_is_refused_by_its_own_arn() {
    // The rows differ along what the rule generalises over: whether the image exists and how
    // many versions it holds, the version number addressed (including `ImageVersionNumber`'s
    // published lower bound 0, one past the highest version held, and a number far beyond
    // it), the Region signed for, and the case and shape of the image name.
    let rows = [
        VersionRow {
            case: "no image at all",
            region: "us-west-2",
            image_name: "never-created-image",
            versions_held: None,
            version: 1,
        },
        VersionRow {
            case: "no image at all, the bound 0 addressed",
            region: "eu-central-1",
            image_name: "a",
            versions_held: None,
            version: 0,
        },
        VersionRow {
            case: "an image holding no version",
            region: "eu-west-1",
            image_name: "Mixed.Case-Image",
            versions_held: Some(0),
            version: 1,
        },
        VersionRow {
            case: "one past the highest version held",
            region: "ap-southeast-2",
            image_name: "held-image",
            versions_held: Some(2),
            version: 3,
        },
        VersionRow {
            case: "a version number far beyond the ones held",
            region: "us-east-1",
            image_name: "kernel.image-7",
            versions_held: Some(1),
            version: 4242,
        },
    ];

    for row in &rows {
        let VersionRow {
            case,
            region,
            image_name,
            versions_held,
            version,
        } = row;
        let emulator = Emulator::new();
        if let Some(held) = versions_held {
            create_image(&emulator, region, image_name).await;
            for index in 0..*held {
                create_image_version(&emulator, region, image_name, &format!("token-{index}"))
                    .await;
            }
        }

        let expected = image_version_absent(&image_version_arn(region, image_name, *version));
        let addressed = json!({ "ImageName": image_name, "Version": version });
        // Every operation that addresses a version by its number words the one fact the same
        // way: the reader, the update and the delete.
        for operation in [
            "DescribeImageVersion",
            "UpdateImageVersion",
            "DeleteImageVersion",
        ] {
            let (status, refused) = emulator.call_in(region, operation, &addressed).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "ResourceNotFound"),
                "case {case:?}/{operation}: expected 400 ResourceNotFound, got {status} with \
                 {refused}"
            );
            assert_eq!(
                message(&refused),
                expected,
                "case {case:?}/{operation}: expected {expected:?}, got {:?}",
                message(&refused)
            );
        }
    }
}

/// RULE: a selection that determines no version ARN — an alias, or the latest version of the
/// image — names the IMAGE instead, because there is no version for the refusal to name.
#[tokio::test]
async fn a_selection_that_names_no_version_falls_back_to_the_image() {
    let region = "us-west-2";
    let emulator = Emulator::new();

    // An image nothing is stored under, addressed without a version number: by an alias, and
    // by the describe's and the update's documented latest-version default.
    let absent = "never-created-image";
    let expected = image_absent(&image_arn(region, absent));
    let selections: [(&str, &str, Value); 4] = [
        (
            "an alias of an absent image",
            "DescribeImageVersion",
            json!({ "ImageName": absent, "Alias": "latest" }),
        ),
        (
            "an alias of an absent image",
            "UpdateImageVersion",
            json!({ "ImageName": absent, "Alias": "latest" }),
        ),
        (
            "the latest version of an absent image",
            "DescribeImageVersion",
            json!({ "ImageName": absent }),
        ),
        (
            "the latest version of an absent image",
            "UpdateImageVersion",
            json!({ "ImageName": absent }),
        ),
    ];
    for (case, operation, body) in &selections {
        let (status, refused) = emulator.call_in(region, operation, body).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ResourceNotFound"),
            "case {case:?}/{operation}: expected 400 ResourceNotFound, got {status} with \
             {refused}"
        );
        assert_eq!(
            message(&refused),
            expected,
            "case {case:?}/{operation}: expected {expected:?}, got {:?}",
            message(&refused)
        );
    }

    // An image that IS stored, addressed by an alias none of its versions holds: the image is
    // named beside what of it could not be resolved.
    let held = "held-image";
    create_image(&emulator, region, held).await;
    create_image_version(&emulator, region, held, "token-0").await;
    let (status, refused) = emulator
        .call_in(
            region,
            "UpdateImageVersion",
            &json!({ "ImageName": held, "Alias": "unattached" }),
        )
        .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ResourceNotFound"),
        "case an unattached alias: expected 400 ResourceNotFound, got {status} with {refused}"
    );
    let expected = format!(
        "Could not find alias \"unattached\" of image \"{}\".",
        image_arn(region, held)
    );
    assert_eq!(
        message(&refused),
        expected,
        "case an unattached alias: expected {expected:?}, got {:?}",
        message(&refused)
    );
}

/// RULE: the notebook-instance calls that only RESOLVE the stored record — the describe, the
/// start and the update — answer a name this account holds no instance under with the bare
/// sentinel token, carrying nothing of the request; the calls that act on the running compute
/// instance name the instance's ARN in this family's `does not exist` sentence.
#[tokio::test]
async fn an_absent_notebook_instance_is_the_bare_sentinel_for_the_record_calls() {
    // A literal on purpose: this suite is what pins the token a client compares against, so
    // it does not ask the implementation what it is. It interpolates NOTHING.
    const SENTINEL: &str = "RecordNotFound";

    // The rows differ along what the rule generalises over: the shapes
    // `NotebookInstanceName`'s modelled `len 0..63` / `^[a-zA-Z0-9](-*[a-zA-Z0-9])*$` admits
    // (one character, hyphenated, double-hyphenated, digits only, the 63-character maximum),
    // the Region signed for, and — for the update — how many members the refused request
    // carries, none of which may reach the message.
    let longest = "n".repeat(63);
    let rows: Vec<(&str, &str, String, Value)> = vec![
        ("a single-character name", "us-east-1", "a".to_string(), json!({})),
        (
            "a hyphenated name, an update carrying members",
            "eu-west-1",
            "never-created-notebook".to_string(),
            json!({ "InstanceType": "ml.t3.medium", "VolumeSizeInGB": 20 }),
        ),
        (
            "an inner double hyphen",
            "ap-southeast-2",
            "never--created".to_string(),
            json!({}),
        ),
        (
            "digits only",
            "us-west-2",
            "2024".to_string(),
            json!({ "RootAccess": "Disabled" }),
        ),
        (
            "the longest name the length bound admits",
            "eu-central-1",
            longest,
            json!({}),
        ),
    ];

    let emulator = Emulator::new();
    for (case, region, name, extra) in &rows {
        for operation in [
            "DescribeNotebookInstance",
            "StartNotebookInstance",
            "UpdateNotebookInstance",
        ] {
            let mut body = json!({ "NotebookInstanceName": name });
            if operation == "UpdateNotebookInstance" {
                for (member, value) in extra.as_object().expect("an object of extra members") {
                    body[member] = value.clone();
                }
            }
            let (status, refused) = emulator.call_in(region, operation, &body).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "ValidationException"),
                "case {case:?}/{operation}: expected 400 ValidationException, got {status} \
                 with {refused}"
            );
            assert_eq!(
                message(&refused),
                SENTINEL,
                "case {case:?}/{operation}: expected {SENTINEL:?}, got {:?}",
                message(&refused)
            );
        }

        // The contrast the split rests on: the calls that act on the running instance name
        // the resource they could not act on.
        let at_the_arn = format!(
            "Notebook Instance {} does not exist",
            notebook_instance_arn(region, name)
        );
        for operation in ["StopNotebookInstance", "DeleteNotebookInstance"] {
            let (status, refused) = emulator
                .call_in(region, operation, &json!({ "NotebookInstanceName": name }))
                .await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "ValidationException"),
                "case {case:?}/{operation}: expected 400 ValidationException, got {status} \
                 with {refused}"
            );
            assert_eq!(
                message(&refused),
                at_the_arn,
                "case {case:?}/{operation}: expected {at_the_arn:?}, got {:?}",
                message(&refused)
            );
        }
    }
}

/// RULE: a space's app type is settled when the space is created, so an `UpdateSpace` asking
/// for any other app type is refused with the service's own fixed sentence for an update of
/// that member, whatever app type is asked and whether or not the space holds one.
#[tokio::test]
async fn update_space_refuses_an_app_type_change_with_the_services_own_sentence() {
    // A literal on purpose: this suite is what pins the wording. It carries NOTHING from the
    // request — the rule is about the member, not about any value a caller chose.
    const NOT_SUPPORTED: &str = "Updating AppType for Space is not supported.";

    let region = "us-east-1";
    let domain_id = "d-apptypewording";
    let emulator = Emulator::new();
    seed_studio_domain(&emulator, region, domain_id);

    // The rows are app types the space does not hold, taken from the modelled `AppType` enum
    // (smithy_query shape=AppType: JupyterServer, KernelGateway, DetailedProfiler,
    // TensorBoard, CodeEditor, JupyterLab, RStudioServerPro, RSessionGateway, Canvas), and
    // they also differ along what the space itself holds: a space created WITH an app type,
    // and one created without any.
    let asked = [
        "Canvas",
        "CodeEditor",
        "DetailedProfiler",
        "JupyterServer",
        "KernelGateway",
        "RSessionGateway",
        "RStudioServerPro",
        "TensorBoard",
    ];
    let spaces: [(&str, &str, Value); 2] = [
        (
            "a space holding JupyterLab",
            "typed-space",
            json!({ "AppType": "JupyterLab" }),
        ),
        ("a space holding no app type", "untyped-space", json!({})),
    ];

    for (case, space_name, settings) in &spaces {
        let (status, created) = emulator
            .call_in(
                region,
                "CreateSpace",
                &json!({
                    "DomainId": domain_id,
                    "SpaceName": space_name,
                    "SpaceDisplayName": "analysis area",
                    "SpaceSettings": settings,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {case:?}: expected HTTP 200 from CreateSpace, got {status} with {created}"
        );

        for app_type in asked {
            let (status, refused) = emulator
                .call_in(
                    region,
                    "UpdateSpace",
                    &json!({
                        "DomainId": domain_id,
                        "SpaceName": space_name,
                        "SpaceDisplayName": "renamed",
                        "SpaceSettings": { "AppType": app_type },
                    }),
                )
                .await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "ValidationException"),
                "case {case:?}/{app_type}: expected 400 ValidationException, got {status} \
                 with {refused}"
            );
            assert_eq!(
                message(&refused),
                NOT_SUPPORTED,
                "case {case:?}/{app_type}: expected {NOT_SUPPORTED:?}, got {:?}",
                message(&refused)
            );

            // Nothing of the refused call landed: the space keeps the display name it was
            // created with.
            let (status, described) = emulator
                .call_in(
                    region,
                    "DescribeSpace",
                    &json!({ "DomainId": domain_id, "SpaceName": space_name }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}/{app_type}: expected HTTP 200 from DescribeSpace, got {status} \
                 with {described}"
            );
            assert_eq!(
                described.get("SpaceDisplayName"),
                Some(&json!("analysis area")),
                "case {case:?}/{app_type}: a refused update must change nothing, got \
                 {described}"
            );
        }
    }
}
