// SPDX-License-Identifier: CC0-1.0

//! `ComposeEnvironments` COMPOSES the group of environments its version labels
//! describe.
//!
//! The rule under test: "create or update a group of environments that each run a
//! separate component of a single application. Takes a list of version labels that
//! specify application source bundles for each of the environments to create or
//! update. The name of each environment and other required information must be
//! included in the source bundles in an environment manifest named `env.yaml`."
//! So one environment is composed per version label whose manifest describes one,
//! named by the `EnvironmentName` that label's manifest declares — with a trailing
//! `+` completed by the request's `GroupName` — launched on the `SolutionStack` it
//! declares, in the `EnvironmentTier` it declares, and the call answers the
//! `EnvironmentDescription` of each of them. The environments are REAL: a
//! `DescribeEnvironments` taken afterwards reports every one of them under the name
//! its manifest asked for, and each settles in `Ready` the way every launch of this
//! service does. A label the application has no version for, and a version whose
//! bundle carries no manifest naming an environment, describe nothing to compose and
//! are refused; a manifest that states no SOLUTION STACK names no platform to run an
//! environment on, so the launch resolves one from this service's published catalog.
//!
//! The table spans what a composition is decided by: how many version labels one
//! call names, whether a label is repeated, whether the request names a group and
//! whether the manifest's own name is a group template the group completes, which
//! tier each manifest declares (and whether it declares one), and whether a manifest
//! declares links to the other environments of its group.
//!
//! This file owns the manifest writer, the version upload and the composition call
//! the other `composed_*` suites share. The harness (the router, the form encoder,
//! the XML reader, the object-storage upload and the polls) is the one
//! `lifecycle.rs` owns in this same test binary; the archive writer is
//! `application_version_processing.rs`'s.

use crate::application_version_processing::zip_of;
use crate::harness::{
    wait_for_status, wait_for_version_status, Answer, Emulator, SOLUTION_STACK,
};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every version below is created under.
pub(crate) const APPLICATION: &str = "composed-app";

/// The bucket a version's source bundle is uploaded into: one per version, so
/// each upload creates the bucket it writes into and no suite depends on the
/// order its uploads ran in.
fn bundle_bucket(version_label: &str) -> String {
    format!("eb-composed-bundles-{version_label}")
}

/// The key every source bundle is uploaded under in its own bucket.
const BUNDLE_KEY: &str = "bundles/bundle.zip";

/// The `EnvironmentTier$Type` of the worker tier, from that member's own
/// documentation ("For Worker tier — `SQS/HTTP`"): the type a manifest declares
/// beside `EnvironmentTier$Name` `Worker`.
pub(crate) const WORKER_TIER_TYPE: &str = "SQS/HTTP";

/// The namespace and the option that name the IAM instance profile an
/// environment's instances are given, as Elastic Beanstalk's published
/// configuration-option reference spells them
/// (`aws:autoscaling:launchconfiguration` / `IamInstanceProfile`), and the
/// profile every manifest here associates with its environment — what a launch
/// read out of a manifest needs to be provisioned at all.
const LAUNCH_CONFIGURATION: &str = "aws:autoscaling:launchconfiguration";
/// See [`LAUNCH_CONFIGURATION`].
const IAM_INSTANCE_PROFILE: &str = "IamInstanceProfile";
/// See [`LAUNCH_CONFIGURATION`].
const INSTANCE_PROFILE: &str = "eb-ec2-role";

/// An environment manifest, as Elastic Beanstalk's environment-manifest
/// reference lays `env.yaml` out: the configuration-template version, the
/// environment's name, the solution stack to use, the tier, the option settings
/// by namespace and the links to the other environments of the group.
///
/// Every manifest associates [`INSTANCE_PROFILE`] with its environment's
/// instances, so a manifest here is one a composition can provision.
///
/// Built here rather than held as a constant because the solution stack a
/// manifest names is read off the service's own published catalogue.
pub(crate) fn manifest(
    environment_name: &str,
    solution_stack: Option<&str>,
    tier: Option<(&str, &str)>,
    settings: &[(&str, &str, &str)],
    links: &[(&str, &str)],
) -> Vec<u8> {
    let mut text = String::from("AWSConfigurationTemplateVersion: 1.1.0.0\n");
    text.push_str(&format!("EnvironmentName: {environment_name}\n"));
    if let Some(solution_stack) = solution_stack {
        text.push_str(&format!("SolutionStack: {solution_stack}\n"));
    }
    if let Some((name, kind)) = tier {
        text.push_str(&format!(
            "EnvironmentTier:\n  Name: {name}\n  Type: {kind}\n"
        ));
    }
    text.push_str("OptionSettings:\n");
    text.push_str(&format!(
        "  {LAUNCH_CONFIGURATION}:\n    {IAM_INSTANCE_PROFILE}: '{INSTANCE_PROFILE}'\n"
    ));
    for (namespace, option_name, value) in settings {
        text.push_str(&format!(
            "  {namespace}:\n    {option_name}: '{value}'\n"
        ));
    }
    if !links.is_empty() {
        text.push_str("EnvironmentLinks:\n");
        for (link_name, target) in links {
            text.push_str(&format!("  \"{link_name}\": \"{target}\"\n"));
        }
    }
    text.into_bytes()
}

/// Create the application every version below is created under.
pub(crate) async fn given_application(emulator: &Emulator, case: &str) {
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", APPLICATION)])
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateApplication, got {} and body {}",
        created.status, created.body
    );
}

/// Create a version of the application that nothing pre-processed: no source
/// bundle and no `Process`, so it carries no manifest at all.
async fn given_sampled_version(emulator: &Emulator, case: &str, version_label: &str) {
    let created = emulator
        .call(
            "CreateApplicationVersion",
            &[
                ("ApplicationName", APPLICATION),
                ("VersionLabel", version_label),
            ],
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateApplicationVersion for {version_label:?}, got {} \
         and body {}",
        created.status, created.body
    );
}

/// Upload a source bundle carrying `files`, create the application version
/// `version_label` from it with pre-processing turned on, and wait until the
/// version has been successfully processed — the state a client that is about to
/// call this operation has reached, since the manifest a version carries is what
/// its pre-processing validates.
pub(crate) async fn given_version(
    emulator: &Emulator,
    case: &str,
    version_label: &str,
    files: &[(&str, &[u8])],
) {
    let bucket = bundle_bucket(version_label);
    emulator
        .put_object(&bucket, BUNDLE_KEY, &zip_of(files))
        .await;
    let created = emulator
        .call(
            "CreateApplicationVersion",
            &[
                ("ApplicationName", APPLICATION),
                ("VersionLabel", version_label),
                ("SourceBundle.S3Bucket", &bucket),
                ("SourceBundle.S3Key", BUNDLE_KEY),
                ("Process", "true"),
            ],
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateApplicationVersion for {version_label:?}, got {} \
         and body {}",
        created.status, created.body
    );
    wait_for_version_status(
        emulator,
        case,
        APPLICATION,
        version_label,
        eb::state::VERSION_STATUS_PROCESSED,
    )
    .await;
}

/// Call the operation with the `version_labels` the row carries, and with
/// `group_name` where the row names one.
pub(crate) async fn compose(
    emulator: &Emulator,
    group_name: Option<&str>,
    version_labels: &[&str],
) -> Answer {
    compose_for(emulator, APPLICATION, group_name, version_labels).await
}

/// Call the operation against `application_name`, which a row that composes
/// against another application than the one its versions belong to names.
pub(crate) async fn compose_for(
    emulator: &Emulator,
    application_name: &str,
    group_name: Option<&str>,
    version_labels: &[&str],
) -> Answer {
    let mut params: Vec<(String, String)> = vec![(
        "ApplicationName".to_string(),
        application_name.to_string(),
    )];
    if let Some(group_name) = group_name {
        params.push(("GroupName".to_string(), group_name.to_string()));
    }
    for (index, version_label) in version_labels.iter().enumerate() {
        params.push((
            format!("VersionLabels.member.{}", index + 1),
            (*version_label).to_string(),
        ));
    }
    let params: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    emulator.call("ComposeEnvironments", &params).await
}

/// The environments `DescribeEnvironments` reports for this application, as the
/// elements they were read from, so a read asserts on the STORED record rather
/// than on what the call answered.
pub(crate) async fn described_environments(
    emulator: &Emulator,
    case: &str,
) -> (Vec<Answer>, Answer) {
    let described = emulator
        .call(
            "DescribeEnvironments",
            &[("ApplicationName", APPLICATION)],
        )
        .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: expected 200 from DescribeEnvironments, got {} and body {}",
        described.status, described.body
    );
    let environments = described.elements_at("Environments/member");
    (environments, described)
}

/// The environment names an answer describes, in the order it reported them.
///
/// Read per MEMBER rather than as one flat list of names, because a member that
/// declares links carries an `EnvironmentName` inside each of them too: the
/// environment's own is the first one of its member element.
pub(crate) fn composed_environment_names(answer: &Answer) -> Vec<String> {
    answer
        .elements_at("Environments/member")
        .iter()
        .map(|environment| {
            environment
                .value("EnvironmentName")
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// Whether `body` carries an element named `element` at all, including an empty
/// one — so an answer reporting a continuation token with no text still counts
/// as reporting one.
pub(crate) fn reports(body: &str, element: &str) -> bool {
    let needle = format!("<{element}");
    body.match_indices(&needle).any(|(at, _)| {
        body[at + needle.len()..]
            .chars()
            .next()
            .is_some_and(|next| next == '>' || next.is_whitespace())
    })
}

/// The sentence the service refuses a composition whose version label names no
/// source bundle it can compose an environment from with, as the recorded refusal
/// words it: wholly fixed text that quotes neither the label nor the application
/// back.
const NO_VALID_APPLICATION_VERSION: &str = "No valid application version found.";

/// The sentence the service refuses a composition against an application it could
/// not find with: the store's own statement of that condition, which the
/// `composed_application_lookup` suite holds in place over the values a request
/// may carry.
const NO_SUCH_COMPOSED_APPLICATION: &str = eb::state::COMPOSE_MISSING_APPLICATION_MESSAGE;

/// The web tier, as a manifest's `EnvironmentTier` declares it.
const WEB_SERVER_TIER: Option<(&str, &str)> = Some((
    eb::state::TIER_NAME_WEB_SERVER,
    eb::state::TIER_TYPE_STANDARD,
));/// The worker tier, beside [`WEB_SERVER_TIER`].
const WORKER_TIER: Option<(&str, &str)> = Some((eb::state::TIER_NAME_WORKER, WORKER_TIER_TYPE));

/// One manifest a row uploads: the version label whose source bundle carries it,
/// the `EnvironmentName` it declares, the tier it declares (none where it is
/// `None`) and the links it declares as the manifest writes them.
type ManifestRow = (
    &'static str,
    &'static str,
    Option<(&'static str, &'static str)>,
    &'static [(&'static str, &'static str)],
);

/// One row of the table: the manifests it uploads, the labels the request
/// carries, the group it names, and the environment names the manifests ask for
/// — written out rather than recomputed, since what the row asserts is that an
/// environment exists under every one of them.
struct Row {
    case: &'static str,
    manifests: &'static [ManifestRow],
    group_name: Option<&'static str>,
    labels: &'static [&'static str],
    composed: &'static [&'static str],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one manifest naming a plain environment",
            manifests: &[("ce-v-solo", "ce-solo", None, &[])],
            group_name: None,
            labels: &["ce-v-solo"],
            composed: &["ce-solo"],
        },
        Row {
            case: "a two-tier manifest set whose names a group completes, linked to each other",
            manifests: &[
                (
                    "ce-v-front",
                    "ce-front+",
                    WEB_SERVER_TIER,
                    &[("WORKERQUEUE", "ce-worker+")],
                ),
                ("ce-v-worker", "ce-worker+", WORKER_TIER, &[]),
            ],
            group_name: Some("dev"),
            labels: &["ce-v-front", "ce-v-worker"],
            composed: &["ce-front-dev", "ce-worker-dev"],
        },
        Row {
            // The same two manifests under ANOTHER group compose another two
            // environments: the group completes the name, so one application
            // launched into two groups has two environments per manifest.
            case: "the same two manifests under another group",
            manifests: &[],
            group_name: Some("prod"),
            labels: &["ce-v-front", "ce-v-worker"],
            composed: &["ce-front-prod", "ce-worker-prod"],
        },
        Row {
            // Two mentions of one label name one source bundle, so they name one
            // environment and compose it once.
            case: "one label repeated, beside a group name the manifest needs none of",
            manifests: &[("ce-v-twice", "ce-twice", None, &[])],
            group_name: Some("dev"),
            labels: &["ce-v-twice", "ce-v-twice"],
            composed: &["ce-twice"],
        },
    ]
}

/// RULE: every one of those requests composes one environment per version label
/// whose manifest describes one, answers each one's description, and the account
/// then holds every one of them.
#[tokio::test]
async fn a_composition_creates_one_environment_per_version_label() {
    // ONE emulator for the whole table: the rows compose distinct environments,
    // and the last row asserts the account holds every one of them together.
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, "the table's application").await;
    let stack = SOLUTION_STACK.as_str().to_string();
    let mut every_composed: Vec<String> = Vec::new();

    for row in rows() {
        let case = row.case;
        for (version_label, manifest_name, tier, links) in row.manifests {
            given_version(
                &emulator,
                case,
                version_label,
                &[(
                    "env.yaml",
                    &manifest(manifest_name, Some(&stack), *tier, &[], links),
                )],
            )
            .await;
        }

        let composed = compose(&emulator, row.group_name, row.labels).await;
        assert_eq!(
            composed.status, 200,
            "case {case:?}: expected HTTP 200 from ComposeEnvironments, got {} and body {}",
            composed.status, composed.body
        );
        assert_eq!(
            composed_environment_names(&composed),
            row.composed,
            "case {case:?}: expected the composed environments {:?}, got {:?} and body {}",
            row.composed,
            composed_environment_names(&composed),
            composed.body
        );
        assert!(
            !reports(&composed.body, "NextToken"),
            "case {case:?}: every composed environment is in the one list, so no continuation \
             token may be reported, got body {}",
            composed.body
        );

        // And the environments are REAL: each one is reported by a read, under the
        // name its manifest asked for, and settles in the status every launch of
        // this service settles in.
        for name in row.composed {
            wait_for_status(&emulator, case, name, eb::state::STATUS_READY).await;
            every_composed.push((*name).to_string());
        }
        let params: Vec<(String, String)> = row
            .composed
            .iter()
            .enumerate()
            .map(|(index, name)| {
                (
                    format!("EnvironmentNames.member.{}", index + 1),
                    (*name).to_string(),
                )
            })
            .chain([("IncludeDeleted".to_string(), "false".to_string())])
            .collect();
        let params: Vec<(&str, &str)> = params
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let described = emulator.call("DescribeEnvironments", &params).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: expected 200 from DescribeEnvironments, got {} and body {}",
            described.status, described.body
        );
        let mut found = composed_environment_names(&described);
        found.sort();
        let mut expected: Vec<String> =
            row.composed.iter().map(|name| (*name).to_string()).collect();
        expected.sort();
        assert_eq!(
            found, expected,
            "case {case:?}: expected the read to report {expected:?}, got {found:?} and body {}",
            described.body
        );
    }

    // Every environment every row composed belongs to the one application, which
    // is what the group is: components of a single application.
    let (environments, described) =
        described_environments(&emulator, "the application's environments").await;
    every_composed.sort();
    let mut held: Vec<String> = environments
        .iter()
        .map(|environment| {
            environment
                .value("EnvironmentName")
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    held.sort();
    assert_eq!(
        held, every_composed,
        "case \"the application's environments\": expected {every_composed:?}, got {held:?} and \
         body {}",
        described.body
    );
}

/// RULE: a version label a composition can take no environment out of is
/// REFUSED, and the call composes no environment for the labels beside it.
///
/// Two refusals, each for its own condition: a label that names no version the
/// composition could read a manifest from — one no version of the application
/// carries, one of a version of another application, one of a version whose
/// bundle carries no manifest naming an environment — and a label of a version
/// the account holds whose PRE-PROCESSING has not succeeded, which carries no
/// validated configuration and is the configuration refusal. The rows span both,
/// plus an application the account does not hold.
#[tokio::test]
async fn a_label_that_describes_no_environment_is_refused() {
    let case = "the refusal table";
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, case).await;
    let stack = SOLUTION_STACK.as_str().to_string();
    given_version(
        &emulator,
        case,
        "ce-v-good",
        &[("env.yaml", &manifest("ce-good", Some(&stack), None, &[], &[]))],
    )
    .await;
    // A version whose bundle pre-processing PASSED and that carries no manifest:
    // a bundle with neither an `env.yaml` nor an `.ebextensions` file carries
    // nothing pre-processing validates, so it is `Processed` and names no
    // environment all the same.
    given_version(
        &emulator,
        case,
        "ce-v-nomanifest",
        &[("application.py", b"print('served')\n")],
    )
    .await;
    given_sampled_version(&emulator, case, "ce-v-raw").await;

    // Another application of the account, holding no version at all: a label of
    // the FIRST application names no version of this one.
    let other_application = "composed-other-app";
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", other_application)])
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateApplication, got {} and body {}",
        created.status, created.body
    );

    // (case, the application the request names, the labels it carries, the code
    // and the message it is refused with)
    let unprocessed = eb::state::unprocessed_version_refusal(
        "ce-v-raw",
        eb::state::VERSION_STATUS_UNPROCESSED,
    );
    let rows: [(&str, &str, &[&str], &str, &str); 5] = [
        (
            "a label no version of the application carries",
            APPLICATION,
            &["ce-v-never"],
            "MissingParameter",
            NO_VALID_APPLICATION_VERSION,
        ),
        (
            "a label of a processed version whose bundle carries no manifest",
            APPLICATION,
            &["ce-v-nomanifest"],
            "MissingParameter",
            NO_VALID_APPLICATION_VERSION,
        ),
        (
            "a resolvable label beside one that names no version",
            APPLICATION,
            &["ce-v-good", "ce-v-never"],
            "MissingParameter",
            NO_VALID_APPLICATION_VERSION,
        ),
        (
            "a label of a version of another application",
            other_application,
            &["ce-v-good"],
            "MissingParameter",
            NO_VALID_APPLICATION_VERSION,
        ),
        (
            "a label of a version nothing pre-processed",
            APPLICATION,
            &["ce-v-raw"],
            "ConfigurationValidationException",
            unprocessed.as_str(),
        ),
    ];
    for (row, application_name, labels, code, message) in rows {
        let refused = compose_for(&emulator, application_name, Some("dev"), labels).await;
        assert_eq!(
            refused.status, 400,
            "case {row:?}: expected HTTP 400, got {} and body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            code,
            "case {row:?}: expected {code}, got body {}",
            refused.body
        );
        assert_eq!(
            refused.error_message(),
            message,
            "case {row:?}: expected {message:?}, got {:?}",
            refused.error_message()
        );
        // Nothing was composed, for the refused label or for the resolvable one
        // beside it.
        let (environments, described) = described_environments(&emulator, row).await;
        assert!(
            environments.is_empty(),
            "case {row:?}: a refused composition composes nothing, got body {}",
            described.body
        );
    }

    // An application the account does not hold names none of the source bundles a
    // composition reads, which is the service's own statement about the
    // application rather than about a version.
    let unknown = compose_for(&emulator, "composed-no-such-app", None, &["ce-v-good"]).await;
    assert_eq!(
        unknown.error_code(),
        "MissingParameter",
        "case \"an application the account does not hold\": expected MissingParameter, got \
         body {}",
        unknown.body
    );
    assert_eq!(
        unknown.error_message(),
        NO_SUCH_COMPOSED_APPLICATION,
        "case \"an application the account does not hold\": expected \
         {NO_SUCH_COMPOSED_APPLICATION:?}, got {:?}",
        unknown.error_message()
    );

    // A request naming more version labels than the account may hold
    // environments asks for more environments than its limit admits, and is
    // refused for that before any source bundle is read.
    let many: Vec<String> = (0..=eb::state::MAX_ENVIRONMENTS)
        .map(|index| format!("ce-v-many-{index}"))
        .collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let refused = compose(&emulator, None, &many).await;
    assert_eq!(
        refused.error_code(),
        "TooManyEnvironmentsException",
        "case \"more labels than the environment limit\": expected \
         TooManyEnvironmentsException, got body {}",
        refused.body
    );

    // The CONTROL: the resolvable label on its own composes its environment, so
    // the rows above are refused for the label that describes nothing and not for
    // the call.
    let composed = compose(&emulator, Some("dev"), &["ce-v-good"]).await;
    assert_eq!(
        composed_environment_names(&composed),
        vec!["ce-good".to_string()],
        "case \"the control\": expected the one composed environment, got body {}",
        composed.body
    );
}

/// An environment manifest that associates NO IAM instance profile with its
/// environment's instances: everything the shared writer puts in one except the
/// `OptionSettings` mapping, which is where that profile is named.
fn manifest_without_instance_profile(environment_name: &str, solution_stack: &str) -> Vec<u8> {
    format!(
        "AWSConfigurationTemplateVersion: 1.1.0.0\nEnvironmentName: {environment_name}\n\
         SolutionStack: {solution_stack}\n"
    )
    .into_bytes()
}

/// RULE: a composed launch is configured by its manifest and nothing else, so a
/// manifest that associates no IAM instance profile with its instances leaves a
/// launch that cannot be provisioned. That is not the call's answer — the
/// environment is composed and reported — but it carries the service's own
/// statement of the missing profile as an `ERROR` event and reaches its terminal
/// status instead of `Ready`.
#[tokio::test]
async fn a_manifest_that_associates_no_instance_profile_cannot_be_provisioned() {
    let case = "a manifest with no instance profile";
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, case).await;
    let stack = SOLUTION_STACK.as_str().to_string();
    given_version(
        &emulator,
        case,
        "ce-v-noprofile",
        &[(
            "env.yaml",
            &manifest_without_instance_profile("ce-noprofile", &stack),
        )],
    )
    .await;

    let composed = compose(&emulator, None, &["ce-v-noprofile"]).await;
    assert_eq!(
        composed_environment_names(&composed),
        vec!["ce-noprofile".to_string()],
        "case {case:?}: expected the environment to be composed, got body {}",
        composed.body
    );
    // The launch nothing could provision ends in its terminal status …
    wait_for_status(
        &emulator,
        case,
        "ce-noprofile",
        eb::state::STATUS_TERMINATED,
    )
    .await;
    // … and the event stream says WHY, in the service's own statement of the
    // profile a launch must have. The reader hands back the XML as written, so
    // the apostrophes the sentence quotes the option name with are compared in
    // their escaped spelling.
    let events = emulator
        .call(
            "DescribeEvents",
            &[
                ("ApplicationName", APPLICATION),
                ("EnvironmentName", "ce-noprofile"),
            ],
        )
        .await;
    let messages: Vec<String> = events
        .values_at("Events/member/Message")
        .iter()
        .map(|message| message.replace("&apos;", "'"))
        .collect();
    let diagnosis = eb::state::missing_instance_profile_diagnosis();
    assert!(
        messages.contains(&diagnosis),
        "case {case:?}: expected the log to carry {diagnosis:?}, got {messages:?}"
    );
}

/// RULE, through what a client reads next: the composition records the activity
/// of every environment it launched, so the application's event log names each of
/// them.
#[tokio::test]
async fn a_composition_records_an_event_for_every_environment_it_composed() {
    let case = "a two-tier manifest set";
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, case).await;
    let stack = SOLUTION_STACK.as_str().to_string();
    given_version(
        &emulator,
        case,
        "ce-ev-front",
        &[(
            "env.yaml",
            &manifest(
                "ce-ev-front+",
                Some(&stack),
                WEB_SERVER_TIER,
                &[],
                &[("WORKERQUEUE", "ce-ev-worker+")],
            ),
        )],
    )
    .await;
    given_version(
        &emulator,
        case,
        "ce-ev-worker",
        &[(
            "env.yaml",
            &manifest("ce-ev-worker+", Some(&stack), WORKER_TIER, &[], &[]),
        )],
    )
    .await;

    let before = environment_events(&emulator, case).await;
    assert!(
        before.is_empty(),
        "case {case:?}: no environment exists yet to record an event for, got {before:?}"
    );
    let composed = compose(&emulator, Some("dev"), &["ce-ev-front", "ce-ev-worker"]).await;
    assert_eq!(
        composed.status, 200,
        "case {case:?}: expected HTTP 200 from ComposeEnvironments, got {} and body {}",
        composed.status, composed.body
    );
    for name in ["ce-ev-front-dev", "ce-ev-worker-dev"] {
        wait_for_status(&emulator, case, name, eb::state::STATUS_READY).await;
    }
    let after = environment_events(&emulator, case).await;
    for name in ["ce-ev-front-dev", "ce-ev-worker-dev"] {
        assert!(
            after.iter().any(|named| named == name),
            "case {case:?}: expected the log to carry an event of {name:?}, got {after:?}"
        );
    }
}

/// The environments the application's event log names: an event an environment
/// of this application produced carries that environment's name.
async fn environment_events(emulator: &Emulator, case: &str) -> Vec<String> {
    let events = emulator
        .call("DescribeEvents", &[("ApplicationName", APPLICATION)])
        .await;
    assert_eq!(
        events.status, 200,
        "case {case:?}: expected 200 from DescribeEvents, got {} and body {}",
        events.status, events.body
    );
    events
        .values_at("Events/member/EnvironmentName")
        .iter()
        .map(|name| (*name).to_string())
        .collect()
}
