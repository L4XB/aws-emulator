// SPDX-License-Identifier: CC0-1.0

//! The addresses a COMPOSED environment publishes.
//!
//! RULE: every `EnvironmentDescription` this service answers publishes its
//! `CNAME` ("the URL to the CNAME for this environment") and its `EndpointURL`
//! ("the URL to the LoadBalancer", "the IP address of the instance") as addresses
//! THIS EMULATOR ANSWERS AT — its own `host:port` for the environment plane, then
//! the plane path saying what the traffic is for — whichever operation answers the
//! description, so the two values a composition hands back are the two values a
//! later `DescribeEnvironments` reports for the same environment.
//!
//! `published_address_hosts.rs` holds that rule over `CreateEnvironment`, the
//! launch this service performs, and `published_environment_name.rs` holds the
//! published `CNAME` to its form over the prefixes a launch may carry. What this
//! suite adds is the operation that answers a description for each of the THREE
//! states a composition can report an environment in: one it LAUNCHED, one it
//! reported mid-launch without acting on it, and one it UPDATED once that launch
//! had settled. The rows span what the rule generalises over beside that: a
//! manifest that declares the prefix its environment is published under and one
//! that declares none, leaving the launch to derive its own.
//!
//! The manifest writer, the version upload, the application fixture and the
//! composition call are the ones the `composed_environments` suite owns; the
//! harness (the router, the form encoder, the XML reader and the polls) is
//! `lifecycle`'s, and the assertions on each published value's form are its
//! `assert_published_cname` and `assert_published_address`.

use crate::composed_environments::{compose, given_application, given_version, manifest};
use crate::harness::{wait_for_status, Answer, Emulator, SOLUTION_STACK};
use crate::lifecycle::{assert_published_address, assert_published_cname, TEST_REGION};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// One component of the composed group: the version label whose source bundle
/// carries its manifest, the environment that manifest names, and the prefix the
/// manifest declares it is published under.
struct Row {
    case: &'static str,
    version_label: &'static str,
    environment_name: &'static str,
    /// The prefix the manifest declares in `CName`, or `None` for a manifest that
    /// declares none — the launch then derives its own prefix, and the published
    /// value is held to being an address of this emulator rather than to naming a
    /// prefix the row wrote.
    cname_prefix: Option<&'static str>,
}

/// The rows.
const ROWS: &[Row] = &[
    Row {
        case: "a manifest that declares the prefix it is published under",
        version_label: "v-cpa-declared",
        environment_name: "cpa-declared",
        cname_prefix: Some("cpa-declared-live"),
    },
    Row {
        case: "a manifest that declares no prefix",
        version_label: "v-cpa-generated",
        environment_name: "cpa-generated",
        cname_prefix: None,
    },
];

/// The manifest the row's version carries: the shared writer's, with the `CName`
/// the row declares — a member of Elastic Beanstalk's environment-manifest
/// reference, written as a top-level mapping key like `EnvironmentName` beside it.
fn manifest_of(row: &Row) -> Vec<u8> {
    let mut text = manifest(
        row.environment_name,
        Some(SOLUTION_STACK.as_str()),
        None,
        &[],
        &[],
    );
    if let Some(cname_prefix) = row.cname_prefix {
        text.extend_from_slice(format!("CName: {cname_prefix}\n").as_bytes());
    }
    text
}

/// The two published values of the environment `row` names, out of an answer that
/// carries a list of descriptions.
fn published(answer: &Answer, case: &str, row: &Row) -> (String, String) {
    let described = answer
        .elements_at("Environments/member")
        .into_iter()
        .find(|environment| environment.value("EnvironmentName") == Some(row.environment_name))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a description of {:?}, got body {}",
                row.environment_name, answer.body
            )
        });
    (
        described.expect("CNAME", case).to_string(),
        described.expect("EndpointURL", case).to_string(),
    )
}

/// Hold one description's two published values to the rule: each is an address
/// this emulator answers at, the `CNAME` names the prefix the row's manifest
/// declared where it declared one, and the two are different values — the address
/// of the NAME the environment holds, and the address of the environment itself.
fn holds_the_rule(case: &str, row: &Row, cname: &str, endpoint_url: &str) {
    match row.cname_prefix {
        Some(prefix) => assert_published_cname(case, cname, TEST_REGION, prefix),
        None => assert_published_address(case, "CNAME", cname),
    }
    assert_published_address(case, "EndpointURL", endpoint_url);
    assert_ne!(
        cname, endpoint_url,
        "case {case:?}: the EndpointURL addresses the environment itself, not the name it holds"
    );
}

/// The values `DescribeEnvironments` reports for the row's environment, read back
/// from the stored record.
async fn described(emulator: &Emulator, case: &str, row: &Row) -> (String, String) {
    let answer = emulator
        .call(
            "DescribeEnvironments",
            &[("EnvironmentNames.member.1", row.environment_name)],
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from DescribeEnvironments, got {} and body {}",
        answer.status, answer.body
    );
    published(&answer, case, row)
}

/// Compose the group the rows describe, and answer what the call reported.
async fn composed(emulator: &Emulator, case: &str) -> Answer {
    let labels: Vec<&str> = ROWS.iter().map(|row| row.version_label).collect();
    let answer = compose(emulator, None, &labels).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from ComposeEnvironments, got {} and body {}",
        answer.status, answer.body
    );
    answer
}

/// The fixture every test here composes from: the application and one processed
/// version per row, each carrying that row's manifest.
async fn given_group(emulator: &Emulator, case: &str) {
    given_application(emulator, case).await;
    for row in ROWS {
        given_version(
            emulator,
            case,
            row.version_label,
            &[("env.yaml", &manifest_of(row))],
        )
        .await;
    }
}

/// RULE: the description a composition answers for an environment it LAUNCHED
/// publishes the addresses this emulator answers that environment at — the same
/// two values the stored record is read back as.
#[tokio::test]
async fn a_composed_launch_publishes_addresses_this_emulator_answers() {
    let case = "the launch a composition performs";
    let emulator = Emulator::with_object_storage();
    given_group(&emulator, case).await;

    let answer = composed(&emulator, case).await;
    for row in ROWS {
        let (cname, endpoint_url) = published(&answer, row.case, row);
        holds_the_rule(row.case, row, &cname, &endpoint_url);
        assert_eq!(
            described(&emulator, row.case, row).await,
            (cname, endpoint_url),
            "case {:?}: the composition publishes the values the stored environment reads back as",
            row.case
        );
    }
}

/// RULE: the rule holds for a description a composition answers for an
/// environment it did NOT launch either — one whose launch the clock still owes,
/// reported exactly as it stands, and one already settled that the composition
/// UPDATES.
#[tokio::test]
async fn composing_again_publishes_the_same_addresses() {
    let case = "a composition over the group it already composed";
    let emulator = Emulator::with_object_storage();
    given_group(&emulator, case).await;

    let launched = composed(&emulator, case).await;
    // Composed again straight away: the launch above is still owed, so each
    // environment takes nothing and is reported as it stands.
    let in_flight = composed(&emulator, case).await;
    for row in ROWS {
        wait_for_status(
            &emulator,
            row.case,
            row.environment_name,
            eb::state::STATUS_READY,
        )
        .await;
    }
    // And once every launch has settled, the composition UPDATES each
    // environment: the version its label names and the configuration its
    // manifest declares, over the environment that already answers at those
    // addresses.
    let updated = composed(&emulator, case).await;

    for row in ROWS {
        let published_at_launch = published(&launched, row.case, row);
        for (path, answer) in [
            ("reported mid-launch", &in_flight),
            ("updated", &updated),
        ] {
            let case = format!("{}, {path}", row.case);
            let (cname, endpoint_url) = published(answer, &case, row);
            holds_the_rule(&case, row, &cname, &endpoint_url);
            assert_eq!(
                (cname, endpoint_url),
                published_at_launch.clone(),
                "case {case:?}: a later composition publishes the addresses the environment \
                 already answers at"
            );
        }
        assert_eq!(
            described(&emulator, row.case, row).await,
            published_at_launch,
            "case {:?}: the stored environment reads back as those same addresses",
            row.case
        );
    }
}
