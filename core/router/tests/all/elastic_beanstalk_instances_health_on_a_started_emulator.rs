// SPDX-License-Identifier: CC0-1.0

//! The Elastic Beanstalk enhanced-health report, driven against the emulator a client
//! STARTS: the built binary on its own port, with request authentication on, reached over
//! TLS with SigV4-signed calls, every service of the emulator mounted in the one process.
//!
//! RULE: `DescribeInstancesHealth` answers from the environment the request names — one
//! `SingleInstanceHealth` per Amazon EC2 instance that environment's own inventory holds
//! ("detailed information about the health of instances in your Elastic Beanstalk
//! environments") — and a request whose `AttributeNames` carries a value outside the
//! modelled `InstancesHealthAttribute` set is REFUSED at the boundary, 400 `ValidationError`
//! with AWS's standard validation sentence, whose only variable part is the rejected values
//! echoed at the member's path:
//!
//! ```text
//! 1 validation error detected: Value '[<rejected>]' at 'attributeNames' failed to satisfy
//! constraint: Member must satisfy constraint: [Member must satisfy enum value set: [<set>]]
//! ```
//!
//! Both halves are driven here over the SAME launch, because a client reaches the report
//! only through one: `CreateEnvironment` answers `Launching` ("Environment is in the process
//! of initial deployment") and the environment then settles in `Ready` ("available to have an
//! action performed on it").
//!
//! ## Why this suite lives in the router crate
//!
//! The Elastic Beanstalk crate already pins the refusal's wording and the report's members
//! against a router assembled inside its own test process, with authentication off
//! (`tests/all/instances_health_validation_message.rs`, `tests/all/enhanced_health.rs`). The
//! emulator a client RUNS is a different configuration of the same code: the credentials are
//! verified, each call arrives over its own TLS connection on the binary's own multi-thread
//! runtime, every other service is mounted beside this one on the shared engine, and the
//! environment's launch opens listeners of its own in that process. Only this crate can start
//! that binary, so this is the one place the whole sequence — launch, settle, report, refuse
//! — can be pinned THERE: a report that is served in process and not by the started emulator
//! is a failure a test reports rather than one only a client sees.
//!
//! The last leg is the ADDRESSING such a client uses: one handed this emulator's own endpoint
//! url states the authority it dialled as its host, which names neither a service nor a
//! Region, so the same two answers have to come back off the credential scope alone.
//!
//! Every wait below is a poll for the CONDITION under a generous deadline, never a fixed
//! sleep, and nothing asserts on elapsed time.

use std::time::{Duration, Instant};

use crate::query_wire::{block_of, element, elements, form_encode, opt_element};
use crate::started_emulator::Started;

/// Elastic Beanstalk's API version, as its model declares it (`version: 2010-12-01`).
const EB_API_VERSION: &str = "2010-12-01";

/// The signing name the credential scope of every call below names, which is what routes it.
const EB_SIGNING_NAME: &str = "elasticbeanstalk";

/// The Region every call below is signed for.
const REGION: &str = "us-west-2";

/// The application the environment belongs to, and the environment the report is read over.
const APPLICATION: &str = "started-eb-health-app";
const ENVIRONMENT: &str = "started-eb-health-env";

/// The status a launch answers with, and the one it settles in.
const LAUNCHING: &str = "Launching";
const READY: &str = "Ready";

/// How long a poll waits for a condition, and how often it looks again. Generous: what is
/// asserted is that the condition holds at all, never how fast the host runs.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);
const LOOK_INTERVAL: Duration = Duration::from_millis(200);

/// The order this service publishes `InstancesHealthAttribute`'s value set in, which is the
/// order its validation message lists the set in.
///
/// Source: the service's own validation message for `DescribeInstancesHealth$AttributeNames`.
/// The SET is the model's (`com.amazonaws.elasticbeanstalk#InstancesHealthAttribute`,
/// generated as `INSTANCES_HEALTH_ATTRIBUTE_VALUES`) and is asserted to be exactly this one
/// below; only the SEQUENCE is written here, because the service publishes it in neither the
/// model's declaration order nor a sorted one.
const PUBLISHED_ATTRIBUTES: &[&str] = &[
    "All",
    "Color",
    "Deployment",
    "LaunchedAt",
    "AvailabilityZone",
    "Causes",
    "RefreshedAt",
    "HealthStatus",
    "InstanceType",
    "System",
    "ApplicationMetrics",
];

/// One Elastic Beanstalk awsQuery call, as this suite makes it: the form body the protocol
/// takes, signed for [`EB_SIGNING_NAME`] in [`REGION`] with the key pair the start published
/// and addressed to the service host, over the connection this emulator answers on.
///
/// A local trait over the shared harness's accessors, which is how a suite keeps its own call
/// shape without copying the start itself ([`crate::started_emulator`]).
trait BeanstalkCalls {
    /// The call an SDK configured for this service in [`REGION`] makes.
    fn beanstalk(&self, action: &str, members: &[(&str, &str)]) -> (u16, String);

    /// The same call, STATING `host` as the host it is addressed to — the service host an SDK
    /// configured for the Region names, or the authority a client HANDED this emulator's own
    /// endpoint url carries, which is the only value such a client has.
    fn beanstalk_addressed(
        &self,
        host: &str,
        action: &str,
        members: &[(&str, &str)],
    ) -> (u16, String);

    /// The same call, which must be served, as its XML body.
    fn beanstalk_ok(&self, case: &str, action: &str, members: &[(&str, &str)]) -> String;

    /// The address this emulator answers on, which such a client dialled.
    fn authority(&self) -> String;
}

impl BeanstalkCalls for Started {
    fn beanstalk(&self, action: &str, members: &[(&str, &str)]) -> (u16, String) {
        // The host an SDK configured for this service states, which carries the service and
        // the Region; the connection is made to this emulator's own address either way.
        let host = format!("{EB_SIGNING_NAME}.{REGION}.amazonaws.com");
        self.beanstalk_addressed(&host, action, members)
    }

    fn authority(&self) -> String {
        format!("127.0.0.1:{}", self.port())
    }

    fn beanstalk_addressed(
        &self,
        host: &str,
        action: &str,
        members: &[(&str, &str)],
    ) -> (u16, String) {
        let mut form = format!("Action={action}&Version={EB_API_VERSION}");
        for (name, value) in members {
            form.push('&');
            form.push_str(&form_encode(name));
            form.push('=');
            form.push_str(&form_encode(value));
        }
        let body = form.into_bytes();
        let uri = format!("https://{}/", self.authority());
        let digest = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&body));
        let request = http::Request::builder()
            .method("POST")
            .uri(&uri)
            .header("host", host)
            .header("content-type", "application/x-www-form-urlencoded")
            .header("x-amz-content-sha256", digest)
            .body(body)
            .expect("a well-formed request");
        let signed = self.signed(request, EB_SIGNING_NAME, REGION);
        let response = self
            .client()
            .execute(signed.try_into().expect("a request reqwest can send"))
            .unwrap_or_else(|error| panic!("nothing answered at {uri}: {error}"));
        let status = response.status().as_u16();
        (status, response.text().unwrap_or_default())
    }

    fn beanstalk_ok(&self, case: &str, action: &str, members: &[(&str, &str)]) -> String {
        let (status, body) = self.beanstalk(action, members);
        assert_eq!(
            status, 200,
            "case {case:?}: Elastic Beanstalk {action} must be served, got {status}: {body}"
        );
        body
    }
}

/// The whole sentence the boundary refuses `rejected` — the elements of `AttributeNames`
/// outside the value set, in the order the request carried them — with.
fn expected_message(rejected: &[&str]) -> String {
    format!(
        "1 validation error detected: Value '[{}]' at 'attributeNames' failed to satisfy \
         constraint: Member must satisfy constraint: [Member must satisfy enum value set: [{}]]",
        rejected.join(", "),
        PUBLISHED_ATTRIBUTES.join(", ")
    )
}

/// The `CreateEnvironment` members a single-instance, enhanced-health launch carries, in the
/// form the awsQuery wire states a list of structures in.
fn launch_members(solution_stack: &str) -> Vec<(String, String)> {
    let settings: &[(&str, &str, &str)] = &[
        (
            "aws:elasticbeanstalk:environment",
            "EnvironmentType",
            "SingleInstance",
        ),
        (
            "aws:autoscaling:launchconfiguration",
            "InstanceType",
            "t3.micro",
        ),
        (
            "aws:elasticbeanstalk:healthreporting:system",
            "SystemType",
            "enhanced",
        ),
    ];
    let mut members: Vec<(String, String)> = vec![
        ("ApplicationName".to_string(), APPLICATION.to_string()),
        ("EnvironmentName".to_string(), ENVIRONMENT.to_string()),
        ("SolutionStackName".to_string(), solution_stack.to_string()),
    ];
    for (index, (namespace, option, value)) in settings.iter().enumerate() {
        let at = index + 1;
        members.push((
            format!("OptionSettings.member.{at}.Namespace"),
            (*namespace).to_string(),
        ));
        members.push((
            format!("OptionSettings.member.{at}.OptionName"),
            (*option).to_string(),
        ));
        members.push((
            format!("OptionSettings.member.{at}.Value"),
            (*value).to_string(),
        ));
    }
    members
}

/// Look again until the environment reports `expected`, under [`SETTLE_DEADLINE`].
fn wait_for_environment(started: &Started, expected: &str) {
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = started.beanstalk_ok(
            "the launched environment",
            "DescribeEnvironments",
            &[("EnvironmentNames.member.1", ENVIRONMENT)],
        );
        let status = opt_element(&described, "Status");
        if status.as_deref() == Some(expected) {
            return;
        }
        assert!(
            Instant::now() < giving_up_at,
            "expected the environment to reach {expected:?}, it reports {status:?}; the \
             emulator's log:\n{}",
            started.log()
        );
        std::thread::sleep(LOOK_INTERVAL);
    }
}

/// RULE, over one launch on the started emulator: the report answers for the environment's
/// own instances, and a value outside the modelled set is refused with AWS's sentence.
#[test]
fn the_started_emulator_reports_instance_health_and_refuses_an_unmodelled_attribute() {
    let started = Started::start("eb-instances-health");

    // The platform the launch runs: one the service itself publishes, never a name written
    // out here.
    let stacks = started.beanstalk_ok("the published platforms", "ListAvailableSolutionStacks", &[]);
    let solution_stack = element(&stacks, "member");
    assert!(
        !solution_stack.is_empty(),
        "expected the service to publish a solution stack to launch on, got {stacks}"
    );

    started.beanstalk_ok(
        "the application the environment belongs to",
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    );
    let members = launch_members(&solution_stack);
    let borrowed: Vec<(&str, &str)> = members
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let launched = started.beanstalk_ok("the launch", "CreateEnvironment", &borrowed);
    assert_eq!(
        opt_element(&launched, "Status").as_deref(),
        Some(LAUNCHING),
        "case the launch: expected it to answer {LAUNCHING:?}, got {launched}"
    );
    wait_for_environment(&started, READY);

    // The instances the environment IS, as the service that owns the inventory reports them:
    // the report below must be about these and no others.
    let resources = started.beanstalk_ok(
        "the environment's own inventory",
        "DescribeEnvironmentResources",
        &[("EnvironmentName", ENVIRONMENT)],
    );
    // Scoped to the `Instances` block: the inventory reports other resources by an `Id` of
    // their own, and what the health report is about is the EC2 instances.
    let instances = block_of(&resources, "Instances")
        .unwrap_or_else(|| panic!("no <Instances> block in {resources}"));
    let inventory = elements(instances, "Id");
    assert!(
        !inventory.is_empty(),
        "case the environment's own inventory: expected the launch to provision an instance, \
         got {resources}"
    );

    // Served: one entry per instance of that inventory, each carrying the attributes the
    // request selected.
    let reported = started.beanstalk_ok(
        "every attribute of every instance",
        "DescribeInstancesHealth",
        &[
            ("EnvironmentName", ENVIRONMENT),
            ("AttributeNames.member.1", "All"),
        ],
    );
    let health_ids = elements(&reported, "InstanceId");
    assert_eq!(
        health_ids, inventory,
        "case every attribute of every instance: expected the report to be about the \
         environment's own instances {inventory:?}, got {health_ids:?} in {reported}"
    );
    for member in ["HealthStatus", "Color", "InstanceType", "AvailabilityZone"] {
        assert!(
            opt_element(&reported, member).is_some(),
            "case every attribute of every instance: expected {member:?} among the selected \
             attributes, got {reported}"
        );
    }
    assert!(
        opt_element(&reported, "RefreshedAt").is_some(),
        "case every attribute of every instance: expected the report to be dated, got {reported}"
    );

    // Refused: the rows span what the rule generalises over — how many values of the list are
    // outside the set, whether a legal value sits beside one that is not, and the form the
    // rejected value takes (an unknown name, a modelled name in the wrong case, a modelled
    // name with surrounding space).
    let rows: &[(&str, &[&str], &[&str])] = &[
        (
            "one unknown value",
            &["NotARealAttribute"],
            &["NotARealAttribute"],
        ),
        (
            "two unknown values of one list",
            &["NotARealAttribute", "AlsoNotReal"],
            &["NotARealAttribute", "AlsoNotReal"],
        ),
        (
            "a legal value beside an unknown one",
            &["All", "NotARealAttribute"],
            &["NotARealAttribute"],
        ),
        (
            "a modelled value in the wrong case",
            &["healthstatus"],
            &["healthstatus"],
        ),
        (
            "a modelled value with surrounding space",
            &["All "],
            &["All "],
        ),
    ];
    for (case, attribute_names, rejected) in rows {
        let mut members: Vec<(String, String)> =
            vec![("EnvironmentName".to_string(), ENVIRONMENT.to_string())];
        for (index, value) in attribute_names.iter().enumerate() {
            members.push((
                format!("AttributeNames.member.{}", index + 1),
                (*value).to_string(),
            ));
        }
        let borrowed: Vec<(&str, &str)> = members
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let (status, refused) = started.beanstalk("DescribeInstancesHealth", &borrowed);
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {refused}"
        );
        assert_eq!(
            opt_element(&refused, "Code").as_deref(),
            Some("ValidationError"),
            "case {case:?}: expected error code ValidationError, got {refused}"
        );
        let expected = expected_message(rejected);
        // Read through `elements`, which decodes the entities the serializer escaped: the
        // sentence quotes the rejected list, and a quote travels as `&apos;`.
        let stated = elements(&refused, "Message");
        assert_eq!(
            stated.first().map(String::as_str),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {refused}"
        );
    }

    // And the environment is untouched by every refusal: the report is served exactly as it
    // was before them.
    let again = started.beanstalk_ok(
        "the report after the refusals",
        "DescribeInstancesHealth",
        &[
            ("EnvironmentName", ENVIRONMENT),
            ("AttributeNames.member.1", "All"),
        ],
    );
    assert_eq!(
        elements(&again, "InstanceId"),
        inventory,
        "case the report after the refusals: expected the same instances, got {again}"
    );

    // The same two answers for a client that was HANDED this emulator's endpoint url: it
    // states the authority it dialled as its host, which names neither a service nor a
    // Region, so the call is routed and served off its credential scope alone.
    let authority = started.authority();
    let (status, handed) = started.beanstalk_addressed(
        &authority,
        "DescribeInstancesHealth",
        &[
            ("EnvironmentName", ENVIRONMENT),
            ("AttributeNames.member.1", "All"),
        ],
    );
    assert_eq!(
        status, 200,
        "case a client holding the published endpoint url: expected the report to be served, \
         got {status} and {handed}"
    );
    assert_eq!(
        elements(&handed, "InstanceId"),
        inventory,
        "case a client holding the published endpoint url: expected the same instances, got \
         {handed}"
    );
    let (status, refused) = started.beanstalk_addressed(
        &authority,
        "DescribeInstancesHealth",
        &[
            ("EnvironmentName", ENVIRONMENT),
            ("AttributeNames.member.1", "NotARealAttribute"),
        ],
    );
    assert_eq!(
        status, 400,
        "case a client holding the published endpoint url: expected HTTP 400, got {status}: \
         {refused}"
    );
    let expected = expected_message(&["NotARealAttribute"]);
    assert_eq!(
        elements(&refused, "Message").first().map(String::as_str),
        Some(expected.as_str()),
        "case a client holding the published endpoint url: expected {expected:?}, got {refused}"
    );
}

/// The value set the message lists is the MODEL's set: the sequence above is an order of the
/// enum's members and nothing else, so a model that gains or loses a member cannot leave the
/// refusal naming a value the service rejects or omitting one it accepts.
#[test]
fn the_published_value_set_is_the_modelled_one() {
    let mut published: Vec<&str> = PUBLISHED_ATTRIBUTES.to_vec();
    published.sort_unstable();
    let mut modelled: Vec<&str> =
        service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice::ops::types::INSTANCES_HEALTH_ATTRIBUTE_VALUES
            .to_vec();
    modelled.sort_unstable();
    assert_eq!(
        published, modelled,
        "expected the published order to list exactly the modelled values, published \
         {published:?} against modelled {modelled:?}"
    );
}
