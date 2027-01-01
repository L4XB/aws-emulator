// SPDX-License-Identifier: CC0-1.0

//! A union-typed member a request carries with NO member set, which is a member it does not
//! state.
//!
//! # The rule this module implements
//!
//! A union is a CHOICE among its members, so a body that carries one with no member inside it
//! (`"authentication": {}`) makes no choice: it carries no value for that member, exactly as a
//! body that states the member with `null` does
//! (`::service_common::stated_nulls::with_nulls_unstated`, the same rule for the other way a
//! body states nothing). The request is therefore read as one that left the member unstated —
//! an optional member is simply unset, and a member the model requires is reported absent by
//! the framework's own machinery.
//!
//! The framework's codec reads it the other way: the generated union read takes the members
//! the body states and fails when it states none, with an error carrying no violation, so the
//! whole request is refused for a member that has no value to judge.
//!
//! [`with_unions_unstated`] closes that gap by UNSTATING those members: the request is rebuilt
//! without them, and the operation reads that request through the same deserializer, the same
//! constraint walk and the same handler as any other. Nothing here decides what a union is or
//! where one sits — the positions are the ones the shared walk reported for THIS operation's
//! own input shapes (`::service_common::unstated_members`), and the only thing done with them
//! is to remove what the body carries there.
//!
//! A union carrying MORE THAN ONE member is a different thing and is not touched here: two
//! members state no value the shape can carry, which is the refusal
//! [`super::union_arity`] answers.
//!
//! # What is not removed
//!
//! A union carried as an ELEMENT of a list or as the ENTRY of a map is left exactly as the
//! caller sent it: the position or the KEY it sits at is part of what the request states — an
//! `interfaces` key "is the id of an interface the extension declares" — so removing the
//! member would drop what the caller named there along with the choice it did not make.
//! [`stated_as_a_member`] is that question, which the front asks before it decides whether
//! such a union can be unstated at all. So is a position the body does not carry as a member
//! of a record, and a request whose body is not a JSON object or cannot be replayed — all of
//! which are handed on unchanged, so this module can only ever remove a member the walk named.

use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_types::body::SdkBody;
use serde_json::{Map, Value};

/// The segment the shared walk puts between a COLLECTION and one of its elements, which a
/// body does not carry: the entry itself is named by its key (`interfaces.httpApi.member` is
/// the `httpApi` entry of the `interfaces` map).
pub(super) const COLLECTION_STEP: &str = "member";

/// The header whose value is the length of the body it declares, so a rebuilt body carries
/// its own.
const CONTENT_LENGTH: &str = "content-length";

/// Whether `path` names a member of a RECORD, rather than an element or an entry of a
/// collection: the walk puts [`COLLECTION_STEP`] last for the latter, where the key or the
/// position the value sits at is part of what the request states (see the module header).
#[must_use]
pub(super) fn stated_as_a_member(path: &str) -> bool {
    path.split('.').next_back() != Some(COLLECTION_STEP)
}

/// `req` with the member at each of `paths` removed from its body, or `None` when its body
/// carries none of them — in which case the request is read exactly as it arrived.
///
/// `paths` are dotted member paths as the shared walk spells them, each naming a union-typed
/// member the request carried with no member set. A path naming an element or an entry of a
/// collection rather than a member of a record removes nothing ([`stated_as_a_member`]).
#[must_use]
pub(super) fn with_unions_unstated(req: &RtRequest, paths: &[String]) -> Option<RtRequest> {
    // A request that named no such position is handed on without its body being read as a
    // document at all, which is what the ordinary request pays here.
    if paths.is_empty() {
        return None;
    }
    let stated = req.body().bytes()?;
    let mut members: Map<String, Value> = serde_json::from_slice(stated).ok()?;
    let unstated = paths
        .iter()
        .fold(false, |any, path| any | unstated_at(&mut members, path));
    if !unstated {
        return None;
    }
    let mut rebuilt = req.try_clone()?;
    let body = Value::Object(members).to_string();
    // The declared length belongs to the body it declares, so a request carrying one carries
    // the rebuilt body's length.
    if rebuilt.headers().get(CONTENT_LENGTH).is_some() {
        rebuilt
            .headers_mut()
            .insert(CONTENT_LENGTH, body.len().to_string());
    }
    *rebuilt.body_mut() = SdkBody::from(body);
    Some(rebuilt)
}

/// Remove the member `path` names from `members`, descending through the records above it;
/// `true` when the body carried it.
///
/// The collection steps are dropped first ([`COLLECTION_STEP`]), so the last step left is the
/// member name the body carries the value under, and the steps before it are the records to
/// descend through. A step the body does not carry as a record, an element of a list among
/// them, stops the descent and removes nothing, and so does a path naming the element or the
/// entry of a collection itself ([`stated_as_a_member`]).
fn unstated_at(members: &mut Map<String, Value>, path: &str) -> bool {
    if !stated_as_a_member(path) {
        return false;
    }
    let mut steps = path.split('.').filter(|step| *step != COLLECTION_STEP);
    let Some(mut named) = steps.next() else {
        return false;
    };
    let mut holder = members;
    for step in steps {
        holder = match holder.get_mut(named) {
            Some(Value::Object(nested)) => nested,
            _ => return false,
        };
        named = step;
    }
    holder.remove(named).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One request carrying `body` as its JSON payload, as the front is handed it.
    fn request(body: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::from(body.to_string()));
        req.headers_mut()
            .insert(CONTENT_LENGTH, body.len().to_string());
        req
    }

    /// The body of `req` as text.
    fn body_of(req: &RtRequest) -> String {
        String::from_utf8(req.body().bytes().expect("a replayable body").to_vec())
            .expect("a UTF-8 body")
    }

    /// RULE: the member the walk named is removed from the record that carries it, whatever
    /// depth it sits at, and everything else the body carries is kept exactly as sent.
    ///
    /// The rows differ along what the rule generalises over: the depth of the member, a member
    /// of the request itself, a member inside one entry of a map (with the walk's collection
    /// step dropped), several positions at once, the entry of a map itself, and the forms that
    /// name nothing the body carries.
    #[test]
    fn the_named_member_is_removed_and_the_rest_of_the_body_is_kept() {
        // (case, the paths the walk named, the body as sent, the body the request is read as)
        let rows: Vec<(&str, Vec<&str>, &str, Option<&str>)> = vec![
            (
                "a union nested in structures alone",
                vec!["extensionDefaults.interfaceDefaults.http.authentication"],
                r#"{"extensionDefaults":{"interfaceDefaults":{"http":{"authentication":{}}}}}"#,
                Some(r#"{"extensionDefaults":{"interfaceDefaults":{"http":{}}}}"#),
            ),
            (
                "the same union beside a member the request keeps",
                vec!["extensionDefaults.interfaceDefaults.http.authentication"],
                r#"{"name":"audit","extensionDefaults":{"executionRole":"","interfaceDefaults":{"http":{"authentication":{}}}}}"#,
                Some(
                    r#"{"extensionDefaults":{"executionRole":"","interfaceDefaults":{"http":{}}},"name":"audit"}"#,
                ),
            ),
            (
                "one entry of a map, whose key the request states as well",
                vec!["interfaces.httpApi.member"],
                r#"{"interfaces":{"httpApi":{}}}"#,
                None,
            ),
            (
                "a union inside one entry of a map",
                vec!["interfaces.httpApi.member.http.authentication"],
                r#"{"interfaces":{"httpApi":{"http":{"authentication":{}}}}}"#,
                Some(r#"{"interfaces":{"httpApi":{"http":{}}}}"#),
            ),
            (
                "two positions named at once, one of them an entry of a map",
                vec![
                    "interfaces.httpApi.member",
                    "interfaces.serviceSdk.member.http.authentication",
                ],
                r#"{"interfaces":{"httpApi":{},"serviceSdk":{"http":{"authentication":{}}}}}"#,
                Some(r#"{"interfaces":{"httpApi":{},"serviceSdk":{"http":{}}}}"#),
            ),
            (
                "a member the request does not carry",
                vec!["extensionDefaults.interfaceDefaults.http.authentication"],
                r#"{"extensionDefaults":{"interfaceDefaults":{}}}"#,
                None,
            ),
            (
                "a step the body carries as a list rather than a record",
                vec!["approve.0"],
                r#"{"approve":["secretsmanager"]}"#,
                None,
            ),
            (
                "no position named at all",
                vec![],
                r#"{"extensionDefaults":{"interfaceDefaults":{"http":{"authentication":{}}}}}"#,
                None,
            ),
            (
                "a body that is not an object",
                vec!["authentication"],
                r#"["authentication"]"#,
                None,
            ),
            (
                "a body that is not JSON at all",
                vec!["authentication"],
                "not-json",
                None,
            ),
        ];

        for (case, paths, sent, expected) in rows {
            let paths: Vec<String> = paths.iter().map(|path| (*path).to_string()).collect();
            let rebuilt = with_unions_unstated(&request(sent), &paths);
            match expected {
                None => assert!(
                    rebuilt.is_none(),
                    "case {case:?}: expected the request to be read as it arrived, got {:?}",
                    rebuilt.as_ref().map(body_of)
                ),
                Some(expected) => {
                    let rebuilt = rebuilt.unwrap_or_else(|| {
                        panic!("case {case:?}: expected the request to be rebuilt")
                    });
                    let body = body_of(&rebuilt);
                    // Compared as DOCUMENTS: the rebuilt body states the same members as
                    // `expected`, whatever order the serializer writes its keys in.
                    let stated: Value = serde_json::from_str(&body)
                        .unwrap_or_else(|_| panic!("case {case:?}: a JSON body, got {body}"));
                    let wanted: Value = serde_json::from_str(expected)
                        .unwrap_or_else(|_| panic!("case {case:?}: a JSON expectation"));
                    assert_eq!(
                        stated, wanted,
                        "case {case:?}: expected {expected}, got {body}"
                    );
                    assert_eq!(
                        rebuilt.headers().get(CONTENT_LENGTH),
                        Some(body.len().to_string().as_str()),
                        "case {case:?}: expected the rebuilt body's own length, got {body}"
                    );
                }
            }
        }
    }
}
