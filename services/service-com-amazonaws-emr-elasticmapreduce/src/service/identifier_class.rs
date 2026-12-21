// SPDX-License-Identifier: CC0-1.0

//! The identifier members of this service's inputs, and the values no identifier can carry.
//!
//! ## The rule
//!
//! An input member that names a resource by its ID carries an id Amazon EMR MINTED, and the
//! service checks a value against that class ITSELF — ahead of the generic request validator
//! and ahead of every lookup — refusing one outside it as a bad REQUEST rather than as an
//! unresolvable target: HTTP 400 in the request-validation envelope, naming the member as a
//! validator member path spells it and quoting the value exactly as it arrived
//! ([`crate::state::malformed_identifier_message`]). Nothing is read for it, so the refusal
//! does not depend on what the service holds, and it is answered whatever ELSE the request
//! gets wrong beside it — a required member the request omitted, a filter value outside a
//! modelled enum, a value inside a nested structure the model bounds.
//!
//! The class is applied to a member the operation RESOLVES — the member that names the
//! resource the call is about. A member an operation carries to SCOPE another member by is
//! not judged WHILE it scopes one: the `ClusterId` of a tag operation only "scopes the tag
//! operation" (`AddTags$ClusterId` / `RemoveTags$ClusterId` doc) beside the `ResourceId` that
//! names the resource being tagged, and such a call is recorded being ACCEPTED with a scoping
//! value at the member's bound and past it, the tags landing on the resource `ResourceId`
//! named. A call that names NO resource scopes nothing, so the scoping member is the only
//! resource id it carries and is judged by the class like any other value of that member —
//! which is the refusal recorded for a tag call naming a scoping cluster id past the bound and
//! no resource at all. Those pairs are listed in [`SCOPING_MEMBERS`], each beside the member
//! it scopes.
//!
//! A value of that class the service merely holds no resource under is the other half of the
//! division, and stays where it is: the resource refusal the surface that owns an id of that
//! form answers, from the handler that resolved it.
//!
//! ## The two halves of the class this module applies
//!
//! LENGTH. Every identifier shape of this model is bounded by `@length` alone
//! (`smithy_query(query="shape", shape="ClusterId,InstanceGroupId,InstanceFleetId,SessionId,
//! XmlStringMaxLen256")`: `len 0..256`), and an id Amazon EMR mints is a short prefixed
//! token — two letters, a hyphen and a body of base-36 digits — so a value that FILLS the
//! bound its member declares is longer than any id the service could have minted and names
//! no resource at all. The recorded refusals are of values at that bound and past it, on
//! the cluster id a listing of instances names, the persistent-application-UI id a read names
//! and the editor id a notebook-execution listing filters by, and each is Amazon EMR's own
//! member-named sentence rather than the validator's
//! counted envelope — so the class admits a value only BELOW the bound, and the bound is per
//! member, read off the member's own target or off the width the surface that mints such an
//! id is recorded admitting ([`IdentifierMember::longest`]).
//!
//! CHARACTERS. An id Amazon EMR mints carries letters, digits and the punctuation a prefixed
//! token joins them with ([`crate::state::is_minted_id_shaped`]), so a value carrying
//! anything else — a control character, a character outside the Basic Multilingual Plane, a
//! tab the member's own `@pattern` admits — names no resource the service could ever hold
//! either. That half is applied HERE for a member whose SURFACE reads no shape of its own
//! ([`IdentifierMember::judges_characters`]): the notebook-execution read and the
//! persistent-application-UI reads are recorded refusing such a value with this same
//! member-named sentence, ahead of the generic validator's own envelope for the member's
//! `@pattern`. A member whose surface reads the whole shape of its ids ITSELF keeps that
//! reading and the sentence it states — the cluster surface
//! ([`crate::state::is_cluster_id_shaped`]), the session surface
//! ([`crate::state::is_session_id_shaped`]), the editor surface
//! ([`crate::state::is_editor_id_shaped`]) and the legacy job-flow surface each word a value
//! of their own id their own way, and the instance-group surface answers for the group it
//! resolves none of — so no value is judged twice or worded two ways.
//!
//! ## Why a seam in front of the walk
//!
//! The framework's centralized walk is deserialize -> validate -> handle: the validate step
//! refuses a value past a modelled bound before any handler runs, in its own counted
//! envelope, and a handler reached by a value the bound admits can only answer about the
//! resource. Checking the class HERE, in front of the walk, is what lets one reading answer
//! both — the value at the bound, which the walk admits, and the value past it, which the
//! walk refuses in the wrong words — and what puts it ahead of every other refusal of the
//! request, which is the order Amazon EMR answers a request that gets more than one thing
//! wrong in.
//!
//! Nothing else of the request changes: a request carrying no identifier member, and one
//! whose identifiers are all of the class, travel to the walk exactly as they arrived.

use ::aws_smithy_runtime_api::http::Request as RtRequest;

/// One input member that names a resource by its id: the member as the wire spells it, the
/// widest value the class of ids it carries admits, whether that class's CHARACTER half is
/// applied here, and how a refusal quotes one.
struct IdentifierMember {
    /// The input member, as this service's one protocol (awsJson1_1) spells it in the body.
    member: &'static str,
    /// The LONGEST value this member's ids are drawn from. An id is no wider than this: a
    /// value past it is no identifier (see this module's docs).
    longest: usize,
    /// Whether a value carrying characters no minted id is drawn from is refused HERE: true
    /// for a member whose surface reads no shape of its own, false for one whose surface
    /// reads the whole shape of its ids itself and words that refusal where it resolves them
    /// (see this module's docs).
    judges_characters: bool,
    /// How the sentence that refuses a value of this member QUOTES it.
    quoted: fn(&str) -> String,
}

/// The widest value every identifier member but one admits: one character below the
/// `@length` maximum its target declares (`len 0..256`), the bound the recorded refusals are
/// of.
const BELOW_THE_MODELLED_BOUND: usize = 255;

/// The widest value the persistent-application-UI surface admits for the id it resolves.
///
/// RECORDED, and narrower than the member's modelled `@length`: that surface reads such an id
/// as the cluster-prefixed id it derives from ([`as_the_id_it_derives_from`]) and so holds it
/// to the width that form has — a read carrying an id of 130 characters reaches the lookup
/// and is answered for the user interface, while 131 and every wider value is refused as an
/// id that is not valid.
const LONGEST_PERSISTENT_APP_UI_ID: usize = 130;

/// A value quoted exactly as the request sent it, which is how every identifier member but
/// one is quoted back.
fn as_sent(value: &str) -> String {
    value.to_string()
}

/// A persistent-application-UI id quoted as the cluster-prefixed id it derives from: the
/// minted prefix of that surface replaced by [`crate::state::CLUSTER_ID_PREFIX`], the rest of
/// the value exactly as the request sent it.
///
/// RECORDED behavior: a read refused for an id of the form that surface mints quotes it back
/// under the cluster prefix (an id sent as `p-…` is quoted as `j-…`), because the surface
/// judges the id as the cluster id it names. A value carrying no such prefix derives no other
/// id and is quoted as sent.
fn as_the_id_it_derives_from(value: &str) -> String {
    match value.strip_prefix(PERSISTENT_APP_UI_ID_PREFIX) {
        Some(body) => format!("{}{body}", crate::state::CLUSTER_ID_PREFIX),
        None => as_sent(value),
    }
}

/// The prefix the persistent-application-UI surface mints its ids with
/// ([`crate::state::ComAmazonawsEmrElasticmapreduceState::mint_persistent_app_ui_id`]).
const PERSISTENT_APP_UI_ID_PREFIX: &str = "p-";

/// Every input member of this service that names a resource by its id, and whose surface
/// words no shape reading of its own.
///
/// Source: `smithy_query(query="operation", operation=...)` for the operations that carry
/// them, which spell the target of each member and its `@length`: `ClusterId` and
/// `SessionId` target the shapes of those names, `InstanceGroupId` and `InstanceFleetId`
/// theirs, and `JobFlowId`, `StudioId`, `NotebookExecutionId` and `PersistentAppUIId` target
/// `XmlStringMaxLen256` — every one of them `len 0..256`. The `ResourceId` a tag call names
/// carries no modelled bound at all (`smithy_query(query="shape", shape="ResourceId")`), so
/// there is nothing of its length to apply and it has no row; the id of a step is the same
/// case (`StepId`), and a `Marker` is a page token rather than a resource id, judged by the
/// listing that minted it. The `EditorId` the notebook surface takes has no row either, for
/// the opposite reason: that surface reads the whole SHAPE of an editor id, down to the
/// width Amazon EMR mints ([`crate::state::is_editor_id_shaped`]), which refuses every value
/// this bound would and more.
///
/// A request carrying two unusable identifiers is refused for the first of them in this
/// order.
const IDENTIFIER_MEMBERS: &[IdentifierMember] = &[
    IdentifierMember {
        member: "ClusterId",
        longest: BELOW_THE_MODELLED_BOUND,
        judges_characters: false,
        quoted: as_sent,
    },
    IdentifierMember {
        member: "JobFlowId",
        longest: BELOW_THE_MODELLED_BOUND,
        judges_characters: false,
        quoted: as_sent,
    },
    IdentifierMember {
        member: "InstanceGroupId",
        longest: BELOW_THE_MODELLED_BOUND,
        judges_characters: false,
        quoted: as_sent,
    },
    IdentifierMember {
        member: "InstanceFleetId",
        longest: BELOW_THE_MODELLED_BOUND,
        judges_characters: false,
        quoted: as_sent,
    },
    IdentifierMember {
        member: "SessionId",
        longest: BELOW_THE_MODELLED_BOUND,
        judges_characters: false,
        quoted: as_sent,
    },
    IdentifierMember {
        member: "StudioId",
        longest: BELOW_THE_MODELLED_BOUND,
        judges_characters: false,
        quoted: as_sent,
    },
    IdentifierMember {
        member: "NotebookExecutionId",
        longest: BELOW_THE_MODELLED_BOUND,
        judges_characters: true,
        quoted: as_sent,
    },
    IdentifierMember {
        member: "PersistentAppUIId",
        longest: LONGEST_PERSISTENT_APP_UI_ID,
        judges_characters: true,
        quoted: as_the_id_it_derives_from,
    },
];

/// One identifier member an operation carries to SCOPE another member by rather than to
/// resolve: the operation, the scoping member, and the member whose target it scopes.
struct ScopingMember {
    /// The operation the request was routed to, as the routing table names it.
    operation: &'static str,
    /// The scoping member, as this service's one protocol (awsJson1_1) spells it in the body.
    member: &'static str,
    /// The member that names the resource the call is ABOUT, which this one only scopes the
    /// resolution of. While the request carries it, nothing of the scoping value is judged;
    /// with no value of it, the scoping member is the only resource id the call carries.
    scopes: &'static str,
}

/// The member a tag operation names the resource being tagged by, as the wire spells it.
///
/// Named here, beside the scoping rows that are conditioned on it, so the two seams that read
/// it name the member once ([`super::unenforced_lengths`]).
pub const RESOURCE_ID: &str = "ResourceId";

/// Every identifier member an operation carries but does not RESOLVE, beside the member it
/// scopes the resolution of.
///
/// Source: `smithy_query(query="operation", operation="AddTags,RemoveTags")` — both take
/// `ResourceId` (required, "the Amazon EMR resource identifier to which tags will be added")
/// beside an OPTIONAL `ClusterId` that only "scopes the tag operation", and a tag call naming
/// a resource is recorded being accepted with a scoping value at that member's bound and past
/// it. The length the bound would refuse never reaches the walk on such a call either
/// ([`super::unenforced_lengths`]), so the member is served exactly as it was sent and the
/// handler decides what to scope by.
const SCOPING_MEMBERS: &[ScopingMember] = &[
    ScopingMember {
        operation: "AddTags",
        member: "ClusterId",
        scopes: RESOURCE_ID,
    },
    ScopingMember {
        operation: "RemoveTags",
        member: "ClusterId",
        scopes: RESOURCE_ID,
    },
];

/// Whether `member` is carried by `key` only to scope the member that names the resource the
/// call is about, and `object` names that resource — the one case no value of the scoping
/// member is judged in ([`SCOPING_MEMBERS`]).
fn only_scopes_a_named_resource(key: &str, member: &str, object: &::serde_json::Value) -> bool {
    SCOPING_MEMBERS.iter().any(|scoping| {
        scoping.operation == key
            && scoping.member == member
            && object
                .get(scoping.scopes)
                .and_then(::serde_json::Value::as_str)
                .is_some()
    })
}

/// A member as a validator member path spells it: the wire spelling with its first letter
/// lower cased (`PersistentAppUIId` -> `persistentAppUIId`), which is how Amazon EMR names
/// the member in the sentence that refuses its value.
fn as_a_member_path(member: &str) -> String {
    let mut characters = member.chars();
    match characters.next() {
        Some(first) => first.to_lowercase().chain(characters).collect(),
        None => String::new(),
    }
}

/// The sentence this service refuses `req` with when one of the identifier members its body
/// carries, and the operation `key` names RESOLVES, is outside the class that member's ids
/// are drawn from.
///
/// `None` for every other request: an operation carrying no such member, a request carrying
/// none of them, an identifier of the class, a member the operation only SCOPES the resource
/// the request names by ([`SCOPING_MEMBERS`]), a value the member's modelled type cannot be
/// read from as a string at all (which stays the layer that refuses it), and a body that is
/// not a JSON object.
#[must_use]
pub fn refusal_of_an_unusable_identifier(key: &str, req: &RtRequest) -> Option<String> {
    let body = req.body().bytes()?;
    let object = ::serde_json::from_slice::<::serde_json::Value>(body).ok()?;
    unusable_identifier(key, &object)
}

/// The sentence refusing the first identifier member of the request body `object` that the
/// operation `key` resolves and whose value is outside the class that member's ids are drawn
/// from — its characters as well as its width — naming the member as a validator member path
/// spells it and quoting the value as that member's refusals quote one.
fn unusable_identifier(key: &str, object: &::serde_json::Value) -> Option<String> {
    IDENTIFIER_MEMBERS
        .iter()
        .filter(|identifier| !only_scopes_a_named_resource(key, identifier.member, object))
        .find_map(|identifier| {
            let value = object.get(identifier.member)?.as_str()?;
            let outside_the_class = value.chars().count() > identifier.longest
                || (identifier.judges_characters && !crate::state::is_minted_id_shaped(value));
            outside_the_class.then(|| {
                crate::state::malformed_identifier_message(
                    &as_a_member_path(identifier.member),
                    &(identifier.quoted)(value),
                )
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sentence a refusal of `member` carrying `value` on `operation` states, read
    /// through the whole reading rather than through its parts. The resource a tag operation
    /// is ABOUT is named beside it, which is what leaves its scoping member unjudged.
    fn refusal(operation: &str, member: &str, value: &str) -> Option<String> {
        let object = ::serde_json::json!({ member: value, RESOURCE_ID: "j-ABCDEFGHIJKLM" });
        unusable_identifier(operation, &object)
    }

    /// RULE: a value of an identifier member the operation RESOLVES is refused exactly when
    /// it is outside the class that member's ids are drawn from — wider than the widest id
    /// that surface mints, or, where that surface reads no shape of its own, carrying a
    /// character no minted id is drawn from — and the sentence names the member as a
    /// validator path spells it and quotes the value as that member's refusals quote one; a
    /// member the operation only scopes by is not judged at all.
    ///
    /// The rows span the published bound, one below it, one past it, far past it, the
    /// narrower width the persistent-application-UI surface admits with one value each side
    /// of it, characters outside the class (a control character, a tab the member's own
    /// `@pattern` admits, a character outside the Basic Multilingual Plane) on a member this
    /// reading judges them for and on one whose own surface does, the members the recorded
    /// refusals were NOT about (an instance group, an instance fleet, a session, a Studio, a
    /// notebook execution, a legacy job flow), a member whose own surface reads the whole
    /// shape of its id instead, the scoping member of both tag operations at the bound and
    /// past it, a member that carries no identifier at all and a value no string member can
    /// be read from.
    #[test]
    fn an_identifier_outside_its_members_class_is_refused_naming_that_member() {
        let at_bound = "Q".repeat(256);
        let below_bound = "Q".repeat(255);
        let past_bound = "Q".repeat(257);
        let far_past = "Q".repeat(4_096);
        // The widest persistent-application-UI id that surface serves, and one character
        // more, each carrying the prefix that surface mints.
        let widest_ui_id = format!("p-{}", "Q".repeat(LONGEST_PERSISTENT_APP_UI_ID - 2));
        let past_the_ui_width = format!("p-{}", "Q".repeat(LONGEST_PERSISTENT_APP_UI_ID - 1));
        // 200 three-byte characters: no minted id is drawn from them, whatever the width.
        let wide = "\u{4e2d}".repeat(200);
        // (case, the operation, the member, the value sent, the sentence the refusal states)
        let rows: Vec<(&str, &str, &str, String, Option<String>)> = vec![
            (
                "a cluster id at the bound",
                "DescribeCluster",
                "ClusterId",
                at_bound.clone(),
                Some(format!("clusterId '{at_bound}' is not valid.")),
            ),
            (
                "a cluster id one below the bound",
                "DescribeCluster",
                "ClusterId",
                below_bound.clone(),
                None,
            ),
            (
                "a cluster id one past the bound",
                "ListInstances",
                "ClusterId",
                past_bound.clone(),
                Some(format!("clusterId '{past_bound}' is not valid.")),
            ),
            (
                "a cluster id far past the bound",
                "DescribeCluster",
                "ClusterId",
                far_past.clone(),
                Some(format!("clusterId '{far_past}' is not valid.")),
            ),
            (
                "a cluster id of characters no minted id is drawn from, which the cluster \
                 surface reads itself",
                "DescribeCluster",
                "ClusterId",
                wide.clone(),
                None,
            ),
            (
                "a cluster id carrying a control character, read by that surface too",
                "DescribeCluster",
                "ClusterId",
                "j-ABCDEF\u{7}GHIJ".to_string(),
                None,
            ),
            (
                "a notebook execution id carrying a tab its pattern admits",
                "DescribeNotebookExecution",
                "NotebookExecutionId",
                "ex-ABCDEF\tGHIJ".to_string(),
                Some("notebookExecutionId 'ex-ABCDEF\tGHIJ' is not valid.".to_string()),
            ),
            (
                "a notebook execution id carrying a character outside the Basic Multilingual \
                 Plane",
                "DescribeNotebookExecution",
                "NotebookExecutionId",
                "ex-ABCDEF\u{ffff}GHIJ".to_string(),
                Some("notebookExecutionId 'ex-ABCDEF\u{ffff}GHIJ' is not valid.".to_string()),
            ),
            (
                "a scoping cluster id at the bound on a tag add that names a resource",
                "AddTags",
                "ClusterId",
                at_bound.clone(),
                None,
            ),
            (
                "a scoping cluster id past the bound on a tag add that names a resource",
                "AddTags",
                "ClusterId",
                past_bound.clone(),
                None,
            ),
            (
                "a scoping cluster id far past the bound on a tag removal that names a \
                 resource",
                "RemoveTags",
                "ClusterId",
                far_past.clone(),
                None,
            ),
            (
                "a persistent application UI id at the widest the surface serves",
                "DescribePersistentAppUI",
                "PersistentAppUIId",
                widest_ui_id.clone(),
                None,
            ),
            (
                "a persistent application UI id one character wider, quoted as the id it \
                 derives from",
                "DescribePersistentAppUI",
                "PersistentAppUIId",
                past_the_ui_width.clone(),
                Some(format!(
                    "persistentAppUIId 'j-{}' is not valid.",
                    "Q".repeat(LONGEST_PERSISTENT_APP_UI_ID - 1)
                )),
            ),
            (
                "a persistent application UI id carrying a character outside the class",
                "GetPersistentAppUIPresignedURL",
                "PersistentAppUIId",
                "p-5NHW8Q\u{2}Z3TRMB".to_string(),
                Some("persistentAppUIId 'j-5NHW8Q\u{2}Z3TRMB' is not valid.".to_string()),
            ),
            (
                "a persistent application UI id of no minted prefix, quoted as sent",
                "DescribePersistentAppUI",
                "PersistentAppUIId",
                at_bound.clone(),
                Some(format!("persistentAppUIId '{at_bound}' is not valid.")),
            ),
            (
                "an editor id at the bound, which its own surface judges",
                "ListNotebookExecutions",
                "EditorId",
                at_bound.clone(),
                None,
            ),
            (
                "an instance group id at the bound",
                "ListInstances",
                "InstanceGroupId",
                at_bound.clone(),
                Some(format!("instanceGroupId '{at_bound}' is not valid.")),
            ),
            (
                "an instance fleet id past the bound",
                "ListInstances",
                "InstanceFleetId",
                past_bound.clone(),
                Some(format!("instanceFleetId '{past_bound}' is not valid.")),
            ),
            (
                "a session id at the bound",
                "GetSession",
                "SessionId",
                at_bound.clone(),
                Some(format!("sessionId '{at_bound}' is not valid.")),
            ),
            (
                "a Studio id at the bound",
                "DescribeStudio",
                "StudioId",
                at_bound.clone(),
                Some(format!("studioId '{at_bound}' is not valid.")),
            ),
            (
                "a notebook execution id at the bound",
                "DescribeNotebookExecution",
                "NotebookExecutionId",
                at_bound.clone(),
                Some(format!("notebookExecutionId '{at_bound}' is not valid.")),
            ),
            (
                "a job flow id at the bound",
                "AddJobFlowSteps",
                "JobFlowId",
                at_bound.clone(),
                Some(format!("jobFlowId '{at_bound}' is not valid.")),
            ),
            (
                "an id Amazon EMR could have minted",
                "DescribeCluster",
                "ClusterId",
                "j-ABCDEFGHIJKLM".to_string(),
                None,
            ),
            (
                "a member that names no resource, at the same length",
                "CreateStudio",
                "Name",
                at_bound.clone(),
                None,
            ),
            (
                "a resource id, which carries no modelled bound",
                "AddTags",
                "ResourceId",
                at_bound.clone(),
                None,
            ),
        ];

        for (case, operation, member, sent, expected) in rows {
            let said = refusal(operation, member, &sent);
            assert_eq!(
                said, expected,
                "case {case:?}: expected {expected:?}, got {said:?}"
            );
        }

        // A value no string member can be read from, and a body that is no object, are
        // nothing this reading answers for.
        for (case, body) in [
            (
                "a cluster id sent as a number",
                ::serde_json::json!({ "ClusterId": 7 }),
            ),
            (
                "a body that is not an object",
                ::serde_json::json!(["ClusterId"]),
            ),
        ] {
            let said = unusable_identifier("DescribeCluster", &body);
            assert!(
                said.is_none(),
                "case {case:?}: expected no refusal, got {said:?}"
            );
        }
    }

    /// One row of the scoping table: the case, the operation, the resource the call names
    /// when it names one, the scoping value, and the sentence the refusal states.
    type ScopingRow = (
        &'static str,
        &'static str,
        Option<&'static str>,
        String,
        Option<String>,
    );

    /// RULE: a member an operation carries only to SCOPE the resolution of the member that
    /// names the resource the call is about is judged by nothing WHILE the request names that
    /// resource; a call naming none scopes nothing, so the scoping member is the only
    /// resource id it carries and is judged by the class like any other value of that member.
    ///
    /// The rows span both tag operations, a resource named and none named, the published
    /// bound, one below it, one past it and far past it, and a value of the class.
    #[test]
    fn a_scoping_identifier_is_judged_only_when_the_call_names_no_resource() {
        let at_bound = "Q".repeat(256);
        let below_bound = "Q".repeat(255);
        let past_bound = "Q".repeat(257);
        let far_past = "Q".repeat(4_096);
        let minted = "j-ABCDEFGHIJKLM".to_string();
        // (case, the operation, the resource the call names, the scoping value, the sentence)
        let rows: Vec<ScopingRow> = vec![
            (
                "a tag add naming a resource, scoped at the bound",
                "AddTags",
                Some("j-ABCDEFGHIJKLM"),
                at_bound.clone(),
                None,
            ),
            (
                "a tag add naming a resource, scoped past the bound",
                "AddTags",
                Some("j-ABCDEFGHIJKLM"),
                past_bound.clone(),
                None,
            ),
            (
                "a tag removal naming a resource, scoped far past the bound",
                "RemoveTags",
                Some("j-ABCDEFGHIJKLM"),
                far_past.clone(),
                None,
            ),
            (
                "a tag add naming no resource, scoped at the bound",
                "AddTags",
                None,
                at_bound.clone(),
                Some(format!("clusterId '{at_bound}' is not valid.")),
            ),
            (
                "a tag add naming no resource, scoped past the bound",
                "AddTags",
                None,
                past_bound.clone(),
                Some(format!("clusterId '{past_bound}' is not valid.")),
            ),
            (
                "a tag add naming no resource, scoped far past the bound",
                "AddTags",
                None,
                far_past.clone(),
                Some(format!("clusterId '{far_past}' is not valid.")),
            ),
            (
                "a tag removal naming no resource, scoped past the bound",
                "RemoveTags",
                None,
                past_bound.clone(),
                Some(format!("clusterId '{past_bound}' is not valid.")),
            ),
            (
                "a tag add naming no resource, scoped one below the bound",
                "AddTags",
                None,
                below_bound.clone(),
                None,
            ),
            (
                "a tag add naming no resource, scoped by an id Amazon EMR could have minted",
                "AddTags",
                None,
                minted.clone(),
                None,
            ),
        ];

        for (case, operation, resource, scoping, expected) in rows {
            let mut object = ::serde_json::json!({ "ClusterId": scoping });
            if let Some(resource) = resource {
                object[RESOURCE_ID] = ::serde_json::json!(resource);
            }
            let said = unusable_identifier(operation, &object);
            assert_eq!(
                said, expected,
                "case {case:?}: expected {expected:?}, got {said:?}"
            );
        }
    }
}

