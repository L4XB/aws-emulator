// SPDX-License-Identifier: CC0-1.0

//! WHAT KIND OF VALUE an environment publishes for a client to reach it, over the
//! service's awsQuery HTTP surface.
//!
//! The rule under test: every member an operation of this service publishes an
//! environment's reachable identity in carries a value THIS EMULATOR ANSWERS FOR,
//! naming what that member is about.
//! `EnvironmentDescription$CNAME` ("the URL to the
//! CNAME for this environment", target `DNSCname` @length 1..255, from
//! `smithy_query(query="operation", operation="DescribeEnvironments")`) is where
//! the traffic for the NAME the environment carries for its CNAME prefix is
//! answered; `EndpointURL` ("for load-balanced, autoscaling
//! environments, the URL to the LoadBalancer. For single-instance environments, the
//! IP address of the instance") is the HOST of what answers the traffic for the
//! environment ITSELF — the value no swap of the names moves.
//!
//! The `CNAME` is the `host:port` of a socket of this emulator's own and the
//! `EndpointURL` a bare host, and neither carries a scheme or a path: a client
//! reads the value and reaches the environment by it as it stands. The
//! plane also serves a request stating the bare NAME a prefix forms, for a client
//! that pointed one here itself — which is why this suite asserts the published
//! value's form AND that the emulator answers for the environment that published
//! it.
//!
//! The rows span what the rule generalises over: whether the launch supplies the
//! CNAME prefix or leaves it to be generated, the prefix's length at both ends of
//! the `DNSCnamePrefix` `@length(4, 63)` bound, its case (DNS compares labels
//! case-insensitively), the Region (the same prefix in two Regions is two names),
//! and what the environment is made of — behind a load balancer, as a single
//! instance, or as a worker environment, which the published pair does not depend
//! on. The last test holds the rule across the OTHER operations that report an
//! `EnvironmentDescription`, since the rule is about the members and not about one
//! operation.
//!
//! The HTTP harness (the router, the form encoder and the XML element reader) is
//! the one `lifecycle.rs` owns in this same test binary. The NAME a prefix reserves
//! is `fully_qualified_cname_form.rs`'s subject, and the prefix behind a published
//! address `published_environment_name.rs`'s; what this suite adds is the
//! pair of FORMS and what each of them addresses.

use crate::harness::{wait_for_status, Answer, Emulator, SOLUTION_STACK};
use crate::lifecycle::{
    assert_published_address, assert_published_cname, CNAME_ZONE, TEST_REGION,
};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every environment below is launched under.
const APPLICATION: &str = "published-host-app";

/// The modelled length bounds of `DNSCname`, the shape `EnvironmentDescription$
/// CNAME` targets, from `smithy_query(query="operation",
/// operation="DescribeEnvironments")` -> `{CNAME: DNSCname @length 1..255}`.
const DNS_CNAME_LENGTH: std::ops::RangeInclusive<usize> = 1..=255;

/// The published bounds of `DNSCnamePrefix`, the shape `CNAMEPrefix` targets,
/// which the prefix a client reads back out of a published value has to be within
/// for it to feed that prefix back.
const PREFIX_LENGTH: std::ops::RangeInclusive<usize> = 4..=63;

/// The published maximum of `DNSCnamePrefix` as a prefix of that length — the row
/// that holds the published pair at the far end of the bound.
const LONGEST_PREFIX: &str = "q-prefix-at-the-published-maximum-length-of-a-cname-prefix-abcd";

/// The configuration-option namespace and option that say whether an environment
/// sits behind a load balancer, from Elastic Beanstalk's published
/// configuration-option reference: "EnvironmentType: Set to SingleInstance to
/// launch one EC2 instance with no load balancer", whose documented default is
/// `LoadBalanced`.
const NAMESPACE_ENVIRONMENT: &str = "aws:elasticbeanstalk:environment";
/// See [`NAMESPACE_ENVIRONMENT`].
const OPTION_ENVIRONMENT_TYPE: &str = "EnvironmentType";

/// What this emulator answers a request it serves for an environment that runs no
/// application: the status a proxy answers for a request it has no upstream for
/// (`src/service/environment_plane.rs`, `NO_APPLICATION_STATUS`) — an answer FOR
/// that environment, as opposed to the 404 a host no environment of this store
/// holds is answered with.
const NO_APPLICATION_STATUS: u16 = 502;

/// And the status a host no environment of this store answers at is given (same
/// module, `NOT_SERVED_STATUS`).
const NOT_SERVED_STATUS: u16 = 404;

/// One launch, and what the pair it publishes must then be.
struct HostRow {
    case: &'static str,
    /// The Region the launch is signed for, which is a label of the name.
    region: &'static str,
    environment_name: &'static str,
    /// The `CNAMEPrefix` the launch supplies, or `None` for a launch that leaves it
    /// to be generated ("if not specified, the CNAME is generated automatically by
    /// appending a random alphanumeric string to the environment name").
    cname_prefix: Option<&'static str>,
    /// The `aws:elasticbeanstalk:environment` / `EnvironmentType` the launch sets,
    /// or `None` to leave the documented default (`LoadBalanced`) in force.
    environment_type: Option<&'static str>,
    /// The `Tier` the launch asks for, as a request sends it — a worker
    /// environment takes its work from a queue and has no load balancer either.
    tier: &'static [(&'static str, &'static str)],
}

/// The rows, one per form the rule generalises over.
fn rows() -> Vec<HostRow> {
    vec![
        HostRow {
            case: "a supplied prefix, behind the default load balancer",
            region: TEST_REGION,
            environment_name: "host-supplied",
            cname_prefix: Some("host-supplied-site"),
            environment_type: None,
            tier: &[],
        },
        HostRow {
            case: "a generated prefix",
            region: TEST_REGION,
            environment_name: "host-generated",
            cname_prefix: None,
            environment_type: None,
            tier: &[],
        },
        HostRow {
            case: "a prefix at the length trait's minimum",
            region: TEST_REGION,
            environment_name: "host-shortest",
            cname_prefix: Some("abcd"),
            environment_type: None,
            tier: &[],
        },
        HostRow {
            // The other end of the `DNSCnamePrefix` `@length(4, 63)` bound: the
            // published value still carries the whole prefix, and the `CNAME` is
            // still within the `DNSCname` length the member targets.
            case: "a prefix at the length trait's maximum",
            region: TEST_REGION,
            environment_name: "host-longest",
            cname_prefix: Some(LONGEST_PREFIX),
            environment_type: None,
            tier: &[],
        },
        HostRow {
            // DNS compares labels case-insensitively, so the prefix a client reads
            // back out of the published value is the folded one.
            case: "a prefix in mixed case",
            region: TEST_REGION,
            environment_name: "host-mixed",
            cname_prefix: Some("Host-MIXED-Case"),
            environment_type: None,
            tier: &[],
        },
        HostRow {
            // The same prefix in two Regions is two names, so the Region label is
            // what tells them apart.
            case: "another Region",
            region: "eu-central-1",
            environment_name: "host-elsewhere",
            cname_prefix: Some("host-supplied-site"),
            environment_type: None,
            tier: &[],
        },
        HostRow {
            case: "a single-instance environment",
            region: TEST_REGION,
            environment_name: "host-single",
            cname_prefix: Some("host-single-site"),
            environment_type: Some(eb::state::ENVIRONMENT_TYPE_SINGLE_INSTANCE),
            tier: &[],
        },
        HostRow {
            case: "a worker environment",
            region: TEST_REGION,
            environment_name: "host-worker",
            cname_prefix: Some("host-worker-site"),
            environment_type: None,
            tier: &[("Tier.Name", "Worker"), ("Tier.Type", "SQS/HTTP")],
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

/// Launch the environment `row` describes and answer the launching call's own
/// answer.
async fn launch(emulator: &Emulator, row: &HostRow) -> Answer {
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
    for (name, value) in row.tier {
        params.push((name, value));
    }
    ok_in(emulator, row.case, row.region, "CreateEnvironment", &params).await
}

/// The name of the load balancer the environment `environment_name` holds, read
/// back through `DescribeEnvironmentResources` — the inventory the environment is
/// MADE of, which is what decides which form its `EndpointURL` takes. `None` for
/// an environment with no load balancer in front of it.
///
/// `pub(crate)` for the sibling suite in this same binary that asks the same
/// question of the same inventory (`published_pair_across_mutations.rs`), so one
/// reading of it serves both.
pub(crate) async fn load_balancer_of(
    emulator: &Emulator,
    case: &str,
    region: &str,
    environment_name: &str,
) -> Option<String> {
    ok_in(
        emulator,
        case,
        region,
        "DescribeEnvironmentResources",
        &[("EnvironmentName", environment_name)],
    )
    .await
    .value("EnvironmentResources/LoadBalancers/member/Name")
    .map(str::to_string)
}

/// Hold the published `EndpointURL` `endpoint` to the form it is published in:
/// the bare HOST of what answers the environment's OWN traffic
/// ([`assert_published_address`]) — beside the `CNAME`, the address this emulator
/// answers the name it carries at.
///
/// Which is why no `SwapEnvironmentCNAMEs` moves it: the names trade places and
/// what answers behind each stays where it is. WHAT is behind it — the load
/// balancer in front of the environment, or the instance running its application
/// where it has none — is the inventory the environment's own read reports, which
/// is asserted beside this.
///
/// `pub(crate)` for the sibling suite in this same binary that holds the same
/// member to the same rule (`published_pair_across_mutations.rs`), so one statement
/// of it serves both.
pub(crate) fn assert_endpoint_form(case: &str, endpoint: &str) {
    assert_published_address(case, "EndpointURL", endpoint);
}

/// What a request STATING the host `host` is answered: a client that resolved that
/// host to this emulator itself, carrying no credential of any kind and nothing but
/// the host to say which environment the request is for.
async fn answered_at(emulator: &Emulator, host: &str) -> Answer {
    emulator.get_url(&format!("http://{host}/")).await
}

/// One member of the environment `environment_name`, as `DescribeEnvironments`
/// reports it.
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

/// RULE: the pair an environment publishes is the NAME its prefix holds and the
/// host of what ANSWERS behind it, and this emulator answers a request stating
/// either one for that environment.
#[tokio::test]
async fn an_environment_publishes_two_own_addresses() {
    assert_eq!(
        LONGEST_PREFIX.chars().count(),
        *PREFIX_LENGTH.end(),
        "the longest row must sit exactly at the published maximum of a CNAME prefix"
    );
    let emulator = Emulator::new();
    ok_in(
        &emulator,
        "setup",
        TEST_REGION,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    // The sub-domain each reserved name carries is
    // `fully_qualified_cname_form.rs`'s subject; what is collected here is the
    // environment ids, since each environment's own address is keyed by one.

    for row in rows() {
        let case = row.case;
        let launched = launch(&emulator, &row).await;
        launched.expect("EnvironmentId", case);
        // The launch resolves the name it takes and provisions what answers behind
        // it: a launch that STATED its prefix publishes that name from this call
        // onwards, while the `EndpointURL` is reported once the environment is past
        // its initial deployment.
        assert_eq!(
            launched.value("CNAME").is_some(),
            row.cname_prefix.is_some(),
            "case {case:?}: a launch that stated its prefix publishes the name it took and one \
             that stated none publishes nothing yet, got {:?} in body {}",
            launched.value("CNAME"),
            launched.body
        );
        assert!(
            launched.value("EndpointURL").is_none(),
            "case {case:?}: a launching environment publishes no EndpointURL, got {:?} in body {}",
            launched.value("EndpointURL"),
            launched.body
        );
        // "Ready: Environment is available to have an action performed on it" —
        // waited for as the CONDITION the environment reaches, never as a fixed
        // time.
        wait_for_status(&emulator, case, row.environment_name, eb::state::STATUS_READY).await;

        let cname = described(&emulator, case, row.region, row.environment_name, "CNAME").await;
        let endpoint =
            described(&emulator, case, row.region, row.environment_name, "EndpointURL").await;

        // The CNAME: the address this emulator answers the name this prefix holds
        // at, within the member's modelled length, and never the environment's own
        // address.
        let prefix = row
            .cname_prefix
            .map(str::to_string)
            .unwrap_or_else(|| row.environment_name.to_string());
        let label = service_common::data_plane_addressing::dns_label(&prefix);
        assert_published_cname(case, &cname);
        assert!(
            DNS_CNAME_LENGTH.contains(&cname.len()),
            "case {case:?}: expected a CNAME within the modelled {DNS_CNAME_LENGTH:?}, got {} in \
             {cname:?}",
            cname.len()
        );
        // The address the NAME is answered at belongs to the NAME and not to this
        // environment, so the environment's own address is a different value: a
        // swap moves the first and leaves the second where it is.
        assert_ne!(
            cname, endpoint,
            "case {case:?}: the EndpointURL names what answers behind the name, not the name it \
             holds"
        );

        // The EndpointURL: what answers behind that name, which follows what the
        // environment is MADE of.
        let load_balancer = load_balancer_of(&emulator, case, row.region, row.environment_name).await;
        assert_eq!(
            load_balancer.is_none(),
            row.environment_type == Some(eb::state::ENVIRONMENT_TYPE_SINGLE_INSTANCE)
                || row.tier.contains(&("Tier.Name", "Worker")),
            "case {case:?}: only an environment with no load balancer in front of it has none, \
             got {load_balancer:?}"
        );
        assert_endpoint_form(case, &endpoint);

        // The documented route back to the prefix: the prefix this environment
        // reserves, which `CheckDNSAvailability` accepts and reports as taken.
        let recovered = label.as_str();
        assert!(
            PREFIX_LENGTH.contains(&recovered.chars().count()),
            "case {case:?}: the prefix a client reads back is one it can send back, so it is \
             within the published {PREFIX_LENGTH:?}, got {recovered:?}"
        );
        let checked = ok_in(
            &emulator,
            case,
            row.region,
            "CheckDNSAvailability",
            &[("CNAMEPrefix", recovered)],
        )
        .await;
        assert_eq!(
            checked.value("Available"),
            Some("false"),
            "case {case:?}: the prefix this environment holds must not be available, got body {}",
            checked.body
        );

        // And both published values are DIALLED as published: a client holding
        // nothing but one of them opens a connection to it and is answered for this
        // environment, which runs no application here — while a name no environment
        // of this store holds reaches nothing.
        for (member, address) in [("CNAME", &cname), ("EndpointURL", &endpoint)] {
            let (status, body) = emulator.dialled_published(case, member, address, "/").await;
            assert_eq!(
                status, NO_APPLICATION_STATUS,
                "case {case:?}: dialling the published {member} {address:?} must be \
                 answered for the environment that published it, got {status} and body {body:?}"
            );
        }
        // The BARE name this prefix forms is a name a client may resolve here
        // itself — the plane serves it for the environment carrying the prefix,
        // which is what makes the published name's leading labels the identity —
        // while a prefix no environment of this store holds reaches nothing.
        let name = format!("{recovered}.{}.{CNAME_ZONE}", row.region);
        let answered = answered_at(&emulator, &name).await;
        assert_eq!(
            answered.status, NO_APPLICATION_STATUS,
            "case {case:?}: a request stating {name:?} must be answered for the environment \
             carrying that name, got {} and body {}",
            answered.status, answered.body
        );
        let unheld = format!("{recovered}-unheld.{}.{CNAME_ZONE}", row.region);
        let answered = answered_at(&emulator, &unheld).await;
        assert_eq!(
            answered.status, NOT_SERVED_STATUS,
            "case {case:?}: a name no environment carries must be served nothing, got {} for \
             {unheld:?}",
            answered.status
        );
    }
}

/// RULE, restated from the LISTENER's side: the published pair is answered for the
/// environment that published it, and so is the plane addressing a client holding
/// only this emulator's own authority reaches the same environment by — the path of
/// the name its prefix holds and the path of the environment itself — which no
/// member publishes, because a published value is a name.
#[tokio::test]
async fn the_published_pair_is_the_plane_addressing_it_is_served_on() {
    let case = "the plane's own addressing";
    let prefix = "host-plane-site";
    let emulator = Emulator::new();
    ok_in(
        &emulator,
        case,
        TEST_REGION,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;
    let row = HostRow {
        case,
        region: TEST_REGION,
        environment_name: "host-plane",
        cname_prefix: Some(prefix),
        environment_type: None,
        tier: &[],
    };
    let launched = launch(&emulator, &row).await;
    let environment_id = launched.expect("EnvironmentId", case).to_string();
    wait_for_status(&emulator, case, row.environment_name, eb::state::STATUS_READY).await;

    let cname = described(&emulator, case, TEST_REGION, row.environment_name, "CNAME").await;
    let endpoint =
        described(&emulator, case, TEST_REGION, row.environment_name, "EndpointURL").await;
    for (which, address, published, member) in [
        (
            "the prefix's",
            emulator.environment_address(TEST_REGION, prefix),
            &cname,
            "CNAME",
        ),
        (
            "the environment's own",
            emulator.environment_own_address(TEST_REGION, &environment_id),
            &endpoint,
            "EndpointURL",
        ),
    ] {
        // It is served: a request to it is answered for this environment, which
        // runs no application here.
        let answered = emulator.get_url(&format!("http://{address}/")).await;
        assert_eq!(
            answered.status, NO_APPLICATION_STATUS,
            "case {case:?}: {which} plane address {address:?} must be answered for this \
             environment, got {} and body {}",
            answered.status, answered.body
        );
        // And the member publishes the value a client REACHES the environment by
        // rather than that path on the front door: a client holding only the
        // published value is answered for this environment too.
        assert_ne!(
            published, &address,
            "case {case:?}: the published {member} is what this emulator answers {which} traffic \
             for, not the plane path on its own endpoint"
        );
        assert_published_address(case, member, published);
        let (status, body) = emulator.dialled_published(case, member, published, "/").await;
        assert_eq!(
            status, NO_APPLICATION_STATUS,
            "case {case:?}: the published {member} {published:?} must be answered for this \
             environment too, got {status} and body {body:?}"
        );
    }
    assert_ne!(
        cname, endpoint,
        "case {case:?}: the name the environment carries and the host answering behind it are two \
         values"
    );
}

/// RULE across the OTHER operations that report an `EnvironmentDescription`: the
/// pair is the environment's, so `UpdateEnvironment` and `TerminateEnvironment`
/// report the same two addresses `DescribeEnvironments` does — the rule is
/// about the members, not about one operation.
#[tokio::test]
async fn every_operation_reporting_an_environment_publishes_the_same_pair() {
    let case = "the pair every operation reports";
    let prefix = "host-every-op-site";
    let emulator = Emulator::new();
    ok_in(
        &emulator,
        case,
        TEST_REGION,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;
    let row = HostRow {
        case,
        region: TEST_REGION,
        environment_name: "host-every-op",
        cname_prefix: Some(prefix),
        environment_type: None,
        tier: &[],
    };
    let launched = launch(&emulator, &row).await;
    launched.expect("EnvironmentId", case);
    wait_for_status(&emulator, case, row.environment_name, eb::state::STATUS_READY).await;

    let cname = described(&emulator, case, TEST_REGION, row.environment_name, "CNAME").await;
    let endpoint =
        described(&emulator, case, TEST_REGION, row.environment_name, "EndpointURL").await;
    let load_balancer =
        load_balancer_of(&emulator, case, TEST_REGION, row.environment_name).await;
    assert!(
        load_balancer.is_some(),
        "case {case:?}: the documented default puts a load balancer in front of this environment, \
         got {load_balancer:?}"
    );
    assert_published_cname(case, &cname);
    assert_endpoint_form(case, &endpoint);

    for (action, params) in [
        (
            "UpdateEnvironment",
            vec![
                ("EnvironmentName", row.environment_name),
                ("Description", "updated"),
            ],
        ),
        (
            "TerminateEnvironment",
            vec![("EnvironmentName", row.environment_name)],
        ),
    ] {
        // An update has to finish before the environment can be terminated:
        // "Ready" is the CONDITION each call waits for, never a fixed time.
        wait_for_status(&emulator, case, row.environment_name, eb::state::STATUS_READY).await;
        let answered = ok_in(&emulator, case, TEST_REGION, action, &params).await;
        assert_eq!(
            answered.value("CNAME"),
            Some(cname.as_str()),
            "case {case:?}: {action} must report the name the environment publishes, got body {}",
            answered.body
        );
        assert_eq!(
            answered.value("EndpointURL"),
            Some(endpoint.as_str()),
            "case {case:?}: {action} must report the address behind that name, got body {}",
            answered.body
        );
    }
}
