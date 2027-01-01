// SPDX-License-Identifier: CC0-1.0

//! `ComposeEnvironments` composes NO environment of a GROUP, driven end to end
//! over the service's awsQuery HTTP surface.
//!
//! The rule under test: `ComposeEnvironmentsMessage$GroupName` is "the name of
//! the group to which the TARGET ENVIRONMENTS belong. Specify a group name only
//! if the environment name defined in each target environment's manifest ends
//! with a + (plus) character", so the environments of a group are exactly the
//! ones a request names a group for and the ones a manifest declares through the
//! placeholder that group completes. Elastic Beanstalk no longer creates or
//! updates those: such a call is SERVED — `200`, since the operation models no
//! error for it (`InsufficientPrivilegesException`/403 and
//! `TooManyEnvironmentsException`/400 are its only modelled failures, neither of
//! which a well-formed call naming processed versions meets) — and it answers an
//! EMPTY `Environments` list, leaving the account holding no environment the
//! manifests named. A composition out of manifests that each name a COMPLETE
//! environment, with no group, still composes one environment per manifest:
//! that is this suite's control, and the `composed_environments` suite's rule.
//!
//! The rows span what makes a call a grouped one: a request naming a group
//! beside manifests that name complete environments, manifests declaring the
//! group placeholder with a group naming them, the same manifests under another
//! group, a placeholder-declaring manifest with no group at all, a one-manifest
//! call, and a two-tier linked manifest set — plus the ungrouped control, so a
//! call that composes nothing cannot pass as working by composing nothing for
//! everybody.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness (the router, the form
//! encoder, the XML reader and the polls) is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, described_environments, given_application, given_version,
    manifest, WORKER_TIER_TYPE,
};
use crate::harness::{Answer, Emulator, SOLUTION_STACK};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The web tier and the worker tier, as a manifest's `EnvironmentTier` declares
/// them (`EnvironmentTier$Name`: "for Standard-mode EC2-based web server —
/// `WebServer`", "for Standard-mode EC2-based backend application with Amazon SQS
/// — `Worker`").
const WEB_SERVER_TIER: Option<(&str, &str)> = Some((
    eb::state::TIER_NAME_WEB_SERVER,
    eb::state::TIER_TYPE_STANDARD,
));
/// See [`WEB_SERVER_TIER`].
const WORKER_TIER: Option<(&str, &str)> = Some((eb::state::TIER_NAME_WORKER, WORKER_TIER_TYPE));

/// One manifest a row uploads: the version label whose source bundle carries it,
/// the `EnvironmentName` it declares, the tier it declares and the links it
/// declares, as the manifest writes them.
type ManifestRow = (
    &'static str,
    &'static str,
    Option<(&'static str, &'static str)>,
    &'static [(&'static str, &'static str)],
);

/// One row of the table: the manifests it uploads, the group the request names,
/// the labels it carries, the environment names those manifests would ask for,
/// and which of them the call composes — empty for every grouped row, since the
/// environments of a group are composed by nothing.
struct Row {
    case: &'static str,
    manifests: &'static [ManifestRow],
    group_name: Option<&'static str>,
    labels: &'static [&'static str],
    named: &'static [&'static str],
    composed: &'static [&'static str],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The control: no group, and every manifest names a complete
            // environment — the manifest path the service still composes.
            case: "the control: no group, complete environment names",
            manifests: &[
                ("cgw-v-kept", "cgw-kept", WEB_SERVER_TIER, &[]),
                ("cgw-v-held", "cgw-held", WORKER_TIER, &[]),
            ],
            group_name: None,
            labels: &["cgw-v-kept", "cgw-v-held"],
            named: &["cgw-kept", "cgw-held"],
            composed: &["cgw-kept", "cgw-held"],
        },
        Row {
            case: "a group named beside complete environment names",
            manifests: &[("cgw-v-plain", "cgw-plain", None, &[])],
            group_name: Some("dev"),
            labels: &["cgw-v-plain"],
            named: &["cgw-plain"],
            composed: &[],
        },
        Row {
            case: "one manifest declaring the group placeholder, under its group",
            manifests: &[("cgw-v-solo", "cgw-solo+", None, &[])],
            group_name: Some("dev"),
            labels: &["cgw-v-solo"],
            named: &["cgw-solo-dev"],
            composed: &[],
        },
        Row {
            // The same manifest under ANOTHER group asks for another name, and
            // that environment is composed by nothing either.
            case: "the same manifest under another group",
            manifests: &[],
            group_name: Some("prod"),
            labels: &["cgw-v-solo"],
            named: &["cgw-solo-prod"],
            composed: &[],
        },
        Row {
            // A manifest declaring the placeholder names an environment of a
            // group whatever the request says, so a call naming no group
            // composes it no more than a grouped one does.
            case: "a manifest declaring the group placeholder, with no group named",
            manifests: &[],
            group_name: None,
            labels: &["cgw-v-solo"],
            named: &["cgw-solo"],
            composed: &[],
        },
        Row {
            // The two-tier, linked manifest set a client composes a group from:
            // a web-server component linked to a worker one, both named through
            // the placeholder.
            case: "a two-tier linked manifest set under its group",
            manifests: &[
                (
                    "cgw-v-front",
                    "cgw-front+",
                    WEB_SERVER_TIER,
                    &[("WORKERQUEUE", "cgw-worker+")],
                ),
                ("cgw-v-worker", "cgw-worker+", WORKER_TIER, &[]),
            ],
            group_name: Some("dev"),
            labels: &["cgw-v-front", "cgw-v-worker"],
            named: &["cgw-front-dev", "cgw-worker-dev"],
            composed: &[],
        },
        Row {
            // A grouped call beside a manifest naming a complete environment:
            // the group makes every one of its target environments one nothing
            // composes, so the complete name is not composed either.
            case: "a grouped call mixing a placeholder name and a complete one",
            manifests: &[
                ("cgw-v-mixed-a", "cgw-mixed-a+", None, &[]),
                ("cgw-v-mixed-b", "cgw-mixed-b", None, &[]),
            ],
            group_name: Some("dev"),
            labels: &["cgw-v-mixed-a", "cgw-v-mixed-b"],
            named: &["cgw-mixed-a-dev", "cgw-mixed-b"],
            composed: &[],
        },
    ]
}

/// What `DescribeEnvironments` reports for `names`, deleted environments
/// included — so a name nothing answers to is reported as nothing rather than as
/// something merely filtered out.
async fn described_by_names(emulator: &Emulator, case: &str, names: &[&str]) -> Answer {
    let params: Vec<(String, String)> = names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            (
                format!("EnvironmentNames.member.{}", index + 1),
                (*name).to_string(),
            )
        })
        .chain([("IncludeDeleted".to_string(), "true".to_string())])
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
    described
}

/// RULE: every grouped composition is served `200` with an empty `Environments`
/// list and leaves the names its manifests asked for standing for nobody, while
/// the ungrouped control composes one environment per manifest.
#[tokio::test]
async fn a_grouped_composition_composes_no_environment() {
    // ONE emulator for the whole table: the last assertion is that the account
    // holds exactly what the control composed and nothing the grouped rows named.
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, "the table's application").await;
    let stack = SOLUTION_STACK.as_str().to_string();
    let mut composed_so_far: Vec<String> = Vec::new();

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
            "case {case:?}: a well-formed composition is served, expected HTTP 200, got {} and \
             body {}",
            composed.status, composed.body
        );
        let answered = composed_environment_names(&composed);
        assert_eq!(
            answered,
            row.composed.to_vec(),
            "case {case:?}: expected the composed environments {:?}, got {answered:?} and body {}",
            row.composed,
            composed.body
        );

        // And the account holds an environment under exactly the names the call
        // composed: a name a grouped call named answers to nothing at all.
        let after = described_by_names(&emulator, case, row.named).await;
        let mut held = composed_environment_names(&after);
        held.sort();
        let mut expected: Vec<String> =
            row.composed.iter().map(|name| (*name).to_string()).collect();
        expected.sort();
        assert_eq!(
            held, expected,
            "case {case:?}: expected the account to hold {expected:?} of the names {:?}, got \
             {held:?} and body {}",
            row.named, after.body
        );
        composed_so_far.extend(expected);
    }

    // Over the whole table: the application holds what the control composed and
    // nothing else, so no grouped row left an environment behind.
    let (_environments, described) =
        described_environments(&emulator, "the application's environments").await;
    let mut held = composed_environment_names(&described);
    held.sort();
    composed_so_far.sort();
    assert_eq!(
        held, composed_so_far,
        "case \"the application's environments\": expected the application to hold only the \
         environments the ungrouped control composed, got body {}",
        described.body
    );
}
