// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests that pin the identity a `ListWorkflowBuildVersions` entry states
//! about itself to the ENTRY rather than to the request that reached it.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, this service's front door and the handlers — so what is asserted is what a
//! signed AWS SDK request observes. The harness (the mounted emulator, the signed call, the
//! create and the one-page read) is this listing's own, shared from
//! `workflow_summary_identity_tags.rs` rather than repeated.
//!
//! The rule under test: for EVERY entry a build-version listing reports, the entry's `tags`
//! map carries the resource's own tags plus this service's statement of that entry's identity
//! — `resourceArn`, the ARN of the very build version the entry stands for, and `internalId`,
//! the opaque identifier the service assigned that build version when it was created. Both are
//! properties of the entry, so neither depends on which reference reached it nor on how many
//! build versions the name+version pair has accumulated by then.
//!
//! What `workflow_summary_identity_tags.rs` spans — the stage, the caller's tags, paging — is
//! not repeated here. These rows span the two dimensions it leaves open:
//!
//! * the FORM of the reference the listing was reached through: an exact version, a patch
//!   wildcard, a minor wildcard, a fully wildcard version, and no reference at all ("The
//!   version segments can contain wildcards (x) to match multiple versions of the workflow. If
//!   you don't specify an ARN, the response lists build versions for all of the workflows in
//!   your account" — the modelled `workflowVersionArn`'s own documentation);
//! * the ACCUMULATION of build versions under one name+semanticVersion pair, listed again
//!   after each create.
//!
//! Both keys are ones the modelled `TagKey` admits (`len 1..128`, pattern
//! `^(?!aws:)[a-zA-Z0-9\s_.:/=+\-@]*$`) and each entry's `arn` is a `WorkflowBuildVersionArn`,
//! whose pattern ends in `/[0-9]+\.[0-9]+\.[0-9]+/[0-9]+` — the build number this emulator
//! assigned (`smithy_query(query="shape",shape="WorkflowSummary,TagMap",model_path="services/service-com-amazonaws-imagebuilder-imagebuilder/smithy-model/com-amazonaws-imagebuilder-imagebuilder.json")`).

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::workflow_summary_identity_tags::{
    emulator, given_workflow, listed, listed_arn, version_arn, INTERNAL_ID_TAG, RESOURCE_ARN_TAG,
};

/// The tags every create here carries, so each entry reports a caller tag beside the two the
/// service states.
fn created_tags() -> Value {
    json!({ "suite": "per-reference" })
}

/// One tag of a listed entry, as the listing reports it.
fn tag(case: &str, entry: &Value, key: &str) -> String {
    entry
        .pointer(&format!("/tags/{key}"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the entry to carry the tag {key:?}, got {entry}")
        })
        .to_string()
}

/// Every entry one listing reports, walked to the end of its pages so a row's assertion is
/// about the whole listing rather than about its first page.
async fn listed_everything(router: &MultiServiceRouter, case: &str, body: &Value) -> Vec<Value> {
    let mut collected: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut page_body = body.clone();
        if let Some(token) = token.as_deref() {
            page_body["nextToken"] = json!(token);
        }
        let (entries, next) = listed(router, case, &page_body).await;
        collected.extend(entries);
        token = next;
        if token.is_none() {
            break;
        }
        assert!(
            collected.len() < 64,
            "case {case:?}: the listing kept answering a token past {} entries",
            collected.len()
        );
    }
    collected
}

/// The identity each entry of `entries` states, keyed by the entry's own ARN: the `resourceArn`
/// tag is asserted to BE that ARN, the `internalId` tag to be a non-empty value, and the
/// caller's tag to have survived both.
fn asserted_identities(case: &str, entries: &[Value]) -> BTreeMap<String, String> {
    let mut identities: BTreeMap<String, String> = BTreeMap::new();
    for entry in entries {
        let arn = listed_arn(case, entry);
        let reported = tag(case, entry, RESOURCE_ARN_TAG);
        assert_eq!(
            reported, arn,
            "case {case:?}: expected the {RESOURCE_ARN_TAG:?} tag to be the entry's own arn \
             ({arn:?}), got {reported:?}"
        );
        let internal_id = tag(case, entry, INTERNAL_ID_TAG);
        assert!(
            !internal_id.is_empty(),
            "case {case:?}: expected a non-empty {INTERNAL_ID_TAG:?} tag for {arn:?}, got \
             {internal_id:?}"
        );
        let suite = tag(case, entry, "suite");
        assert_eq!(
            suite, "per-reference",
            "case {case:?}: expected the create's tag kept on {arn:?}, got {suite:?}"
        );
        let clash = identities.insert(arn.clone(), internal_id);
        assert!(
            clash.is_none(),
            "case {case:?}: expected one entry per build version, but {arn:?} was reported twice"
        );
    }
    identities
}

/// What one workflow the inventory below holds: its name, stage, version and how many build
/// versions of that name+version pair the creates mint.
struct Created<'row> {
    name: &'row str,
    workflow_type: &'row str,
    version: &'row str,
    builds: usize,
}

/// One reference form, and the build versions it must reach.
struct Reference<'row> {
    case: &'row str,
    /// The `workflowVersionArn` the listing is asked with, as (stage, name, version pattern),
    /// or `None` for a request that names no reference at all.
    reference: Option<(&'row str, &'row str, &'row str)>,
    /// Which of the created build versions the reference reaches, as (stage, name, version).
    reaches: &'row [(&'row str, &'row str, &'row str)],
}

#[tokio::test]
async fn every_reference_form_states_the_same_identity_for_the_entries_it_reaches() {
    let inventory = [
        Created {
            name: "per-ref-build",
            workflow_type: "BUILD",
            version: "1.0.0",
            builds: 2,
        },
        Created {
            name: "per-ref-build",
            workflow_type: "BUILD",
            version: "1.1.0",
            builds: 1,
        },
        Created {
            name: "per-ref-test",
            workflow_type: "TEST",
            version: "1.0.0",
            builds: 2,
        },
        Created {
            name: "per-ref-distribution",
            workflow_type: "DISTRIBUTION",
            version: "2.3.4",
            builds: 1,
        },
    ];

    let router = emulator();
    let case = "the inventory the reference rows list";
    let tags = created_tags();
    // Which build version ARNs each (stage, name, version) triple minted, so a row names the
    // resources it reaches rather than an ARN literal.
    let mut minted: BTreeMap<(String, String, String), Vec<String>> = BTreeMap::new();
    // Two creates of one name+version pair have to differ in their configuration, and the
    // harness names the step the document declares after the client token, so each create takes
    // a token of its own.
    let mut creates = 0usize;
    for created in &inventory {
        let stage = created.workflow_type.to_lowercase();
        for _ in 1..=created.builds {
            creates += 1;
            let arn = given_workflow(
                &router,
                case,
                created.name,
                created.workflow_type,
                created.version,
                Some(&tags),
                &format!("per-ref-create-{creates}"),
            )
            .await;
            minted
                .entry((
                    stage.clone(),
                    created.name.to_string(),
                    created.version.to_string(),
                ))
                .or_default()
                .push(arn);
        }
    }

    // The identity of every build version, read off the listing that names no reference at
    // all. Every row below is compared against this, so what a row checks is that the entry's
    // identity does not depend on the reference that reached it.
    let everything = listed_everything(&router, case, &json!({})).await;
    let baseline = asserted_identities(case, &everything);
    let total: usize = inventory.iter().map(|created| created.builds).sum();
    assert_eq!(
        baseline.len(),
        total,
        "case {case:?}: expected the {total} created build version(s) listed, got {baseline:?}"
    );

    let rows = [
        Reference {
            case: "an exact version of a build workflow holding two build versions",
            reference: Some(("build", "per-ref-build", "1.0.0")),
            reaches: &[("build", "per-ref-build", "1.0.0")],
        },
        Reference {
            case: "a patch wildcard, which reaches that same version",
            reference: Some(("build", "per-ref-build", "1.0.x")),
            reaches: &[("build", "per-ref-build", "1.0.0")],
        },
        Reference {
            case: "a minor wildcard, which reaches both versions of the name",
            reference: Some(("build", "per-ref-build", "1.x.x")),
            reaches: &[
                ("build", "per-ref-build", "1.0.0"),
                ("build", "per-ref-build", "1.1.0"),
            ],
        },
        Reference {
            case: "a fully wildcard version of a test workflow",
            reference: Some(("test", "per-ref-test", "x.x.x")),
            reaches: &[("test", "per-ref-test", "1.0.0")],
        },
        Reference {
            case: "an exact version of a test workflow holding two build versions",
            reference: Some(("test", "per-ref-test", "1.0.0")),
            reaches: &[("test", "per-ref-test", "1.0.0")],
        },
        Reference {
            case: "an exact version of a distribution workflow holding one build version",
            reference: Some(("distribution", "per-ref-distribution", "2.3.4")),
            reaches: &[("distribution", "per-ref-distribution", "2.3.4")],
        },
        Reference {
            case: "no reference at all, which reaches every workflow of the Region",
            reference: None,
            reaches: &[
                ("build", "per-ref-build", "1.0.0"),
                ("build", "per-ref-build", "1.1.0"),
                ("test", "per-ref-test", "1.0.0"),
                ("distribution", "per-ref-distribution", "2.3.4"),
            ],
        },
    ];

    for row in &rows {
        let body = match row.reference {
            None => json!({}),
            Some((stage, name, version)) => {
                json!({ "workflowVersionArn": version_arn(stage, name, version) })
            }
        };
        let entries = listed_everything(&router, row.case, &body).await;
        let reported = asserted_identities(row.case, &entries);

        let mut expected: Vec<String> = Vec::new();
        for (stage, name, version) in row.reaches {
            let key = (
                (*stage).to_string(),
                (*name).to_string(),
                (*version).to_string(),
            );
            expected.extend(
                minted
                    .get(&key)
                    .unwrap_or_else(|| panic!("case {:?}: nothing created for {key:?}", row.case))
                    .clone(),
            );
        }
        expected.sort();
        let listed_arns: Vec<String> = reported.keys().cloned().collect();
        assert_eq!(
            listed_arns, expected,
            "case {:?}: expected the reference to reach {expected:?}, got {listed_arns:?}",
            row.case
        );

        for (arn, internal_id) in &reported {
            let from_baseline = baseline.get(arn).unwrap_or_else(|| {
                panic!(
                    "case {:?}: the entry {arn:?} was not among the build versions created",
                    row.case
                )
            });
            assert_eq!(
                internal_id, from_baseline,
                "case {:?}: the identity belongs to the build version, so {arn:?} must keep \
                 stating {from_baseline:?} whichever reference reached it, got {internal_id:?}",
                row.case
            );
        }
    }
}

/// How many build versions of one name+semanticVersion pair the accumulation case mints. More
/// than the two the fixtures hold, so the case spans a count no recording fixed.
const ACCUMULATED_BUILDS: usize = 4;

#[tokio::test]
async fn an_accumulating_build_version_states_its_own_number_and_identifier() {
    let case = "four build versions of one test workflow, listed again after each create";
    let router = emulator();
    let name = "per-ref-accumulating";
    let version = "1.0.0";
    let tags = created_tags();
    let reference = json!({ "workflowVersionArn": version_arn("test", name, version) });

    let mut minted: Vec<String> = Vec::new();
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for build in 1..=ACCUMULATED_BUILDS {
        let arn = given_workflow(
            &router,
            case,
            name,
            "TEST",
            version,
            Some(&tags),
            &format!("per-ref-accumulating-{build}"),
        )
        .await;
        minted.push(arn);

        let entries = listed_everything(&router, case, &reference).await;
        let reported = asserted_identities(case, &entries);
        let mut expected = minted.clone();
        expected.sort();
        let listed_arns: Vec<String> = reported.keys().cloned().collect();
        assert_eq!(
            listed_arns, expected,
            "case {case:?}: after {build} create(s) expected {expected:?}, got {listed_arns:?}"
        );

        // Each entry stands for one build, so its ARN — and therefore the ARN it states in its
        // own tags — ends in that build's number, and the numbers run from the first one.
        let numbers: Vec<String> = (1..=build)
            .map(|number| format!("{version}/{number}"))
            .collect();
        for (index, arn) in listed_arns.iter().enumerate() {
            let suffix = &numbers[index];
            assert!(
                arn.ends_with(suffix.as_str()),
                "case {case:?}: expected the entry {index} of {build} to be build version \
                 {suffix:?}, got {arn:?}"
            );
        }

        // An identifier belongs to its build version: a create of the next one leaves every
        // earlier entry stating the identifier it already stated, and takes one of its own.
        for (arn, internal_id) in &reported {
            match seen.get(arn) {
                Some(earlier) => assert_eq!(
                    internal_id, earlier,
                    "case {case:?}: expected {arn:?} to keep stating {earlier:?} after {build} \
                     create(s), got {internal_id:?}"
                ),
                None => {
                    let clash = seen
                        .iter()
                        .find(|(_, other)| *other == internal_id)
                        .map(|(other, _)| other.clone());
                    assert!(
                        clash.is_none(),
                        "case {case:?}: expected {arn:?} to state an identifier of its own, but \
                         {internal_id:?} is already stated by {clash:?}"
                    );
                }
            }
            seen.insert(arn.clone(), internal_id.clone());
        }
    }
    assert_eq!(
        seen.len(),
        ACCUMULATED_BUILDS,
        "case {case:?}: expected one identifier per build version, got {seen:?}"
    );
}
