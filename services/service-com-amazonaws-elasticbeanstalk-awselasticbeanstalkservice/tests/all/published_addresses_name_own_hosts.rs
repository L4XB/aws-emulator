// SPDX-License-Identifier: CC0-1.0

//! WHOSE HOST the values an environment publishes name, over the service's
//! awsQuery HTTP surface.
//!
//! RULE under test: every value an operation of this service publishes for a
//! client to REACH an environment is one THIS EMULATOR ANSWERS FOR, and the name
//! an environment CARRIES — which this emulator answers on a socket of its own —
//! is published as that socket's `host:port` and never as a host in a zone Amazon
//! Web Services serves. `EnvironmentDescription$CNAME` is "the URL to the
//! CNAME for this environment" and `EndpointURL` is "for load-balanced,
//! autoscaling environments, the URL to the LoadBalancer. For single-instance
//! environments, the IP address of the instance" (`smithy_query(query="operation",
//! operation="DescribeEnvironments")`): each is a value a client reads and then
//! DIALS. A NAME this service assigns that resolves nowhere near this process, or
//! worse at genuine infrastructure, reaches no environment at all even though the
//! control-plane read succeeded — while the `EndpointURL` names WHAT ANSWERS the
//! environment's traffic, the load balancer in front of it under Elastic Load
//! Balancing's own label or the instance running it, which this emulator answers
//! for a client that resolved it here.
//!
//! The rows span what the rule generalises over: WHICH member published the value
//! and so what it is about (the name the environment carries, and what answers the
//! environment's own traffic), whether the launch STATED the CNAME prefix or left
//! it to be generated, the Region (the same prefix in two Regions is two names),
//! and what the environment is MADE of — behind the documented default load
//! balancer, or a single instance with no load balancer, which is what decides
//! which of the `EndpointURL`'s two documented forms is published.
//!
//! The second test holds the rule where the two members part company: a
//! `SwapEnvironmentCNAMEs` moves the NAMES, so the address published for the name
//! moves with it while the address of what answers behind each environment stays
//! where it is — and this emulator answers each moved address for the environment
//! carrying that name now.
//!
//! What this suite does NOT repeat: the form of each member and the prefix the
//! published value belongs to (`published_address_hosts.rs`,
//! `published_host_identities.rs`), the NAME a prefix reserves
//! (`fully_qualified_cname_form.rs`), and the dial of a published address with an
//! application behind it (`published_endpoint_is_dialable.rs`). What it adds is the
//! one property every published value must have: this emulator answers for it.
//!
//! The HTTP harness is the one `all/lifecycle.rs` owns in this same test binary.

use crate::harness::{wait_for_status, Answer, Emulator, SOLUTION_STACK};
use crate::lifecycle::TEST_REGION;

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every environment below is launched under.
const APPLICATION: &str = "own-host-app";

/// The DNS suffixes the NAME an environment carries may NOT sit under: the zones
/// Amazon Web Services publishes its own endpoints in
/// (`service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES`, the
/// workspace's one list of them) and the zone Elastic Beanstalk gives a CNAME
/// prefix its fully qualified name in, which is as much Amazon Web Services's as
/// the others. Spelled out here so the suite holds the service to a list rather
/// than to whatever the crate composes.
const FOREIGN_ZONES: &[&str] = &[
    ".amazonaws.com",
    ".amazonaws.com.cn",
    ".api.aws",
    ".on.aws",
    ".elasticbeanstalk.com",
    ".elb.amazonaws.com",
];

/// The configuration-option namespace and option that say whether an environment
/// sits behind a load balancer, from Elastic Beanstalk's published
/// configuration-option reference: "EnvironmentType: Set to SingleInstance to
/// launch one EC2 instance with no load balancer", whose documented default is
/// `LoadBalanced`.
const NAMESPACE_ENVIRONMENT: &str = "aws:elasticbeanstalk:environment";
/// See [`NAMESPACE_ENVIRONMENT`].
const OPTION_ENVIRONMENT_TYPE: &str = "EnvironmentType";

/// What this emulator answers a request it SERVES for an environment that runs no
/// application: the status a proxy answers for a request it has no upstream for
/// (`src/service/environment_plane.rs`, `NO_APPLICATION_STATUS`) — an answer FOR
/// that environment, as opposed to the 404 a host no environment of this store
/// answers at is given.
const NO_APPLICATION_STATUS: u16 = 502;

/// One launch, and what the values it publishes must then be.
struct Row {
    case: &'static str,
    /// The Region the launch is signed for.
    region: &'static str,
    environment_name: &'static str,
    /// The `CNAMEPrefix` the launch supplies, or `None` for a launch that leaves
    /// it to be generated ("if not specified, the CNAME is generated automatically
    /// by appending a random alphanumeric string to the environment name").
    cname_prefix: Option<&'static str>,
    /// The `aws:elasticbeanstalk:environment` / `EnvironmentType` the launch sets,
    /// or `None` to leave the documented default (`LoadBalanced`) in force.
    environment_type: Option<&'static str>,
}

/// The rows.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a supplied prefix, behind the default load balancer",
            region: TEST_REGION,
            environment_name: "own-host-balanced",
            cname_prefix: Some("own-host-balanced-site"),
            environment_type: None,
        },
        Row {
            case: "a single instance with no load balancer in front of it",
            region: TEST_REGION,
            environment_name: "own-host-single",
            cname_prefix: Some("own-host-single-site"),
            environment_type: Some(eb::state::ENVIRONMENT_TYPE_SINGLE_INSTANCE),
        },
        Row {
            case: "a prefix the launch leaves to be generated",
            region: TEST_REGION,
            environment_name: "own-host-generated",
            cname_prefix: None,
            environment_type: None,
        },
        Row {
            case: "another Region",
            region: "eu-central-1",
            environment_name: "own-host-elsewhere",
            cname_prefix: Some("own-host-elsewhere-site"),
            environment_type: None,
        },
    ]
}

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

/// Launch the environment `row` describes.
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

/// One member of the environment `environment_name`, as `DescribeEnvironments`
/// reports it in `region`.
async fn described(
    emulator: &Emulator,
    case: &str,
    region: &str,
    environment_name: &str,
    member: &str,
) -> String {
    ok_in(
        emulator,
        case,
        region,
        "DescribeEnvironments",
        &[("EnvironmentNames.member.1", environment_name)],
    )
    .await
    .expect(&format!("Environments/member/{member}"), case)
    .to_string()
}

/// Hold one published value to the form THAT member takes — the `host:port` of a
/// socket of the machine this emulator runs on for the name an environment
/// carries, under none of [`FOREIGN_ZONES`], and the bare host of what answers the
/// environment's traffic for its own endpoint.
fn assert_names_an_own_host(case: &str, member: &str, value: &str) {
    // The shared reading of each member's form.
    crate::lifecycle::assert_published_address(case, member, value);
    if member.ends_with(crate::lifecycle::ENDPOINT_MEMBER) {
        // The `EndpointURL` names WHAT ANSWERS the environment's own traffic: the
        // load balancer in front of it, which Elastic Load Balancing names under
        // its own label, or the instance running its application. Which zone that
        // host sits in is Amazon Web Services's to decide and not this emulator's,
        // and the dial below is what holds this emulator to answering for it, so
        // the zones are not this member's test.
        return;
    }
    let folded = value.to_ascii_lowercase();
    for zone in FOREIGN_ZONES {
        assert!(
            !folded.contains(zone),
            "case {case:?}: the published {member} names a host in {zone:?}, which Amazon Web \
             Services serves and nothing here is reached at, got {value:?}"
        );
    }
}

/// RULE: every value a settled environment publishes is one this emulator answers
/// for, and a client that dials it with nothing else is served that environment.
#[tokio::test]
async fn every_published_value_names_a_host_this_emulator_answers_on() {
    let emulator = Emulator::new();
    ok_in(
        &emulator,
        "setup",
        TEST_REGION,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    for row in rows() {
        let case = row.case;
        launch(&emulator, &row).await;
        // "Ready: Environment is available to have an action performed on it" —
        // the CONDITION this suite waits on, never a fixed time.
        if row.region == TEST_REGION {
            wait_for_status(&emulator, case, row.environment_name, eb::state::STATUS_READY).await;
        } else {
            wait_for_status_in(&emulator, case, row.region, row.environment_name).await;
        }

        let cname = described(&emulator, case, row.region, row.environment_name, "CNAME").await;
        let endpoint =
            described(&emulator, case, row.region, row.environment_name, "EndpointURL").await;
        for (member, value) in [("CNAME", &cname), ("EndpointURL", &endpoint)] {
            assert_names_an_own_host(case, member, value);
            // And this emulator really answers there, for the environment that
            // published it: the environment runs no application here, so what the
            // plane renders for an address with nothing behind it is the answer —
            // an answer FOR this environment rather than the one a host no
            // environment of this store answers at is given.
            let (status, body) = emulator.dialled_published(case, member, value, "/").await;
            assert_eq!(
                status, NO_APPLICATION_STATUS,
                "case {case:?}: dialling the published {member} {value:?} must be \
                 answered for the environment that published it, got {status} and body {body:?}"
            );
        }
        // The two are different values: one is the address the NAME is answered at
        // and the other the address of what answers behind the environment itself.
        assert_ne!(
            cname, endpoint,
            "case {case:?}: the address the name is answered at and the address of what answers \
             behind the environment are two values"
        );
    }
}

/// Look again until the environment `environment_name` reports `Ready` in
/// `region`, which the shared poll asks about in this suite's own Region only.
async fn wait_for_status_in(emulator: &Emulator, case: &str, region: &str, environment_name: &str) {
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
            "case {case:?}: {environment_name} never reached {} in {region}, last body {}",
            eb::state::STATUS_READY,
            described.body
        );
        tokio::time::sleep(crate::lifecycle::POLL_INTERVAL).await;
    }
}

/// RULE where the members part company: a `SwapEnvironmentCNAMEs` moves the NAMES,
/// so the address published for the name moves to the other environment while each
/// environment's own address stays where it is — and both addresses are still hosts
/// this emulator answers on.
#[tokio::test]
async fn a_swap_moves_the_published_name_address_and_leaves_the_own_address() {
    let case = "a swap of two settled environments";
    let emulator = Emulator::new();
    ok_in(
        &emulator,
        case,
        TEST_REGION,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    let blue = Row {
        case,
        region: TEST_REGION,
        environment_name: "own-host-blue",
        cname_prefix: Some("own-host-blue-site"),
        environment_type: Some(eb::state::ENVIRONMENT_TYPE_SINGLE_INSTANCE),
    };
    let green = Row {
        case,
        region: TEST_REGION,
        environment_name: "own-host-green",
        cname_prefix: Some("own-host-green-site"),
        environment_type: Some(eb::state::ENVIRONMENT_TYPE_SINGLE_INSTANCE),
    };
    for row in [&blue, &green] {
        launch(&emulator, row).await;
        wait_for_status(&emulator, case, row.environment_name, eb::state::STATUS_READY).await;
    }

    let blue_cname = described(&emulator, case, TEST_REGION, blue.environment_name, "CNAME").await;
    let green_cname = described(&emulator, case, TEST_REGION, green.environment_name, "CNAME").await;
    let blue_endpoint = described(
        &emulator,
        case,
        TEST_REGION,
        blue.environment_name,
        "EndpointURL",
    )
    .await;
    let green_endpoint = described(
        &emulator,
        case,
        TEST_REGION,
        green.environment_name,
        "EndpointURL",
    )
    .await;
    for (member, value) in [
        ("blue CNAME", &blue_cname),
        ("green CNAME", &green_cname),
        ("blue EndpointURL", &blue_endpoint),
        ("green EndpointURL", &green_endpoint),
    ] {
        assert_names_an_own_host(case, member, value);
    }

    ok_in(
        &emulator,
        case,
        TEST_REGION,
        "SwapEnvironmentCNAMEs",
        &[
            ("SourceEnvironmentName", blue.environment_name),
            ("DestinationEnvironmentName", green.environment_name),
        ],
    )
    .await;

    // The NAMES traded places, so each environment now publishes the address the
    // name it took is answered at …
    assert_eq!(
        described(&emulator, case, TEST_REGION, blue.environment_name, "CNAME").await,
        green_cname,
        "case {case:?}: the source must publish the address the name it took is answered at"
    );
    assert_eq!(
        described(&emulator, case, TEST_REGION, green.environment_name, "CNAME").await,
        blue_cname,
        "case {case:?}: the destination must publish the address the name it took is answered at"
    );
    // … while what answers behind each environment stayed where it is.
    assert_eq!(
        described(
            &emulator,
            case,
            TEST_REGION,
            blue.environment_name,
            "EndpointURL"
        )
        .await,
        blue_endpoint,
        "case {case:?}: a swap moves no environment, so its own address is unchanged"
    );
    assert_eq!(
        described(
            &emulator,
            case,
            TEST_REGION,
            green.environment_name,
            "EndpointURL"
        )
        .await,
        green_endpoint,
        "case {case:?}: a swap moves no environment, so its own address is unchanged"
    );
    // And this emulator still answers at every one of the four addresses: the two
    // names, now carried by the other environment, and the two own addresses.
    for (member, value) in [
        ("blue CNAME", &blue_cname),
        ("green CNAME", &green_cname),
        ("blue EndpointURL", &blue_endpoint),
        ("green EndpointURL", &green_endpoint),
    ] {
        let (status, body) = emulator.dialled_published(case, member, value, "/").await;
        assert_eq!(
            status, NO_APPLICATION_STATUS,
            "case {case:?}: dialling the {member} {value:?} must still be answered for \
             the environment it belongs to, got {status} and body {body:?}"
        );
    }
}
