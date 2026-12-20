// SPDX-License-Identifier: CC0-1.0

//! What `UpdateEnvironment` PUBLISHES for the environment it reconfigures, over
//! this service's awsQuery HTTP surface.
//!
//! RULE: the two members an `EnvironmentDescription` publishes an environment's
//! reachable identity in carry neither a scheme nor a path, and this emulator is
//! what answers for either. `EnvironmentDescription$CNAME` ("the URL to the CNAME
//! for this environment", target `DNSCname` @length 1..255, from
//! `smithy_query(query="operation", operation="UpdateEnvironment")`) is the
//! address this emulator answers the NAME the environment carries for the CNAME
//! prefix it holds at — one name in one Region has one address, so a swap of the
//! names hands it over with the name.
//! `EnvironmentDescription$EndpointURL` ("for load-balanced, autoscaling
//! environments, the URL to the LoadBalancer. For single-instance environments,
//! the IP address of the instance") is the bare HOST of WHAT ANSWERS behind that
//! name, carrying no port of its own: a request stating either as its host is
//! served the environment that published it.
//!
//! `UpdateEnvironment` is the response a client reads right after reconfiguring,
//! and so the first place it caches those values — which is why this suite asserts
//! the pair on the UPDATE's own answer and then reads it back through
//! `DescribeEnvironments`, rather than only on a read.
//!
//! The rows span what the rule generalises over: whether the launch STATED the
//! CNAME prefix or left it to be generated, the prefix's length at both ends of
//! the `DNSCnamePrefix` `@length(4, 63)` bound and its case (a prefix is a host
//! name label, and DNS compares labels case-insensitively), the Region (a label of
//! the name), what the environment is MADE of (behind the documented default load
//! balancer, or a single instance with no load balancer, which is what decides
//! which of the `EndpointURL`'s two documented forms is published), and WHAT the
//! update changes (a configuration option, or the description beside it).
//!
//! The HTTP harness, the poll for a settled status and the shared statements of
//! each published value's form are the ones `all/lifecycle.rs` owns in this same
//! test binary.

use crate::lifecycle::{
    assert_published_address, assert_published_cname, wait_for_status, Answer, Emulator,
    POLL_INTERVAL, SOLUTION_STACK, STATUS_DEADLINE, TEST_REGION,
};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every environment below is launched under.
const APPLICATION: &str = "updated-pair-app";

/// The modelled length bounds of `DNSCname`, the shape
/// `EnvironmentDescription$CNAME` targets (@length min 1 max 255).
const DNS_CNAME_LENGTH: std::ops::RangeInclusive<usize> = 1..=255;

/// The configuration-option namespace and option that say whether an environment
/// sits behind a load balancer, from Elastic Beanstalk's published
/// configuration-option reference: "EnvironmentType: Set to SingleInstance to
/// launch one EC2 instance with no load balancer", whose documented default is
/// `LoadBalanced`.
const NAMESPACE_ENVIRONMENT: &str = "aws:elasticbeanstalk:environment";
/// See [`NAMESPACE_ENVIRONMENT`].
const OPTION_ENVIRONMENT_TYPE: &str = "EnvironmentType";

/// The namespace and option one row's update changes, from that same reference:
/// "HealthCheckSuccessThreshold" of `aws:elasticbeanstalk:application`, an option
/// the catalogue carries for every environment.
const NAMESPACE_APPLICATION: &str = "aws:elasticbeanstalk:application";
/// See [`NAMESPACE_APPLICATION`].
const OPTION_HEALTHCHECK_URL: &str = "Application Healthcheck URL";

/// What this emulator answers a request it serves for an environment running no
/// application: the status a proxy answers for a request it has no upstream for
/// (`src/service/environment_plane.rs`, `NO_APPLICATION_STATUS`) — an answer FOR
/// that environment, as opposed to the 404 a host no environment of this store
/// answers at is given.
const NO_APPLICATION_STATUS: u16 = 502;

/// What one row's `UpdateEnvironment` changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    /// A configuration option setting, which is the update that deploys a draft
    /// configuration.
    OptionSetting,
    /// The description beside it, which deploys nothing.
    Description,
}

/// One launch, the update made to it, and what the pair it publishes must then be.
struct Row {
    case: &'static str,
    /// The Region the calls are signed for, which is a label of the published name.
    region: &'static str,
    environment_name: &'static str,
    /// The `CNAMEPrefix` the launch states, or `None` for one that leaves it to be
    /// generated ("if not specified, the CNAME is generated automatically by
    /// appending a random alphanumeric string to the environment name").
    cname_prefix: Option<String>,
    /// The `EnvironmentType` the launch sets, or `None` to leave the documented
    /// default (`LoadBalanced`) in force.
    environment_type: Option<&'static str>,
    change: Change,
}

impl Row {
    /// The CNAME PREFIX this environment HOLDS: the one its launch stated, and its
    /// own name for a launch that stated none.
    fn held_prefix(&self) -> String {
        self.cname_prefix
            .clone()
            .unwrap_or_else(|| self.environment_name.to_string())
    }

    /// Whether this launch asks for a single instance, which is the environment
    /// with no load balancer in front of it.
    fn single_instance(&self) -> bool {
        self.environment_type == Some(eb::state::ENVIRONMENT_TYPE_SINGLE_INSTANCE)
    }
}

/// The rows, one per form the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a stated prefix, behind the default load balancer",
            region: TEST_REGION,
            environment_name: "updated-stated",
            cname_prefix: Some("updated-stated-site".to_string()),
            environment_type: None,
            change: Change::OptionSetting,
        },
        Row {
            case: "a generated prefix",
            region: TEST_REGION,
            environment_name: "updated-generated",
            cname_prefix: None,
            environment_type: None,
            change: Change::OptionSetting,
        },
        Row {
            case: "a single instance with no load balancer in front of it",
            region: TEST_REGION,
            environment_name: "updated-single",
            cname_prefix: Some("updated-single-site".to_string()),
            environment_type: Some(eb::state::ENVIRONMENT_TYPE_SINGLE_INSTANCE),
            change: Change::OptionSetting,
        },
        Row {
            case: "the shortest prefix the model admits, and an update of the description",
            region: TEST_REGION,
            environment_name: "updated-shortest",
            cname_prefix: Some("abcd".to_string()),
            environment_type: None,
            change: Change::Description,
        },
        Row {
            case: "the longest prefix the model admits",
            region: TEST_REGION,
            environment_name: "updated-longest",
            cname_prefix: Some("z".repeat(63)),
            environment_type: None,
            change: Change::OptionSetting,
        },
        Row {
            case: "a prefix in mixed case",
            region: TEST_REGION,
            environment_name: "updated-mixed",
            cname_prefix: Some("Updated-MIXED-Case".to_string()),
            environment_type: None,
            change: Change::Description,
        },
        Row {
            case: "another Region, whose label the name carries",
            region: "eu-central-1",
            environment_name: "updated-elsewhere",
            cname_prefix: Some("updated-elsewhere-site".to_string()),
            environment_type: None,
            change: Change::OptionSetting,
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

/// Look again until the environment `environment_name` reports `expected` IN
/// `region` — the CONDITION the caller waits on, never a fixed wait — or until the
/// shared deadline has passed.
///
/// The shared poll signs for this suite's own Region; another Region's records are
/// read by asking in it, so the same condition is polled for here.
async fn wait_for_status_in(emulator: &Emulator, row: &Row, expected: &str) {
    if row.region == TEST_REGION {
        wait_for_status(emulator, row.case, row.environment_name, expected).await;
        return;
    }
    let started = std::time::Instant::now();
    loop {
        let described = emulator
            .call_in_region(
                row.region,
                "DescribeEnvironments",
                &[("EnvironmentNames.member.1", row.environment_name)],
            )
            .await;
        if described.value("Environments/member/Status") == Some(expected) {
            return;
        }
        assert!(
            started.elapsed() < STATUS_DEADLINE,
            "case {:?}: environment {} never reached {expected}, got body {}",
            row.case,
            row.environment_name,
            described.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The name of the load balancer the environment holds, read back through
/// `DescribeEnvironmentResources` — the inventory the environment is MADE of, which
/// is what decides which of the `EndpointURL`'s two documented forms it publishes.
/// `None` for an environment with no load balancer in front of it.
async fn load_balancer_of(emulator: &Emulator, row: &Row) -> Option<String> {
    ok_in(
        emulator,
        row.case,
        row.region,
        "DescribeEnvironmentResources",
        &[("EnvironmentName", row.environment_name)],
    )
    .await
    .value("EnvironmentResources/LoadBalancers/member/Name")
    .map(str::to_string)
}

/// Hold the pair `(cname, endpoint)` to the rule, for the environment `row`
/// describes with the load balancer `load_balancer` in front of it (if any).
///
/// Spelled out on the VALUES rather than composed from the crate's own builders
/// wherever the form is the point: the address of the machine this emulator runs
/// on with the port it answers the name at for the `CNAME`, the bare host of what
/// answers the environment's traffic for the `EndpointURL`, and no scheme or path
/// in either.
fn assert_published_pair(row: &Row, where_from: &str, cname: &str, endpoint: &str, load_balancer: Option<&str>) {
    let case = format!("{}, {where_from}", row.case);

    // The CNAME: the address this emulator answers the name this environment
    // carries at.
    assert_published_cname(&case, cname);
    assert!(
        DNS_CNAME_LENGTH.contains(&cname.len()),
        "case {case:?}: expected a CNAME within the modelled {DNS_CNAME_LENGTH:?}, got {} in \
         {cname:?}",
        cname.len()
    );

    // The EndpointURL: the host of what answers behind that name, which is the
    // environment's own, so no swap moves it. WHAT is behind it is the inventory
    // the environment's own read reports, which is asserted beside the pair.
    assert_published_address(&case, "EndpointURL", endpoint);
    assert!(
        load_balancer.is_some() || row.single_instance(),
        "case {case:?}: only an environment with no load balancer in front of it has none, got \
         {load_balancer:?}"
    );
    assert_ne!(
        cname, endpoint,
        "case {case:?}: the address the name the environment carries is answered at and the \
         address of what answers behind it are two values"
    );
}

/// RULE: `UpdateEnvironment` publishes the DNS name the environment carries and
/// the host of what answers behind it — neither carrying a port or a path — the
/// same pair every read of that environment reports, and this emulator answers a
/// request stating either for that environment.
#[tokio::test]
async fn an_update_publishes_the_name_the_environment_carries() {
    let emulator = Emulator::new();

    for row in rows() {
        let case = row.case;
        let created = emulator
            .call_in_region(
                row.region,
                "CreateApplication",
                &[("ApplicationName", APPLICATION)],
            )
            .await;
        assert!(
            created.status == 200 || created.error_code() == "InvalidParameterValue",
            "case {case:?}: expected the fixture application, got {} and body {}",
            created.status,
            created.body
        );

        let mut params: Vec<(&str, &str)> = vec![
            ("ApplicationName", APPLICATION),
            ("EnvironmentName", row.environment_name),
            ("SolutionStackName", SOLUTION_STACK.as_str()),
        ];
        if let Some(prefix) = row.cname_prefix.as_deref() {
            params.push(("CNAMEPrefix", prefix));
        }
        if let Some(environment_type) = row.environment_type {
            params.push(("OptionSettings.member.1.Namespace", NAMESPACE_ENVIRONMENT));
            params.push(("OptionSettings.member.1.OptionName", OPTION_ENVIRONMENT_TYPE));
            params.push(("OptionSettings.member.1.Value", environment_type));
        }
        ok_in(&emulator, case, row.region, "CreateEnvironment", &params).await;
        // "Ready: Environment is available to have an action performed on it, such
        // as update or terminate" — the CONDITION the update below waits on, never
        // a fixed time.
        wait_for_status_in(&emulator, &row, eb::state::STATUS_READY).await;
        let load_balancer = load_balancer_of(&emulator, &row).await;
        assert_eq!(
            load_balancer.is_none(),
            row.environment_type == Some(eb::state::ENVIRONMENT_TYPE_SINGLE_INSTANCE),
            "case {case:?}: only an environment with no load balancer in front of it has none, \
             got {load_balancer:?}"
        );

        // The update itself, and the pair its OWN answer publishes.
        let mut update: Vec<(&str, &str)> = vec![("EnvironmentName", row.environment_name)];
        match row.change {
            Change::OptionSetting => {
                update.push(("OptionSettings.member.1.Namespace", NAMESPACE_APPLICATION));
                update.push(("OptionSettings.member.1.OptionName", OPTION_HEALTHCHECK_URL));
                update.push(("OptionSettings.member.1.Value", "/health"));
            }
            Change::Description => update.push(("Description", "reconfigured")),
        }
        let updated = ok_in(&emulator, case, row.region, "UpdateEnvironment", &update).await;
        let cname = updated.expect("CNAME", case).to_string();
        let endpoint = updated.expect("EndpointURL", case).to_string();
        assert_published_pair(
            &row,
            "the update's own answer",
            &cname,
            &endpoint,
            load_balancer.as_deref(),
        );

        // Read back through the owning read: the pair belongs to the environment,
        // so the update reports what every later read reports.
        let described = ok_in(
            &emulator,
            case,
            row.region,
            "DescribeEnvironments",
            &[("EnvironmentNames.member.1", row.environment_name)],
        )
        .await;
        let read_cname = described
            .expect("Environments/member/CNAME", case)
            .to_string();
        let read_endpoint = described
            .expect("Environments/member/EndpointURL", case)
            .to_string();
        assert_eq!(
            (read_cname.as_str(), read_endpoint.as_str()),
            (cname.as_str(), endpoint.as_str()),
            "case {case:?}: every read of the environment reports the pair the update published, \
             got body {}",
            described.body
        );
        assert_published_pair(
            &row,
            "a read of the updated environment",
            &read_cname,
            &read_endpoint,
            load_balancer.as_deref(),
        );

        // The prefix this environment HOLDS is what `CheckDNSAvailability` reports
        // on — the reservation the name behind the published address belongs to.
        let held = service_common::data_plane_addressing::dns_label(&row.held_prefix());
        let checked = ok_in(
            &emulator,
            case,
            row.region,
            "CheckDNSAvailability",
            &[("CNAMEPrefix", held.as_str())],
        )
        .await;
        assert_eq!(
            checked.value("Available"),
            Some("false"),
            "case {case:?}: the prefix behind the published CNAME is the one this \
             environment holds, got body {}",
            checked.body
        );

        // And both published values are REACHED as published: a client holding
        // nothing but one of them is answered for the environment that published
        // it, which runs no application here.
        for (member, address) in [("CNAME", &cname), ("EndpointURL", &endpoint)] {
            let (status, body) = emulator.dialled_published(case, member, address, "/").await;
            assert_eq!(
                status, NO_APPLICATION_STATUS,
                "case {case:?}: dialling the published {member} {address:?} must be \
                 answered for the environment that published it, got {status} and body {body:?}"
            );
        }
    }
}
