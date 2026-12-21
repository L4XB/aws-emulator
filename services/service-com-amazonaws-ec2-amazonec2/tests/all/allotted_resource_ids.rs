// SPDX-License-Identifier: CC0-1.0

//! The IDS THIS SERVICE ALLOTS to the resources AWS hands an OPAQUE identifier for, driven over
//! the wire the service actually speaks: `ec2Query` — an `application/x-www-form-urlencoded`
//! POST whose body carries `Action=<Operation>`, answered with XML (README.md / OPERATIONS.md
//! "Wire protocol").
//!
//! THE RULE: an id EC2 issues is ALLOTTED out of a wide identifier space, not counted up from
//! one, so the digits of one id carry no ordinal a reader could count with, derive its
//! neighbour from or guess the next of — while the ORDER the ids sort in is still the order the
//! resources were created in, which is the order the describes of these resources report and
//! page over. A counter written out in hexadecimal breaks the first half (it prints as a run of
//! `0`s and one or two significant digits, which clients that validate or correlate ids by the
//! form AWS mints them in reject), and a random draw would break the second.
//!
//! The rows span what the rule generalises over: the RESOURCE KIND whose mint is asked (the
//! IPAM external resource verification token and the AMI usage report, two kinds minted by
//! different operations through the one shared mint) and WHICH id of a run it is (the first,
//! the ones after it, and the last — each compared with the id minted before it).

use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, IMAGE_USAGE_REPORT_ID_PREFIX,
    IPAM_VERIFICATION_TOKEN_ID_PREFIX, ImageSpec,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, emulator};
use super::wire::is_long_id;

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// How many ids of one kind a row mints: enough that a counter would show as a run of
/// consecutive values, and few enough to stay a fast test.
const MINTS: usize = 6;

/// One form field.
fn p(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

/// One call that has to succeed, answering its body.
async fn ec2_ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with {body}"
    );
    body
}

/// The identifier the long id form `<prefix>-<17 hex digits>` carries, as the number its digits
/// spell — the value a counter-minted id would print in sequence.
fn identifier(case: &str, prefix: &str, id: &str) -> u128 {
    let suffix = id
        .strip_prefix(prefix)
        .and_then(|rest| rest.strip_prefix('-'))
        .unwrap_or_else(|| panic!("case {case:?}: {id:?} is not an id of {prefix}"));
    u128::from_str_radix(suffix, 16)
        .unwrap_or_else(|error| panic!("case {case:?}: {id:?} is not hexadecimal: {error}"))
}

/// Assert the rule over the ids one resource kind's mint allotted, in the order they were
/// minted.
fn assert_allotted(case: &str, prefix: &str, ids: &[String]) {
    assert_eq!(
        ids.len(),
        MINTS,
        "case {case:?}: expected {MINTS} ids to compare, got {ids:?}"
    );
    let mut previous: Option<u128> = None;
    for (position, id) in ids.iter().enumerate() {
        assert!(
            is_long_id(prefix, id),
            "case {case:?} id {position}: expected the long id form {prefix}-<17 lowercase hex \
             digits>, got {id:?}"
        );
        let numbered = identifier(case, prefix, id);
        assert_ne!(
            numbered, 0,
            "case {case:?} id {position}: the all-zero id names nothing, got {id:?}"
        );
        assert_eq!(
            ids.iter().filter(|other| *other == id).count(),
            1,
            "case {case:?} id {position}: expected {id:?} to be minted once, got {ids:?}"
        );
        if let Some(before) = previous {
            // Creation order is still id order, so a describe that pages in id order pages in
            // the order the resources were created in.
            assert!(
                numbered > before,
                "case {case:?} id {position}: expected an id above the one minted before it, \
                 got {id:?} after {before:#x}"
            );
            // And the digits carry no ordinal: the next id is not the next NUMBER, and it is
            // not a neighbour a single mistyped digit lands on.
            assert!(
                numbered - before > 1,
                "case {case:?} id {position}: expected an allotted identifier rather than the \
                 next value of a count, got {id:?} after {before:#x}"
            );
            assert_ne!(
                numbered / 16,
                before / 16,
                "case {case:?} id {position}: expected an id that differs from the one before it \
                 in more than its last digit, got {id:?} after {before:#x}"
            );
        }
        previous = Some(numbered);
    }
}

/// RULE: the ids this service allots to a verification token and to an AMI usage report are of
/// the long id form, climb with every mint, and carry no ordinal a caller could count with.
#[tokio::test]
async fn allotted_ids_climb_without_carrying_a_count() {
    let (router, engine) = emulator();

    // The IPAM every verification token of this test is minted by, and the account's own AMI
    // every usage report is created over, each put in place through the service rather than
    // written into a response here.
    let case = "the IPAM the tokens are minted by";
    let ipam = ec2_ok(&router, case, "CreateIpam", &[]).await;
    let ipam_id = element(&ipam, "ipamId")
        .unwrap_or_else(|| panic!("case {case:?}: the create must report an ipamId: {ipam}"));
    let image_id = engine.state::<Ec2State>().lock().insert_image(ImageSpec {
        name: "allotted-resource-ids".to_string(),
        ..ImageSpec::default()
    });

    let mut token_ids: Vec<String> = Vec::new();
    let mut report_ids: Vec<String> = Vec::new();
    for nth in 0..MINTS {
        let case = "a minted verification token";
        let body = ec2_ok(
            &router,
            case,
            "CreateIpamExternalResourceVerificationToken",
            &[p("IpamId", &ipam_id)],
        )
        .await;
        token_ids.push(
            element(&body, "ipamExternalResourceVerificationTokenId").unwrap_or_else(|| {
                panic!("case {case:?} ({nth}): the create must report the token id: {body}")
            }),
        );

        let case = "a created AMI usage report";
        let body = ec2_ok(
            &router,
            case,
            "CreateImageUsageReport",
            &[
                p("ImageId", &image_id),
                p("ResourceType.1.ResourceType", "ec2:Instance"),
            ],
        )
        .await;
        report_ids.push(element(&body, "reportId").unwrap_or_else(|| {
            panic!("case {case:?} ({nth}): the create must report the report id: {body}")
        }));
    }

    assert_allotted(
        "the verification token ids",
        IPAM_VERIFICATION_TOKEN_ID_PREFIX,
        &token_ids,
    );
    assert_allotted(
        "the AMI usage report ids",
        IMAGE_USAGE_REPORT_ID_PREFIX,
        &report_ids,
    );

    // The two kinds draw from ONE mint, so no id of either kind is an id of the other: a value
    // read under the wrong prefix names nothing.
    for token in &token_ids {
        assert!(
            !is_long_id(IMAGE_USAGE_REPORT_ID_PREFIX, token),
            "expected the token id {token:?} to belong to its own id space"
        );
    }
}
