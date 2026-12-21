// SPDX-License-Identifier: CC0-1.0

//! How `CreateImage` CLASSIFIES the instance id it is given, end to end over the wire the
//! service actually speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body
//! carries `Action=<Operation>`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! THE RULE: this operation LOOKS its instance id UP rather than decoding it, so only a value
//! outside the two forms EC2 publishes for a resource id — the prefix with 8 or 17 lowercase
//! hexadecimal digits — is `InvalidInstanceID.Malformed` ("The instance ID '<id>' is
//! malformed"), and EVERY value inside one of those forms that names no instance of the signed
//! Region is `InvalidInstanceID.NotFound` ("The instance ID '<id>' does not exist"). The two
//! codes mean different things to a caller: `Malformed` is a permanent bug in its own request,
//! while `NotFound` is an instance that is gone, in another Region, or not visible yet — which
//! is what an SDK waiter or a reconciler branches on.
//!
//! The rows span what the rule generalises over: which half of the rule a value falls in, WHY it
//! is outside the id form (no form at all, another kind's prefix, upper-case digits, a width
//! between and beyond the two published ones), WHICH value inside the form names no instance
//! (the all-zero placeholder, a long form whose leading digit is above zero, a long form of the
//! issued shape nothing was launched for, both short forms) and WHERE the instance is (another
//! Region's instance, and the account's own running instance, which the create serves).

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    call, element, emulator, error_code, error_message, filters, launch_type_for_image,
};

/// The Region every row but the cross-Region one signs for.
const REGION: &str = "us-west-2";

/// A second Region, for the row that launches an instance there and names it here.
const OTHER_REGION: &str = "eu-west-1";

/// The HTTP status EC2 answers a refusal about the request's own values with.
const REFUSAL_STATUS: u16 = 400;

/// The code for a value that is no instance id at all.
const MALFORMED: &str = "InvalidInstanceID.Malformed";

/// The code for an instance id the account holds no instance for in this Region.
const NOT_FOUND: &str = "InvalidInstanceID.NotFound";

/// The state an instance has to be in to be imaged — "either running or stopped"
/// (`CreateImage`).
const RUNNING: &str = "running";

/// How long the success row waits for the launch the service's own clock brings up. Generous:
/// what is asserted is the CONDITION, never how fast the host reached it.
const CONDITION_DEADLINE: Duration = Duration::from_secs(120);

/// How long that row waits between two reads while polling for it.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// One form field.
fn p(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

/// One call that has to succeed, answering its body.
async fn ec2_ok(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, region, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with {body}"
    );
    body
}

/// One AMI the account's own published catalog holds in `region`, read from the service rather
/// than written here.
async fn published_image(router: &MultiServiceRouter, region: &str, case: &str) -> String {
    let mut params = vec![p("Owner.1", "amazon")];
    params.extend(filters(&[("architecture", &["x86_64"])]));
    let body = ec2_ok(router, region, case, "DescribeImages", &params).await;
    element(&body, "imageId")
        .unwrap_or_else(|| panic!("case {case:?}: the catalog must publish an image: {body}"))
}

/// Launch one instance in `region` and answer it once it is RUNNING — a move the service's own
/// clock makes, which this polls for rather than sleeping through.
async fn running_instance(router: &MultiServiceRouter, region: &str, case: &str) -> String {
    let image_id = published_image(router, region, case).await;
    let mut params = vec![
        p("ImageId", &image_id),
        p("MinCount", "1"),
        p("MaxCount", "1"),
    ];
    params.extend(launch_type_for_image(router, region, case, &image_id).await);
    let body = ec2_ok(router, region, case, "RunInstances", &params).await;
    let instance_id = element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: the launch must report its instance: {body}"));
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let state = super::ec2_query::described_instance_state(router, region, &instance_id).await;
        if state == RUNNING {
            return instance_id;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {instance_id} must reach {RUNNING}, got {state:?}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// What one row expects of `CreateImage` for the instance id it names.
struct Row {
    /// What the row is about.
    case: &'static str,
    /// The `InstanceId` the request carries.
    instance_id: String,
    /// The code the refusal must carry.
    code: &'static str,
    /// The sentence that refusal must carry.
    message: String,
}

/// A row refused as a value that is no instance id at all.
fn malformed(case: &'static str, instance_id: &str) -> Row {
    Row {
        case,
        instance_id: instance_id.to_string(),
        code: MALFORMED,
        message: format!("The instance ID '{instance_id}' is malformed"),
    }
}

/// A row refused as an instance id this account holds no instance for.
fn not_found(case: &'static str, instance_id: &str) -> Row {
    Row {
        case,
        instance_id: instance_id.to_string(),
        code: NOT_FOUND,
        message: format!("The instance ID '{instance_id}' does not exist"),
    }
}

/// RULE: `CreateImage` tells a value that is no instance id from an instance id that names
/// nothing, and answers each with its own code and sentence.
#[tokio::test]
async fn create_image_classifies_the_instance_id_it_cannot_resolve() {
    let (router, _engine) = emulator();

    // An instance of ANOTHER Region: EC2 is reached through a regional endpoint, so naming it
    // here is as absent as an id nothing was launched for.
    let elsewhere = running_instance(&router, OTHER_REGION, "an instance of another Region").await;

    let rows: Vec<Row> = vec![
        // Outside the two published id forms: nothing to look up.
        malformed("a value in no id form at all", "not-an-instance"),
        malformed("another resource kind's prefix", "vol-0123456789abcdef0"),
        malformed("upper-case hexadecimal digits", "i-0123456789ABCDEF0"),
        malformed("digits outside the hexadecimal alphabet", "i-0zzzzzzzzzzzzzzzz"),
        malformed("one digit short of the long form", "i-0123456789abcdef"),
        malformed("one digit past the long form", "i-0123456789abcdef01"),
        malformed("one digit short of the short form", "i-0abc123"),
        malformed("the prefix without its separator", "i0123456789abcdef0"),
        // Inside one of the two forms, naming no instance of this Region: looked up and absent.
        not_found("the all-zero long form", "i-00000000000000000"),
        not_found("a leading digit above zero", "i-1234567890abcdef0"),
        not_found("every digit above zero", "i-fedcba9876543210f"),
        not_found("a long form of the issued shape", "i-0fedcba9876543210"),
        not_found("the short form", "i-0abc1234"),
        not_found("the all-zero short form", "i-00000000"),
        not_found("an instance of another Region", &elsewhere),
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (status, body) = call(
            &router,
            REGION,
            "CreateImage",
            &[
                p("InstanceId", &row.instance_id),
                p("Name", &format!("create-image-id-form-{index}")),
            ],
        )
        .await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case:?}: expected HTTP {REFUSAL_STATUS} for {:?}, got {status} with {body}",
            row.instance_id
        );
        assert_eq!(
            error_code(&body),
            row.code,
            "case {case:?}: expected the code {:?} for {:?}, got {body}",
            row.code,
            row.instance_id
        );
        assert_eq!(
            error_message(&body),
            row.message,
            "case {case:?}: expected the sentence {:?} for {:?}, got {body}",
            row.message,
            row.instance_id
        );
    }

    // The other half of the rule: an instance the account DOES hold in this Region is imaged,
    // so the lookup the rows above reach is the same lookup that serves a real create.
    let case = "the account's own running instance";
    let instance_id = running_instance(&router, REGION, case).await;
    let created = ec2_ok(
        &router,
        REGION,
        case,
        "CreateImage",
        &[
            p("InstanceId", &instance_id),
            p("Name", "create-image-id-form-served"),
        ],
    )
    .await;
    assert!(
        element(&created, "imageId").is_some(),
        "case {case:?}: expected the create to report an imageId, got {created}"
    );
}
