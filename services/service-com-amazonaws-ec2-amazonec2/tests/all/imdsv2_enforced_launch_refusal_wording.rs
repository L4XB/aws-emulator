// SPDX-License-Identifier: CC0-1.0

//! The WORDING of the refusal an account's IMDSv2 enforcement answers a launch with, driven
//! over the wire EC2 speaks (`ec2Query`): the setting is put in place through
//! `ModifyInstanceMetadataDefaults` and every row is a real `RunInstances` call.
//!
//! THE RULE UNDER TEST: a refusal carries the sentence AWS words for its error CLASS, so every
//! launch the account's enforcement does not admit — "when enforcement is enabled, the instance
//! can't launch unless IMDSv2 (`HttpTokens`) is set to `required`"
//! (`ModifyInstanceMetadataDefaultsRequest$HttpTokensEnforced`) — is answered HTTP 400
//! `UnsupportedOperation` with that class's one FIXED sentence, which names the account setting
//! that refused the launch and both remedies the caller has, and interpolates nothing from the
//! request. Whether the launch spelled its own `HttpTokens`, inherited it from the account's
//! default or overrode a default with it, how many instances it asked for, what else it
//! carried and whether it was only a `DryRun` probe change nothing about the sentence.
//!
//! The rows span what the rule generalises over: where the effective `HttpTokens` comes from,
//! how many instances the launch asks for, which other members the request carries, and
//! whether it is a probe. No row is the specification: each is one input along the rule.
//!
//! The sentence is spelled out here as a literal rather than read from `ec2::state`: a suite
//! that imported the service's own constant would pass by agreeing with itself.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, elements, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for: the one the default network is seeded for, so a
/// launch that names no subnet lands in the account's default subnet.
const REGION: &str = "us-east-1";

/// EC2's code for a request that asked for something it does not support for what the request
/// named, and the status it carries.
const UNSUPPORTED_OPERATION: &str = "UnsupportedOperation";
const UNSUPPORTED_STATUS: u16 = 400;

/// The ONE sentence this refusal class carries, exactly as AWS words it.
const IMDSV2_ENFORCED_LAUNCH_MESSAGE: &str = concat!(
    "You can't launch instances with IMDSv1 because httpTokensEnforced is enabled for this ",
    "account. Either launch the instance with httpTokens=required or contact your account ",
    "owner to disable httpTokensEnforced using the ModifyInstanceMetadataDefaults API or the ",
    "account settings in the EC2 console."
);

/// `HttpTokensState`'s two members, as the wire carries them
/// (`InstanceMetadataOptionsRequest$HttpTokens`).
const REQUIRED: &str = "required";
const OPTIONAL: &str = "optional";

/// The emulator the rows drive.
fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// One call to `action` with `params`, as its HTTP status and XML body.
async fn call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// An image id of the account a launch can name.
async fn image_id(router: &MultiServiceRouter) -> String {
    let case = "the image the rows launch from";
    let (status, images) = call(router, "DescribeImages", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the published images must be readable, got {status} {images}"
    );
    element(&images, "imageId")
        .unwrap_or_else(|| panic!("case {case:?}: no <imageId> in {images}"))
}

/// Put one account-level IMDS default setting to `value`.
async fn set_default(router: &MultiServiceRouter, case: &str, member: &str, value: &str) {
    let (status, body) = call(
        router,
        "ModifyInstanceMetadataDefaults",
        &[param(member, value)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the account default {member}={value} must be set, got {status} {body}"
    );
}

/// Every instance id the account holds, read back through `DescribeInstances`.
async fn instance_ids(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, instances) = call(router, "DescribeInstances", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the read back must be served, got {status} {instances}"
    );
    elements(&instances, "instanceId")
}

/// One row: the account's own `HttpTokens` default, and the launch that is refused under the
/// account's enforcement.
struct Row {
    case: &'static str,
    /// The account's own `HttpTokens` default in force for the launch, or `None` for an account
    /// that states no preference for it.
    account_http_tokens: Option<&'static str>,
    /// The extra form fields the launch carries beside the image and the counts.
    extra: &'static [(&'static str, &'static str)],
    /// How many instances the launch asks for.
    count: &'static str,
}

/// The rows: every way a launch can end up running IMDSv1, crossed with what else the request
/// carries. Every one of them is refused, and refused with the same sentence.
const ROWS: &[Row] = &[
    Row {
        case: "a launch that asks for IMDSv1 itself",
        account_http_tokens: None,
        extra: &[("MetadataOptions.HttpTokens", OPTIONAL)],
        count: "1",
    },
    Row {
        case: "a launch that inherits IMDSv1 from the account's default",
        account_http_tokens: Some(OPTIONAL),
        extra: &[],
        count: "1",
    },
    Row {
        case: "a launch that overrides the account's IMDSv2 default with IMDSv1",
        account_http_tokens: Some(REQUIRED),
        extra: &[("MetadataOptions.HttpTokens", OPTIONAL)],
        count: "1",
    },
    Row {
        case: "a launch of several instances",
        account_http_tokens: None,
        extra: &[("MetadataOptions.HttpTokens", OPTIONAL)],
        count: "3",
    },
    Row {
        case: "a launch that sets the endpoint, the hop limit and the tags beside IMDSv1",
        account_http_tokens: None,
        extra: &[
            ("MetadataOptions.HttpTokens", OPTIONAL),
            ("MetadataOptions.HttpEndpoint", "enabled"),
            ("MetadataOptions.HttpPutResponseHopLimit", "3"),
            ("MetadataOptions.InstanceMetadataTags", "enabled"),
        ],
        count: "1",
    },
    Row {
        case: "a launch that names an instance type, a client token and a tag",
        account_http_tokens: None,
        extra: &[
            ("MetadataOptions.HttpTokens", OPTIONAL),
            ("InstanceType", "t3.micro"),
            ("ClientToken", "imdsv1-launch-token"),
            ("TagSpecification.1.ResourceType", "instance"),
            ("TagSpecification.1.Tag.1.Key", "Name"),
            ("TagSpecification.1.Tag.1.Value", "refused"),
        ],
        count: "1",
    },
    Row {
        // "Checks whether you have the required permissions for the action, without actually
        // making the request" (`RunInstancesRequest$DryRun`): a probe of a launch this service
        // will not perform at all is answered that refusal, with its sentence.
        case: "a probe of a launch the enforcement does not admit",
        account_http_tokens: None,
        extra: &[("MetadataOptions.HttpTokens", OPTIONAL), ("DryRun", "true")],
        count: "1",
    },
];

/// The form fields of `row`'s launch of `image_id`.
fn launch_params(image_id: &str, row: &Row) -> Vec<Param> {
    let mut params = vec![
        param("ImageId", image_id),
        param("MinCount", row.count),
        param("MaxCount", row.count),
    ];
    for (name, value) in row.extra {
        params.push(param(name, value));
    }
    params
}

/// RULE: every launch the account's IMDSv2 enforcement does not admit is refused HTTP 400
/// `UnsupportedOperation` with the class's one fixed sentence, and nothing is launched.
#[tokio::test]
async fn every_enforced_launch_refusal_carries_the_same_fixed_sentence() {
    let router = emulator();
    let image_id = image_id(&router).await;
    set_default(&router, "the account's enforcement", "HttpTokensEnforced", "enabled").await;

    for row in ROWS {
        let case = row.case;
        set_default(
            &router,
            case,
            "HttpTokens",
            // "To remove a parameter's account-level default setting, specify `no-preference`"
            // (`ModifyInstanceMetadataDefaults`), so no row inherits the row before it.
            row.account_http_tokens.unwrap_or("no-preference"),
        )
        .await;
        let (status, body) = call(&router, "RunInstances", &launch_params(&image_id, row)).await;
        let (code, message) = (error_code(&body), error_message(&body));
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (
                UNSUPPORTED_STATUS,
                UNSUPPORTED_OPERATION,
                IMDSV2_ENFORCED_LAUNCH_MESSAGE
            ),
            "case {case:?}: expected the enforced-launch refusal, got {status} {body}"
        );
        let ids = instance_ids(&router, case).await;
        assert!(
            ids.is_empty(),
            "case {case:?}: a refused launch must create nothing, got {ids:?}"
        );
    }
}

/// RULE (the sentence is FIXED): it interpolates nothing from the request, so no value the
/// caller sent — the image, the instance type, the client token, the counts, the metadata
/// option words themselves — appears in it, whichever request was refused.
#[tokio::test]
async fn the_sentence_interpolates_nothing_from_the_refused_request() {
    let router = emulator();
    let image_id = image_id(&router).await;
    set_default(&router, "the account's enforcement", "HttpTokensEnforced", "enabled").await;
    set_default(&router, "the account's default", "HttpTokens", "no-preference").await;

    let row = Row {
        case: "a launch naming an image, a type, a token and a tag",
        account_http_tokens: None,
        extra: &[
            ("MetadataOptions.HttpTokens", OPTIONAL),
            ("InstanceType", "m5.large"),
            ("ClientToken", "a-token-the-sentence-must-not-echo"),
        ],
        count: "2",
    };
    let case = row.case;
    let (status, body) = call(&router, "RunInstances", &launch_params(&image_id, &row)).await;
    assert_eq!(
        status, UNSUPPORTED_STATUS,
        "case {case:?}: expected HTTP {UNSUPPORTED_STATUS}, got {status} {body}"
    );
    let message = error_message(&body);
    for sent in [
        image_id.as_str(),
        "m5.large",
        "a-token-the-sentence-must-not-echo",
        "MetadataOptions",
    ] {
        assert!(
            !message.contains(sent),
            "case {case:?}: the fixed sentence must not carry the request's {sent:?}, got \
             {message:?}"
        );
    }
    assert_eq!(
        message, IMDSV2_ENFORCED_LAUNCH_MESSAGE,
        "case {case:?}: expected the class's fixed sentence, got {message:?}"
    );
}
