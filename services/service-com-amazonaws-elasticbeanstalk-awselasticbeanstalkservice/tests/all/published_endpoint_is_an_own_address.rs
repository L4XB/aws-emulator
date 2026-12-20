// SPDX-License-Identifier: CC0-1.0

//! WHERE the endpoint an environment publishes leads: every operation of this
//! service that publishes one publishes an address THIS EMULATOR ANSWERS ON.
//!
//! RULE under test: a value an operation publishes for a client to reach a
//! resource later has to lead back to this emulator, so the endpoint an
//! environment publishes is answered HERE — one value per thing published — and a
//! client holding nothing but that value is answered there for the environment
//! that published it.
//! `EnvironmentDescription$CNAME` ("the URL to the CNAME for this environment",
//! target `DNSCname` @length 1..255) is where the traffic for the NAME an
//! environment carries is answered, and `EndpointURL` ("for load-balanced,
//! autoscaling environments, the URL to the LoadBalancer. For single-instance
//! environments, the IP address of the instance") the host of what answers the
//! traffic for the environment ITSELF (`smithy_query(query="operation",
//! operation="DescribeEnvironments")`). A value nothing of this emulator answers
//! for reaches nothing a client does with it.
//!
//! The rows span what the rule generalises over: WHICH operation published the
//! value (the launch's own answer, the owning read, an update and a termination —
//! the rule is about the members, not about one operation), WHICH member it is,
//! whether the launch supplied the CNAME prefix or left it to be generated, what
//! the environment is MADE of (behind the documented default load balancer, or a
//! single instance with none), and the Region it was launched in.
//!
//! What this suite does NOT repeat: the application behind a published address
//! (`published_endpoint_is_dialable.rs`), which environment answers at a name
//! after a swap (`dialled_published_address.rs`, and
//! `published_addresses_name_own_hosts.rs` for the addresses the swap moves) and
//! the NAME a prefix RESERVES (`fully_qualified_cname_form.rs`). What it holds is
//! the one property every published endpoint shares: this emulator answers for it,
//! and every operation that publishes one publishes that same value.
//!
//! The HTTP harness is the one `lifecycle.rs` owns in this same test binary, and
//! the dial is `dialled_published_address.rs`'s.

use crate::harness::{wait_for_status, Answer, Emulator, SOLUTION_STACK};
use crate::lifecycle::{assert_published_address, TEST_REGION};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every environment below is launched under.
const APPLICATION: &str = "own-address-app";

/// What this emulator answers a client at an address it SERVES whose environment
/// runs no application: the status a proxy answers for a request it has no upstream
/// for (`src/service/environment_plane.rs`, `NO_APPLICATION_STATUS`) — an answer
/// FOR that environment, as opposed to the 404 an address serving no environment
/// of this service is given.
const NO_APPLICATION_STATUS: u16 = 502;

/// The configuration-option namespace and option that say whether an environment
/// sits behind a load balancer, from Elastic Beanstalk's published
/// configuration-option reference: "EnvironmentType: Set to SingleInstance to
/// launch one EC2 instance with no load balancer", whose documented default is
/// `LoadBalanced`.
const NAMESPACE_ENVIRONMENT: &str = "aws:elasticbeanstalk:environment";
/// See [`NAMESPACE_ENVIRONMENT`].
const OPTION_ENVIRONMENT_TYPE: &str = "EnvironmentType";

/// One launch whose published endpoints are read and dialled.
struct Row {
    case: &'static str,
    /// The Region the calls are signed for.
    region: &'static str,
    environment_name: &'static str,
    /// The `CNAMEPrefix` the launch supplies, or `None` for a launch that leaves
    /// it to be generated from the environment's own name.
    cname_prefix: Option<&'static str>,
    /// The `EnvironmentType` the launch sets, or `None` to leave the documented
    /// default (`LoadBalanced`) in force.
    environment_type: Option<&'static str>,
}

/// The rows, one per form the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a stated prefix, behind the default load balancer",
            region: TEST_REGION,
            environment_name: "own-address-stated",
            cname_prefix: Some("own-address-stated-site"),
            environment_type: None,
        },
        Row {
            case: "a generated prefix",
            region: TEST_REGION,
            environment_name: "own-address-generated",
            cname_prefix: None,
            environment_type: None,
        },
        Row {
            case: "a single instance with no load balancer, in another Region",
            region: "eu-central-1",
            environment_name: "own-address-single",
            cname_prefix: Some("own-address-single-site"),
            environment_type: Some(eb::state::ENVIRONMENT_TYPE_SINGLE_INSTANCE),
        },
    ]
}

/// The members an environment publishes an endpoint in.
const MEMBERS: &[&str] = &["CNAME", "EndpointURL"];

/// Call `action` signed for `region`, failing the named case unless it answered
/// 200.
async fn ok_in(
    emulator: &Emulator,
    case: &str,
    region: &str,
    action: &str,
    params: &[(&str, &str)],
) -> Answer {
    let answer = emulator.call_in_region(region, action, params).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from {action}, got {} and body {}",
        answer.status, answer.body
    );
    answer
}

/// Launch the row's environment.
async fn launch(emulator: &Emulator, row: &Row) -> Answer {
    let mut params: Vec<(&str, &str)> = vec![
        ("ApplicationName", APPLICATION),
        ("EnvironmentName", row.environment_name),
        ("SolutionStackName", SOLUTION_STACK.as_str()),
    ];
    if let Some(prefix) = row.cname_prefix {
        params.push(("CNAMEPrefix", prefix));
    }
    if let Some(environment_type) = row.environment_type {
        params.push(("OptionSettings.member.1.Namespace", NAMESPACE_ENVIRONMENT));
        params.push(("OptionSettings.member.1.OptionName", OPTION_ENVIRONMENT_TYPE));
        params.push(("OptionSettings.member.1.Value", environment_type));
    }
    ok_in(emulator, row.case, row.region, "CreateEnvironment", &params).await
}

/// The pair the environment `environment_name` publishes, as `DescribeEnvironments`
/// reports it.
async fn published_pair(emulator: &Emulator, case: &str, region: &str, environment_name: &str) -> Vec<String> {
    let described = ok_in(
        emulator,
        case,
        region,
        "DescribeEnvironments",
        &[("EnvironmentNames.member.1", environment_name)],
    )
    .await;
    MEMBERS
        .iter()
        .map(|member| {
            described
                .expect(&format!("Environments/member/{member}"), case)
                .to_string()
        })
        .collect()
}

/// Hold one published value to the rule: the form that member takes, which a
/// client holding nothing else is answered at for the environment that published
/// it ([`Emulator::dialled_published`]).
async fn assert_is_an_own_address(emulator: &Emulator, case: &str, member: &str, value: &str) {
    assert_published_address(case, member, value);
    let (status, body) = emulator.dialled_published(case, member, value, "/").await;
    assert_eq!(
        status, NO_APPLICATION_STATUS,
        "case {case:?}: dialling the published {member} {value:?} must be answered for the \
         environment that published it, got {status} and body {body:?}"
    );
}

/// RULE: every endpoint an environment publishes — whichever member carries it and
/// whichever operation reported it — is answered by this emulator, and a client
/// holding nothing but that value is answered there for that environment.
#[tokio::test]
async fn every_published_endpoint_is_an_address_this_emulator_answers_on() {
    let emulator = Emulator::new();
    ok_in(
        &emulator,
        "setup",
        TEST_REGION,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    // Every value this suite reads, so no two things published by one engine are
    // published under one value: it is what says which of them a request is for.
    let mut addresses: Vec<(String, String)> = Vec::new();

    for row in rows() {
        let case = row.case;
        launch(&emulator, &row).await;
        // "Ready: Environment is available to have an action performed on it" —
        // the CONDITION each read below waits on, never a fixed wait. Another
        // Region's records are read by asking in it.
        wait_for_status_in(&emulator, case, row.region, row.environment_name).await;

        let pair = published_pair(&emulator, case, row.region, row.environment_name).await;
        for (member, value) in MEMBERS.iter().zip(&pair) {
            let case = format!("{case}, the {member} a read reports");
            assert_is_an_own_address(&emulator, &case, member, value).await;
            addresses.push((case, value.clone()));
        }
        assert_ne!(
            pair.first(),
            pair.last(),
            "case {case:?}: the name the environment carries and the environment itself are \
             answered at two addresses"
        );

        // The OTHER operations that report an `EnvironmentDescription` report the
        // same pair: the rule is about the members, not about one operation. An
        // update has to finish before the environment can be terminated, so
        // "Ready" is waited for between them.
        for (action, extra) in [
            ("UpdateEnvironment", Some(("Description", "updated"))),
            ("TerminateEnvironment", None),
        ] {
            wait_for_status_in(&emulator, case, row.region, row.environment_name).await;
            let mut params: Vec<(&str, &str)> =
                vec![("EnvironmentName", row.environment_name)];
            if let Some((name, value)) = extra {
                params.push((name, value));
            }
            let answered = ok_in(&emulator, case, row.region, action, &params).await;
            for (member, value) in MEMBERS.iter().zip(&pair) {
                assert_eq!(
                    answered.value(member),
                    Some(value.as_str()),
                    "case {case:?}: {action} must report the address the environment publishes \
                     for its {member}, got body {}",
                    answered.body
                );
            }
        }
    }

    for (at, (case, address)) in addresses.iter().enumerate() {
        assert!(
            addresses
                .iter()
                .enumerate()
                .all(|(other, (_, beside))| other == at || beside != address),
            "case {case:?}: every published address names one thing, got {address} twice among \
             {addresses:?}"
        );
    }
}

/// [`wait_for_status`] for an environment of `region`: the shared poll signs for
/// this suite's own Region, so another Region's record is polled for here on the
/// same CONDITION.
///
/// `pub(crate)` for the sibling suite in this same binary that launches in another
/// Region too (`published_endpoint_is_a_dns_host.rs`), so one poll serves both.
pub(crate) async fn wait_for_status_in(
    emulator: &Emulator,
    case: &str,
    region: &str,
    environment_name: &str,
) {
    if region == TEST_REGION {
        wait_for_status(emulator, case, environment_name, eb::state::STATUS_READY).await;
        return;
    }
    let deadline = std::time::Instant::now() + crate::lifecycle::STATUS_DEADLINE;
    loop {
        let described = emulator
            .call_in_region(
                region,
                "DescribeEnvironments",
                &[("EnvironmentNames.member.1", environment_name)],
            )
            .await;
        if described.value("Environments/member/Status") == Some(eb::state::STATUS_READY) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: environment {environment_name:?} never became ready, got body {}",
            described.body
        );
        tokio::time::sleep(crate::lifecycle::POLL_INTERVAL).await;
    }
}
