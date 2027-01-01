// SPDX-License-Identifier: CC0-1.0

//! The CENSUS of the members this service's date-time wire form governs, read against the
//! model that declares them — and the form the member only a NESTED structure reports goes
//! out in.
//!
//! The rule under test: where this crate enumerates the members a service-wide wire-form
//! rule governs, the enumeration is the set of members the MODEL gives that wire form —
//! nothing the model declares is left out of it, and no name the model declares no such
//! member under is kept in it — and every one of those members is serialized in that form
//! wherever it sits in a response document, inside a nested structure included. A
//! maintainer reads an enumeration that claims to be every member as the REACH of the
//! rule; one that under-counts tells that reader some of the instants this service reports
//! are governed by something else.
//!
//! The rows of the census table are the places this crate states that enumeration — the
//! module that owns the rule, in prose, and the table the wire-form suite drives every
//! reader with, in code — so they differ along how the names are written. Both are checked
//! against the member set read off `smithy-model/` rather than against a list repeated
//! here, so a member the model adds later cannot stay out of either of them.
//!
//! The rows of the wire-form table are teams carrying a requested version, the only state
//! in which a team read reports `PendingUpdate`: the one structure of this model that
//! carries a `date-time` member no response reports as a member of its own. They differ
//! along what the requested change names (a description, an approval strategy, an approver
//! set), how many approvers the team has and how many approver records the requested
//! version holds, so every nesting depth this document puts an instant at is asserted: a
//! member of the response, a member of a listed element, a member of a nested structure,
//! and a member of an element listed inside a nested structure.
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts, so the route, the URI label, the JSON envelope and
//! the HTTP status are all exercised.

use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_sessions::create_described_team;
use crate::approval_team_lifecycle::{text, Harness};
use crate::identity_source_in_use_by_pending_update::wait_until_team_is_active;
use crate::pending_team_update::{approver_member, postpone_approval, with_pending_update};
use crate::policy_document_bytes_and_millisecond_instants::{stored_millis, template_millis};
use crate::published_catalog_and_iso_timestamps::date_time_members;
use crate::resource_arn_existence_membership::{model, shapes, source_of};

/// The Smithy trait that fixes a timestamp's wire form.
const TIMESTAMP_FORMAT_TRAIT: &str = "smithy.api#timestampFormat";

/// The wire form this census is about, the value that trait carries in this model.
const DATE_TIME: &str = "date-time";

/// The module that owns the rule, and the sentence it states its enumeration after.
const RULE_MODULE: &str = "src/service/iso_timestamps.rs";
const PROSE_CENSUS_SENTENCE: &str = "every timestamp member of every shape of this service";

/// The suite that drives every reader with the same enumeration, and the declaration it
/// states it as.
const WIRE_FORM_SUITE: &str = "tests/all/published_catalog_and_iso_timestamps.rs";
const TABLE_CENSUS_DECLARATION: &str = "const DATE_TIME_MEMBERS";

/// Whether a shape or member declaration carries the date-time wire form.
fn carries_date_time(declaration: &Value) -> bool {
    declaration
        .get("traits")
        .and_then(|traits| traits.get(TIMESTAMP_FORMAT_TRAIT))
        .and_then(Value::as_str)
        == Some(DATE_TIME)
}

/// The shape ids of every timestamp shape this model declares, and of the ones among them
/// that carry the date-time form.
fn timestamp_shapes(model: &Value) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut every = BTreeSet::new();
    let mut date_time = BTreeSet::new();
    for (id, shape) in shapes(model) {
        if shape.get("type").and_then(Value::as_str) != Some("timestamp") {
            continue;
        }
        every.insert(id.clone());
        if carries_date_time(shape) {
            date_time.insert(id.clone());
        }
    }
    (every, date_time)
}

/// Every member name this model gives the date-time wire form: a member whose target is a
/// timestamp shape carrying it, or whose own declaration carries it.
fn date_time_member_names(model: &Value) -> BTreeSet<String> {
    let (_, date_time_shapes) = timestamp_shapes(model);
    let mut members = BTreeSet::new();
    for shape in shapes(model).values() {
        let Some(declared) = shape.get("members").and_then(Value::as_object) else {
            continue;
        };
        for (name, member) in declared {
            let target = member.get("target").and_then(Value::as_str).unwrap_or_default();
            if date_time_shapes.contains(target) || carries_date_time(member) {
                members.insert(name.clone());
            }
        }
    }
    members
}

/// The tokens a doc paragraph backquotes.
fn backquoted(paragraph: &str) -> BTreeSet<String> {
    paragraph
        .split('`')
        .skip(1)
        .step_by(2)
        .map(ToString::to_string)
        .collect()
}

/// The names the PROSE census backquotes: the paragraph running from the census sentence to
/// the end of that paragraph.
fn names_in_prose(case: &str, source: &str) -> BTreeSet<String> {
    let mut paragraph = String::new();
    let mut started = false;
    for line in source.lines() {
        let Some(rest) = line.strip_prefix("//!") else {
            if started {
                break;
            }
            continue;
        };
        if !started {
            if !rest.contains(PROSE_CENSUS_SENTENCE) {
                continue;
            }
            started = true;
        } else if rest.trim().is_empty() {
            break;
        }
        paragraph.push(' ');
        paragraph.push_str(rest.trim());
    }
    assert!(
        started,
        "case {case:?}: no census stating {PROSE_CENSUS_SENTENCE:?} in it"
    );
    backquoted(&paragraph)
}

/// The names the CODE census lists: the string literals of the table its declaration opens.
fn names_in_table(case: &str, source: &str) -> BTreeSet<String> {
    let mut lines = source
        .lines()
        .skip_while(|line| !line.contains(TABLE_CENSUS_DECLARATION));
    assert!(
        lines.next().is_some(),
        "case {case:?}: no census declared as {TABLE_CENSUS_DECLARATION:?} in it"
    );
    let mut names = BTreeSet::new();
    for line in lines {
        for literal in line.split('"').skip(1).step_by(2) {
            names.insert(literal.to_string());
        }
        if line.contains("];") {
            break;
        }
    }
    names
}

/// One place this crate states the census: the file it is in, and how its names are read.
struct CensusSite {
    case: &'static str,
    path: &'static str,
    names: fn(&str, &str) -> BTreeSet<String>,
}

/// The census table: the rule's own module, which states the enumeration in prose, and the
/// suite that drives every reader with it, which states the same enumeration as a table of
/// string literals.
fn census_sites() -> Vec<CensusSite> {
    vec![
        CensusSite {
            case: "the module that owns the rule, in prose",
            path: RULE_MODULE,
            names: names_in_prose,
        },
        CensusSite {
            case: "the suite that drives every reader, as a table",
            path: WIRE_FORM_SUITE,
            names: names_in_table,
        },
    ]
}

/// RULE, first half: every census of the members the date-time form governs names every
/// member this model gives that form, and no timestamp member it does not declare.
#[test]
fn every_date_time_census_names_every_member_the_model_declares() {
    let model = model();
    let (every_timestamp, date_time_shapes) = timestamp_shapes(&model);
    assert!(
        !date_time_shapes.is_empty(),
        "this model must declare a timestamp shape carrying the {DATE_TIME} form, got \
         {every_timestamp:?}"
    );
    assert_eq!(
        every_timestamp, date_time_shapes,
        "a census over member NAMES holds only while every timestamp shape carries the \
         {DATE_TIME} form: {every_timestamp:?} against {date_time_shapes:?}"
    );

    let declared = date_time_member_names(&model);
    assert!(
        declared.len() > 1,
        "this model must declare date-time members, got {declared:?}"
    );

    for site in census_sites() {
        let named = (site.names)(site.case, &source_of(site.path));
        for member in &declared {
            assert!(
                named.contains(member),
                "case {:?} ({}): the model gives {member} the {DATE_TIME} form and this \
                 census does not name it; it names {named:?}",
                site.case,
                site.path
            );
        }
        for name in &named {
            // A prose census backquotes shape and module names too; the names it states as
            // MEMBERS of the rule are the ones spelled as a timestamp member is.
            if !name.ends_with("Time") {
                continue;
            }
            assert!(
                declared.contains(name),
                "case {:?} ({}): it names {name:?}, which this model declares no {DATE_TIME} \
                 member under; the model declares {declared:?}",
                site.case,
                site.path
            );
        }
    }
}

/// One row of the wire-form table: a team, the change its approvers are asked to approve,
/// and how many approver records the requested version holds.
struct NestedCase {
    case: &'static str,
    team_name: &'static str,
    approvers: usize,
    min_approvals: i64,
    patch: Value,
    approvers_after: usize,
}

/// The wire-form table: rows differ along which configuration members the requested change
/// names, how many approvers the team has, how many approvals its strategy requires and how
/// many approver records the requested version holds — so the nested block under test
/// carries a different number of instants in each row, and never the same document twice.
fn nested_cases() -> Vec<NestedCase> {
    vec![
        NestedCase {
            case: "a description, one approver, M = N",
            team_name: "nested-instant-description",
            approvers: 1,
            min_approvals: 1,
            patch: json!({ "Description": "a requested description" }),
            approvers_after: 1,
        },
        NestedCase {
            case: "a strategy that raises M to N, two approvers",
            team_name: "nested-instant-strategy",
            approvers: 2,
            min_approvals: 1,
            patch: json!({ "ApprovalStrategy": { "MofN": { "MinApprovalsRequired": 2 } } }),
            approvers_after: 2,
        },
        NestedCase {
            case: "an Approvers that keeps the team's own and adds one",
            team_name: "nested-instant-approvers",
            approvers: 2,
            min_approvals: 2,
            patch: json!({ "Approvers": (1..=3).map(approver_member).collect::<Vec<_>>() }),
            approvers_after: 3,
        },
    ]
}

/// Every `date-time` member `body` carries, by document path.
fn instants_by_path(body: &Value) -> BTreeMap<String, Value> {
    let mut found: Vec<(String, Value)> = Vec::new();
    date_time_members("$", body, &mut found);
    found.into_iter().collect()
}

/// RULE, second half: the member only a nested structure reports goes onto the wire in the
/// date-time form like every other, and names the instant the store holds for it.
#[tokio::test]
async fn a_nested_date_time_member_is_reported_in_the_date_time_form() {
    for case in nested_cases() {
        let label = case.case;
        let harness = Harness::new();
        let (status, created) = create_described_team(
            &harness,
            case.team_name,
            case.approvers,
            case.min_approvals,
            "a team whose requested version reports an instant",
        )
        .await;
        assert_eq!(status, 200, "case {label:?}: create returned {created:?}");
        let arn = text(&created, "Arn");
        wait_until_team_is_active(&harness, &arn).await;

        let (status, updated) = harness.update(&arn, &case.patch).await;
        assert_eq!(status, 200, "case {label:?}: update returned {updated:?}");
        // The team's answer to the change is the clock's to give; this row reads the team
        // while the change still waits, so the answer is put beyond the end of the row.
        postpone_approval(&harness, &arn);
        let mut initiated: Option<SystemTime> = None;
        with_pending_update(&harness, &arn, |update| {
            initiated = Some(update.update_initiation_time);
        });
        let initiated = initiated.expect("the stored requested version");

        let (status, team) = harness.get(&arn).await;
        assert_eq!(status, 200, "case {label:?}: get returned {team:?}");
        let instants = instants_by_path(&team);

        // Every instant the document carries, at every depth it carries one at.
        for (path, value) in &instants {
            let rendered = value.as_str().unwrap_or_else(|| {
                panic!("case {label:?}: {path} must be a date-time string, got {value:?}")
            });
            assert!(
                template_millis(rendered).is_some(),
                "case {label:?}: {path} must be written as yyyy-MM-ddTHH:mm:ss.SSSZ, got \
                 {rendered:?}"
            );
        }

        // The member of the nested block: the one the rule's census is stated over and no
        // other reader of this service reports.
        let nested = instants
            .get("$.PendingUpdate.UpdateInitiationTime")
            .unwrap_or_else(|| {
                panic!(
                    "case {label:?}: a team carrying a requested version reports when the \
                     change was initiated: {team:?}"
                )
            })
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {label:?}: UpdateInitiationTime is not a string: {team:?}")
            })
            .to_string();
        let millis = template_millis(&nested).unwrap_or_else(|| {
            panic!(
                "case {label:?}: UpdateInitiationTime must be written as \
                 yyyy-MM-ddTHH:mm:ss.SSSZ, got {nested:?}"
            )
        });
        assert_eq!(
            millis,
            stored_millis(initiated),
            "case {label:?}: expected UpdateInitiationTime to name the stored instant ({} \
             ms), got {nested:?}",
            stored_millis(initiated)
        );

        // And the depths: the response's own member, a listed element's, the nested
        // structure's, and one listed inside that nested structure.
        let depths: [(&str, Vec<&String>); 4] = [
            (
                "a member of the response",
                instants.keys().filter(|path| *path == "$.CreationTime").collect(),
            ),
            (
                "a member of a listed element",
                instants
                    .keys()
                    .filter(|path| {
                        path.starts_with("$.Approvers[") && path.ends_with(".ResponseTime")
                    })
                    .collect(),
            ),
            (
                "a member of a nested structure",
                instants
                    .keys()
                    .filter(|path| *path == "$.PendingUpdate.UpdateInitiationTime")
                    .collect(),
            ),
            (
                "a member of an element listed inside a nested structure",
                instants
                    .keys()
                    .filter(|path| {
                        path.starts_with("$.PendingUpdate.Approvers[")
                            && path.ends_with(".ResponseTime")
                    })
                    .collect(),
            ),
        ];
        for (depth, paths) in &depths {
            assert!(
                !paths.is_empty(),
                "case {label:?}: no instant at depth {depth:?} in {team:?}"
            );
        }

        // The requested version is the one the row asked for, so the instants above were
        // read off the block this row arranged and not off a stale one.
        assert_eq!(
            team["PendingUpdate"]["Approvers"]
                .as_array()
                .map(Vec::len)
                .unwrap_or_default(),
            case.approvers_after,
            "case {label:?}: wrong number of approvers in the requested version: {team:?}"
        );
        assert_eq!(
            text(&team["PendingUpdate"], "StatusCode"),
            state::TeamStatusCode::UpdatePendingApproval.as_wire(),
            "case {label:?}: the change must still be waiting on its approvers: {team:?}"
        );
    }
}
