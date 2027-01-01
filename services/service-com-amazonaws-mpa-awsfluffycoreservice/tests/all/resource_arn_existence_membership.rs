// SPDX-License-Identifier: CC0-1.0

//! Tests for WHICH operations the one resource-existence inventory answers for, and for
//! the resource kinds this store records under an ARN that it does not list.
//!
//! The rule under test: the shared inventory of recorded resource kinds is the existence
//! decision of exactly the operations whose input keys the resource by the model's generic
//! `ResourceArn` member; an operation keyed by a member that names ONE kind of resource
//! resolves existence in that kind's own map, so a kind this store records under an ARN
//! that no `ResourceArn` can name is found by its own operations and by none of the
//! inventory's.
//!
//! The rows span the class the rule generalises over rather than one recorded shape:
//!
//! * the MEMBERSHIP rows are read off the model and off the crate — the operations the
//!   inventory's own statement names, the operations the model keys by `ResourceArn`, and
//!   the handler modules whose CODE reaches an inventory resolver — so an operation added
//!   to either side later cannot escape the rule;
//! * the KIND rows span all four resource kinds this store records under an ARN: the two
//!   a `ResourceArn` can name (the approval team, the identity source) and the two it
//!   cannot (an approval session, a published catalog policy), each asked of the five
//!   `ResourceArn`-keyed operations — both tagging writes, the tagging read and both
//!   resource-policy reads — and of the operation keyed by its own ARN member.
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts, so the routes, the URI labels, the JSON envelope
//! and the HTTP status are all exercised.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_sessions::{get_session, record_baseline_sessions};
use crate::approval_team_lifecycle::{encode_label, error_code, text, Harness};
use crate::clock_materialisation_rule::{handler_modules, snake_case};
use crate::identity_source_deletion::create_source;
use crate::resource_policies::{create_body, get_resource_policy};

/// The declaration the inventory's statement of its own membership sits above.
const INVENTORY_DECLARATION: &str = "enum RecordedResourceKind {";

/// The input member the inventory is keyed by: the generic one, carried by the tagging and
/// the resource-policy operations
/// (`smithy_query(query="operation",operation="ListTagsForResource")`).
const GENERIC_MEMBER: &str = "ResourceArn";

/// The state functions an operation puts the existence question to the inventory through,
/// as they are called in a handler body: the tag resolvers and the bare decision itself,
/// plus the attachment resolvers, which answer `None` for an ARN the inventory resolves to
/// no resource.
const INVENTORY_RESOLVERS: [&str; 5] = [
    ".resource_tags(",
    ".resource_tags_mut(",
    ".records_resource(",
    ".resource_policies(",
    ".resource_policy(",
];

/// The names a doc of those resolvers mentions them by, for the census below.
const RESOLVER_NAMES: [&str; 3] = ["resource_tags", "records_resource", "recorded_resource_kind"];

/// Claims of a membership WIDER than the member the inventory is keyed by. A resolver's
/// doc states which operations resolve through it, so a maintainer adding a kind reads it
/// as the reach of that kind: it may not hand the decision to every operation that
/// addresses a resource by an ARN, nor justify collapsing existence into the tag map with
/// a taggability the kinds this store records do not all have.
const OVERSTATED_MEMBERSHIP: [&str; 3] = [
    "ARN-addressed operation",
    "every resource this service stores",
    "every operation of this service",
];

/// A policy name the catalog does not hold, so the `GetResourcePolicy` row separates "this
/// resource carries no such policy" from "this resource does not exist".
const UNATTACHED_POLICY_NAME: &str = "NoPolicyOfThisNameIsInTheCatalog";

/// The tag key the kind rows write and remove, so the `UntagResource` row removes one the
/// resource really carries.
const TAG_KEY: &str = "env";

/// This service's Smithy model, the contract the membership is read from.
pub(crate) fn model() -> Value {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("smithy-model");
    let entries = std::fs::read_dir(&directory)
        .unwrap_or_else(|error| panic!("reading {}: {error}", directory.display()));
    let mut paths: Vec<PathBuf> = entries
        .map(|entry| {
            entry
                .unwrap_or_else(|error| panic!("reading {}: {error}", directory.display()))
                .path()
        })
        .filter(|path| path.extension().is_some_and(|extension| extension == "json"))
        .collect();
    paths.sort();
    let path = paths
        .first()
        .unwrap_or_else(|| panic!("a Smithy model under {}", directory.display()));
    let source = std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()));
    serde_json::from_str(&source)
        .unwrap_or_else(|error| panic!("parsing {}: {error}", path.display()))
}

/// The short name of a shape id: `com.amazonaws.mpa#TagResource` -> `TagResource`.
fn short_name(shape_id: &str) -> String {
    shape_id
        .rsplit('#')
        .next()
        .expect("a shape id has a name")
        .to_string()
}

/// Every operation this model declares, by short name.
fn operation_names(model: &Value) -> BTreeSet<String> {
    shapes(model)
        .iter()
        .filter(|(_, shape)| shape.get("type").and_then(Value::as_str) == Some("operation"))
        .map(|(id, _)| short_name(id))
        .collect()
}

/// The `shapes` map of the model.
pub(crate) fn shapes(model: &Value) -> &serde_json::Map<String, Value> {
    model
        .get("shapes")
        .and_then(Value::as_object)
        .expect("the model carries a shapes map")
}

/// Every operation whose input keys its resource by [`GENERIC_MEMBER`] — the membership the
/// inventory really covers, read off the model.
fn operations_keyed_by_the_generic_member(model: &Value) -> BTreeSet<String> {
    let shapes = shapes(model);
    shapes
        .iter()
        .filter(|(_, shape)| shape.get("type").and_then(Value::as_str) == Some("operation"))
        .filter(|(_, shape)| {
            let Some(input) = shape
                .get("input")
                .and_then(|input| input.get("target"))
                .and_then(Value::as_str)
            else {
                return false;
            };
            shapes
                .get(input)
                .and_then(|input| input.get("members"))
                .and_then(Value::as_object)
                .is_some_and(|members| members.contains_key(GENERIC_MEMBER))
        })
        .map(|(id, _)| short_name(id))
        .collect()
}

/// The source of one module of this crate.
pub(crate) fn source_of(relative: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()))
}

/// The doc comment the inventory carries, one entry per `///` line: the statement of its
/// membership, as it stands on disk.
fn inventory_doc(source: &str) -> Vec<String> {
    let mut doc: Vec<String> = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim_start();
        if let Some(text) = trimmed.strip_prefix("///") {
            doc.push(text.trim().to_string());
            continue;
        }
        // The attributes between a doc comment and the declaration it belongs to.
        if trimmed.starts_with("#[") {
            continue;
        }
        if trimmed.starts_with(INVENTORY_DECLARATION) {
            return doc;
        }
        doc.clear();
    }
    panic!("state.rs must declare the inventory as {INVENTORY_DECLARATION:?}");
}

/// The operations the inventory's own statement names: the tokens it backquotes that this
/// model declares as operations.
fn operations_the_statement_names(doc: &[String], model: &Value) -> BTreeSet<String> {
    let operations = operation_names(model);
    doc.join(" ")
        .split('`')
        .skip(1)
        .step_by(2)
        .filter(|token| operations.contains(*token))
        .map(ToString::to_string)
        .collect()
}

/// Whether a module's CODE (not its prose) reaches the inventory.
fn reaches_the_inventory(source: &str) -> bool {
    source.lines().any(|line| {
        let code = line.trim_start();
        !code.starts_with("//") && INVENTORY_RESOLVERS.iter().any(|call| code.contains(call))
    })
}

/// The statement is held to the model and to the handlers: the operations the inventory
/// says resolve through it are exactly the ones the model keys by `ResourceArn`, and
/// exactly the ones whose handler really reaches a resolver.
#[test]
fn the_inventory_is_reached_by_exactly_the_operations_keyed_by_the_generic_member() {
    let model = model();
    let named = operations_the_statement_names(&inventory_doc(&source_of("src/state.rs")), &model);
    let keyed = operations_keyed_by_the_generic_member(&model);
    assert!(
        keyed.len() >= 3,
        "the model must key several operations by {GENERIC_MEMBER}, found {keyed:?}"
    );
    assert_eq!(
        named, keyed,
        "the inventory's statement must name exactly the operations keyed by \
         {GENERIC_MEMBER}: it names {named:?}, the model keys {keyed:?}"
    );

    let modules = handler_modules();
    assert!(
        modules.len() >= 20,
        "the census must span this service's handlers, found {} in src/ops",
        modules.len()
    );
    let reaching: BTreeSet<String> = modules
        .iter()
        .filter(|(_, source)| reaches_the_inventory(source))
        .map(|(name, _)| name.clone())
        .collect();
    let expected: BTreeSet<String> = keyed
        .iter()
        .map(|operation| format!("{}.rs", snake_case(operation)))
        .collect();
    assert_eq!(
        reaching, expected,
        "the handlers that reach the inventory must be exactly the ones keyed by \
         {GENERIC_MEMBER}: the crate reaches it in {reaching:?}, the model keys {expected:?}"
    );
}

/// Every `.rs` module under `src/`, as `(relative path, source)`.
fn source_modules() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut modules = Vec::new();
    let mut pending: Vec<PathBuf> = vec![root.clone()];
    while let Some(directory) = pending.pop() {
        let entries = std::fs::read_dir(&directory)
            .unwrap_or_else(|error| panic!("reading {}: {error}", directory.display()));
        for entry in entries {
            let path = entry
                .unwrap_or_else(|error| panic!("reading {}: {error}", directory.display()))
                .path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let relative = path
                    .strip_prefix(&root)
                    .expect("every module walked is under src/")
                    .to_string_lossy()
                    .replace('\\', "/");
                let source = std::fs::read_to_string(&path)
                    .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()));
                modules.push((relative, source));
            }
        }
    }
    modules.sort();
    modules
}

/// The doc PARAGRAPHS of a module: consecutive `///` or `//!` lines, broken by a blank doc
/// line or by code, each joined into the sentence a reader reads.
fn doc_paragraphs(source: &str) -> Vec<(usize, String)> {
    let mut paragraphs = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut started = 0_usize;
    let mut flush = |lines: &mut Vec<String>, started: usize| {
        if !lines.is_empty() {
            paragraphs.push((started, lines.join(" ")));
            lines.clear();
        }
    };
    for (number, line) in source.lines().enumerate() {
        let trimmed = line.trim_start();
        let text = trimmed
            .strip_prefix("///")
            .or_else(|| trimmed.strip_prefix("//!"))
            .map(str::trim);
        match text {
            Some("") | None => flush(&mut current, started),
            Some(text) => {
                if current.is_empty() {
                    started = number + 1;
                }
                current.push(text.to_string());
            }
        }
    }
    flush(&mut current, started);
    paragraphs
}

/// A doc that states where the inventory's decision reaches states it for the member it is
/// keyed by, and never for every operation that addresses a resource by an ARN.
#[test]
fn no_doc_of_the_inventory_claims_a_wider_membership() {
    let mut checked = 0_usize;
    for (module, source) in source_modules() {
        for (line, paragraph) in doc_paragraphs(&source) {
            if !RESOLVER_NAMES.iter().any(|name| paragraph.contains(name)) {
                continue;
            }
            checked += 1;
            for claim in OVERSTATED_MEMBERSHIP {
                assert!(
                    !paragraph.contains(claim),
                    "case {module:?}: the doc at line {line} states the inventory's reach as \
                     {claim:?}, which is wider than the {GENERIC_MEMBER} member it is keyed \
                     by: {paragraph:?}"
                );
            }
        }
    }
    assert!(
        checked >= 4,
        "the census must span every doc that states the inventory's reach, found {checked}"
    );
}

/// A resource KIND this store records under an ARN, spanning both halves of the rule: the
/// kinds a `ResourceArn` can name and the kinds only another member can.
#[derive(Clone, Copy, Debug)]
enum StoredKind {
    /// Recorded by `CreateApprovalTeam`, named by a `ResourceArn`.
    ApprovalTeam,
    /// Recorded by `CreateIdentitySource`, named by a `ResourceArn`.
    IdentitySource,
    /// Recorded by every operation that puts a request to a team's approvers; addressed by
    /// `SessionArn` alone.
    Session,
    /// Published by AWS and seeded into the catalog; addressed by `PolicyArn` alone.
    CatalogPolicy,
}

impl StoredKind {
    fn case(self) -> &'static str {
        match self {
            Self::ApprovalTeam => "an approval team",
            Self::IdentitySource => "an identity source",
            Self::Session => "an approval session",
            Self::CatalogPolicy => "a published catalog policy",
        }
    }

    /// Whether a `ResourceArn` can name this kind — the inventory's own membership.
    fn in_the_inventory(self) -> bool {
        matches!(self, Self::ApprovalTeam | Self::IdentitySource)
    }

    /// Whether this store really holds the record, read straight out of it: every answer
    /// below is about a kind the store does record under that ARN.
    fn is_recorded(self, harness: &Harness, arn: &str) -> bool {
        let store = state::service_state(&*harness.engine).expect("the service store");
        let guard = store.lock();
        match self {
            Self::ApprovalTeam => guard.team(arn).is_some(),
            Self::IdentitySource => guard.identity_source(arn).is_some(),
            Self::Session => guard.sessions.contains_key(arn),
            Self::CatalogPolicy => guard.policy(arn).is_some(),
        }
    }

    /// The read keyed by this kind's OWN ARN member, which is where its existence is
    /// decided.
    async fn own_read(self, harness: &Harness, arn: &str) -> (u16, Value) {
        let label = encode_label(arn);
        match self {
            Self::ApprovalTeam => harness.get(arn).await,
            Self::IdentitySource => {
                harness
                    .call("GET", &format!("/identity-sources/{label}"), None)
                    .await
            }
            Self::Session => get_session(harness, arn).await,
            Self::CatalogPolicy => {
                harness
                    .call("POST", &format!("/policies/{label}/?List"), None)
                    .await
            }
        }
    }
}

/// One `ResourceArn`-keyed operation, the five the inventory answers for.
#[derive(Clone, Copy, Debug)]
enum GenericCall {
    ListTagsForResource,
    TagResource,
    UntagResource,
    ListResourcePolicies,
    GetResourcePolicy,
}

impl GenericCall {
    fn case(self) -> &'static str {
        match self {
            Self::ListTagsForResource => "ListTagsForResource",
            Self::TagResource => "TagResource",
            Self::UntagResource => "UntagResource",
            Self::ListResourcePolicies => "ListResourcePolicies",
            Self::GetResourcePolicy => "GetResourcePolicy",
        }
    }

    async fn call(self, harness: &Harness, arn: &str) -> (u16, Value) {
        let label = encode_label(arn);
        match self {
            Self::ListTagsForResource => harness.call("GET", &format!("/tags/{label}"), None).await,
            Self::TagResource => {
                harness
                    .call(
                        "PUT",
                        &format!("/tags/{label}"),
                        Some(json!({ "Tags": { TAG_KEY: "membership" } })),
                    )
                    .await
            }
            Self::UntagResource => {
                harness
                    .call(
                        "POST",
                        &format!("/tags/{label}"),
                        Some(json!({ "TagKeys": [TAG_KEY] })),
                    )
                    .await
            }
            Self::ListResourcePolicies => {
                harness
                    .call("POST", &format!("/resource-policies/{label}/?List"), None)
                    .await
            }
            Self::GetResourcePolicy => {
                get_resource_policy(harness, arn, UNATTACHED_POLICY_NAME, "AWS_MANAGED").await
            }
        }
    }

    /// Whether this call reports on the resource itself rather than on something it
    /// carries: a resource that exists and carries no policy of the name asked for earns
    /// the same 404 a missing resource does, so that row is read as "found" only through
    /// the store.
    fn reports_the_resource(self) -> bool {
        !matches!(self, Self::GetResourcePolicy)
    }
}

/// The five calls, in the order the table asks them: the reads before the writes, so a
/// write cannot decide a read's answer.
const GENERIC_CALLS: [GenericCall; 5] = [
    GenericCall::ListTagsForResource,
    GenericCall::ListResourcePolicies,
    GenericCall::GetResourcePolicy,
    GenericCall::TagResource,
    GenericCall::UntagResource,
];

/// One record of each kind this store holds under an ARN, each created or seeded the way
/// this service really records it.
async fn stored_rows(harness: &Harness) -> Vec<(StoredKind, String)> {
    let policy = state::seeded_policy_catalog()
        .into_values()
        .next()
        .expect("the seeded catalog holds at least one policy")
        .arn;
    // `Policies` is `@length(min: 1, max: 10)`, so a team attaches at least one reference;
    // `$DEFAULT` is one of the two forms `PolicyReference$PolicyArn`'s pattern allows.
    let attachment = format!("{policy}/$DEFAULT");
    let (status, created) = harness
        .create(&create_body("membership-team", &[attachment]))
        .await;
    assert_eq!(
        status, 200,
        "CreateApprovalTeam returned {status} with {created:?}"
    );
    let team = text(&created, "Arn");
    let source = create_source(harness, 1, 1).await;
    // A session is recorded through the one path every handler of this service mints one
    // with, so the row is this service's own record and no test waits on a clock.
    let session = record_baseline_sessions(harness, &team, 1)
        .into_iter()
        .next()
        .expect("one recorded session");
    vec![
        (StoredKind::ApprovalTeam, team),
        (StoredKind::IdentitySource, source),
        (StoredKind::Session, session),
        (StoredKind::CatalogPolicy, policy),
    ]
}

/// Each kind this store records under an ARN is resolved by the operations keyed by the
/// member that names it: the five `ResourceArn`-keyed operations find the two kinds the
/// inventory lists and no other, and the two kinds it omits are found by the read keyed by
/// their own ARN member.
#[tokio::test]
async fn each_recorded_kind_is_resolved_by_the_operations_of_its_own_key() {
    let harness = Harness::new();
    let rows = stored_rows(&harness).await;

    for (kind, arn) in &rows {
        let case = kind.case();
        assert!(
            kind.is_recorded(&harness, arn),
            "case {case:?}: the store must record this kind under {arn:?}"
        );
        assert_eq!(
            state::service_state(&*harness.engine)
                .expect("the service store")
                .lock()
                .records_resource(arn),
            kind.in_the_inventory(),
            "case {case:?}: the inventory must resolve {arn:?} to a resource only for a kind \
             a {GENERIC_MEMBER} can name"
        );

        // The read keyed by this kind's own ARN member finds it, whether or not the
        // inventory lists the kind.
        let (status, body) = kind.own_read(&harness, arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the read keyed by its own ARN member answered {status} with \
             {body:?}"
        );

        for call in GENERIC_CALLS {
            let (status, body) = call.call(&harness, arn).await;
            if kind.in_the_inventory() {
                let expected = if call.reports_the_resource() { 200 } else { 404 };
                assert_eq!(
                    status,
                    expected,
                    "case {case:?} / {}: a kind the inventory lists must be resolved, got \
                     {status} with {body:?}",
                    call.case()
                );
            } else {
                assert_ne!(
                    status,
                    200,
                    "case {case:?} / {}: a kind no {GENERIC_MEMBER} can name must not be \
                     resolved, got {status} with {body:?}",
                    call.case()
                );
                assert!(
                    !error_code(&body).is_empty(),
                    "case {case:?} / {}: the refusal must name a modelled error, got {body:?}",
                    call.case()
                );
            }
        }

        // The calls above changed nothing about which resources exist.
        assert!(
            kind.is_recorded(&harness, arn),
            "case {case:?}: the store stopped recording the resource under {arn:?}"
        );
    }
}
