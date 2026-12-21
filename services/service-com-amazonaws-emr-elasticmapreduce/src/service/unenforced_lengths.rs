// SPDX-License-Identifier: CC0-1.0

//! The string members whose modelled `@length` Amazon EMR does not apply the way the
//! boundary would, and how the value the caller sent reaches the handler anyway.
//!
//! ## The rule
//!
//! A `@length` the model writes on a member is a bound on what the member may CARRY, and
//! Amazon EMR enforces it where the member decides the answer. Two classes of member are not
//! answered by the boundary's constraint envelope at all:
//!
//! * a member that decides nothing the service has to bound, recorded being served as sent
//!   whatever its length: `CreateStudio$IdpRelayStateParameterName` ("the name that your
//!   identity provider (IdP) uses for its RelayState parameter") is stored and read back byte
//!   for byte, at 256 characters and past them, and the Studio is created either way;
//! * an IDENTIFIER member Amazon EMR refuses with its OWN sentence rather than with the
//!   boundary's counted constraint envelope: the `EditorId` the notebook surface takes names
//!   an editor Amazon EMR MINTED, so a value no editor id could be — one past the width of a
//!   minted id, which is every value past this bound — is refused as the identifier it is
//!   not ([`crate::state::malformed_editor_id_message`]), recorded naming the member and
//!   quoting the value, which is the refusal the handler answers once the value reaches it;
//! * an identifier member an operation carries to SCOPE another member by: the `ClusterId`
//!   that "scopes the tag operation" is not the resource being tagged — `ResourceId` is — and
//!   a tag call NAMING a resource is recorded being ACCEPTED with a scoping value at that
//!   bound and past it, the tags landing on the resource `ResourceId` names, so nothing of its
//!   length is answered for either ([`super::identifier_class`] leaves such a member alone as
//!   well). A call that names no resource scopes nothing, so that member is the only resource
//!   id it carries and keeps its bound, judged as the identifier it is by the class the ids of
//!   that member are drawn from.
//!
//! Every other member of this service keeps its bound as the boundary states it: a value past
//! it is refused by the framework's own walk, in this service's wording — and a member that
//! carries an identifier of a surface with no shape reading of its own is refused by the
//! service itself, in its own words, from the bound on down ([`super::identifier_class`]).
//!
//! ## Why a seam in front of the walk
//!
//! The framework's centralized walk is deserialize -> validate -> handle, and the validate
//! step enforces every constraint the model declares before a handler runs, so no handler
//! can serve a request a modelled bound has already refused, and
//! `Service::override_refusal` can only reword such a refusal — the same gap
//! [`super::reserved_pagination`] closes for a reserved pagination member, and closed the
//! same way. What this module does is take the member OUT of the body the walk reads, and
//! carry the value the caller sent beside the request instead ([`value_as_sent`]), so the
//! handler that stores or scopes by it sees exactly what arrived.
//!
//! Nothing else of the request changes: the path, the method, the headers and every other
//! member travel on, and the handler, every other constraint and the modelled status stay
//! the framework's. A value the bound ADMITS is never touched — the body reaches the walk as
//! it arrived — so this seam is reached only by a request the framework would otherwise
//! refuse.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::ServerHttpProtocol;

/// One member whose modelled `@length` this service does not enforce: the operation that
/// carries it, the member as the wire spells it, the longest value the bound admits, and the
/// member whose presence the rule is conditioned on.
struct UnenforcedLength {
    /// The operation the request was routed to, as the routing table names it.
    operation: &'static str,
    /// The input member, as this service's one protocol (awsJson1_1) spells it in the body.
    member: &'static str,
    /// The longest value the modelled `@length` on the member's target admits, counted in
    /// CHARACTERS the way that constraint counts them, and so the bound past which the
    /// framework's walk would refuse the request.
    longest: usize,
    /// The member this one is carried past its bound FOR, when the rule holds only while the
    /// request names it: a scoping member goes unbounded while it scopes the resolution of the
    /// member that names the resource the call is about, and keeps its bound on a call that
    /// names none ([`super::identifier_class`]). `None` for a member whose bound is never
    /// answered for.
    scopes: Option<&'static str>,
}

/// The member `CreateStudio` carries "the name that your identity provider (IdP) uses for
/// its RelayState parameter" in, as the wire spells it.
///
/// Named here, beside the row that carries it, so the seam and the handler that reads the
/// value back name the member once ([`value_as_sent`]).
pub const IDP_RELAY_STATE_PARAMETER_NAME: &str = "IdpRelayStateParameterName";

/// The member the notebook surface names an EMR Studio editor by, as the wire spells it,
/// named here for the same reason.
pub const EDITOR_ID: &str = "EditorId";

/// The member a tag operation SCOPES by, as the wire spells it, named here for the same
/// reason.
pub const CLUSTER_ID: &str = "ClusterId";

/// Every member of this service that is carried past its modelled bound to the handler.
///
/// Source: `smithy_query(query="operation", operation="CreateStudio,ListNotebookExecutions,
/// StartNotebookExecution,AddTags,RemoveTags")` — `IdpRelayStateParameterName` and `EditorId`
/// both target `XmlStringMaxLen256` and the tag operations' `ClusterId` targets `ClusterId`,
/// all three `@length {min: 0, max: 256}`. Each row's recorded behaviour is written in this
/// module's docs.
const UNENFORCED_LENGTHS: &[UnenforcedLength] = &[
    UnenforcedLength {
        operation: "CreateStudio",
        member: IDP_RELAY_STATE_PARAMETER_NAME,
        longest: 256,
        scopes: None,
    },
    UnenforcedLength {
        operation: "ListNotebookExecutions",
        member: EDITOR_ID,
        longest: 256,
        scopes: None,
    },
    UnenforcedLength {
        operation: "StartNotebookExecution",
        member: EDITOR_ID,
        longest: 256,
        scopes: None,
    },
    UnenforcedLength {
        operation: "AddTags",
        member: CLUSTER_ID,
        longest: 256,
        scopes: Some(super::identifier_class::RESOURCE_ID),
    },
    UnenforcedLength {
        operation: "RemoveTags",
        member: CLUSTER_ID,
        longest: 256,
        scopes: Some(super::identifier_class::RESOURCE_ID),
    },
];

tokio::task_local! {
    /// The values taken out of the body for the scope of the run that serves them, one
    /// `(member, value)` pair per member, as the caller sent them.
    static AS_SENT: Vec<(&'static str, String)>;
}

/// The value the caller sent for `member`, when it was taken out of the body because the
/// modelled bound on that member would have refused the request.
///
/// `None` for every other request, which is what a handler reading the member off its own
/// deserialized input already has: the request carried no such value, carried one the bound
/// admits, or is not being served through this service's own scope at all.
#[must_use]
pub fn value_as_sent(member: &str) -> Option<String> {
    AS_SENT
        .try_with(|carried| {
            carried
                .iter()
                .find(|(carried, _)| *carried == member)
                .map(|(_, value)| value.clone())
        })
        .ok()
        .flatten()
}

/// Serve `operation` with `carried` in scope, so the handler reads back what the caller sent
/// for a member this seam took out of the body ([`value_as_sent`]).
pub(super) fn serving<F: ::std::future::Future>(
    carried: Vec<(&'static str, String)>,
    operation: F,
) -> impl ::std::future::Future<Output = F::Output> {
    AS_SENT.scope(carried, operation)
}

/// `req` with every member past a bound this service does not enforce taken out of its body,
/// beside the values that were taken — or `None` where there is nothing to take, which is
/// every other request.
///
/// `None` covers: an operation carrying no such member, a request carrying none of them, a
/// value the bound admits, a value the member's modelled type cannot be read from (no value
/// of it in any form, which stays the request layer's own refusal), a body that is not a JSON
/// object, and a request this emulator cannot rebuild.
#[must_use]
pub fn without_values_past_an_unenforced_length(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<(RtRequest, Vec<(&'static str, String)>)> {
    let operation = protocol.routing_key(req).ok()?;
    let unenforced: Vec<&UnenforcedLength> = UNENFORCED_LENGTHS
        .iter()
        .filter(|unenforced| unenforced.operation == operation)
        .collect();
    if unenforced.is_empty() {
        return None;
    }
    let body = req.body().bytes()?;
    let (taken, carried) = body_without_the_unenforced_members(body, &unenforced)?;
    let Some(mut served) = req.try_clone() else {
        // A body this request cannot replay cannot be carried into a rewritten one, so the
        // request is served exactly as it arrived — which is the walk's refusal of the value
        // the member carries. Traced, because it is the one path where this rule is not
        // applied.
        ::tracing::warn!(
            operation,
            "a member past a bound Amazon EMR does not enforce was left as the caller sent \
             it: the request cannot be rebuilt"
        );
        return None;
    };
    // A length the client advertised is corrected, so nothing downstream frames the
    // shortened body by the length of the one that arrived.
    if served.headers().get("content-length").is_some() {
        let length = taken.len().to_string();
        let _ = served.headers_mut().try_insert("content-length", length);
    }
    *served.body_mut() = SdkBody::from(taken);
    Some((served, carried))
}

/// `body` with every member of `unenforced` whose value is past its own bound removed,
/// beside those values — or `None` when it carries no such value, so a request every bound
/// admits is never rebuilt.
///
/// The value is read exactly as the member is deserialized: a number, an object or a list is
/// no string at all and is left to the layer that refuses it. A member whose rule holds only
/// while the request names another ([`UnenforcedLength::scopes`]) is left in the body on a
/// request that names none, so the value reaches the layer that judges it as the identifier
/// it is. Every member that stays is carried over as the request spelled it.
fn body_without_the_unenforced_members(
    body: &[u8],
    unenforced: &[&UnenforcedLength],
) -> Option<(String, Vec<(&'static str, String)>)> {
    let mut object = match ::serde_json::from_slice::<::serde_json::Value>(body).ok()? {
        ::serde_json::Value::Object(object) => object,
        _ => return None,
    };
    let mut carried: Vec<(&'static str, String)> = Vec::new();
    for unenforced in unenforced {
        if unenforced.scopes.is_some_and(|scoped| {
            object
                .get(scoped)
                .and_then(::serde_json::Value::as_str)
                .is_none()
        }) {
            continue;
        }
        let past = object
            .get(unenforced.member)
            .and_then(::serde_json::Value::as_str)
            .filter(|sent| sent.chars().count() > unenforced.longest)
            .map(::std::string::ToString::to_string);
        if let Some(sent) = past {
            object.remove(unenforced.member);
            carried.push((unenforced.member, sent));
        }
    }
    (!carried.is_empty()).then(|| (::serde_json::Value::Object(object).to_string(), carried))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The members and their bounds, read off the one table above so the cases cannot
    /// disagree with what the seam applies.
    fn unenforced(operation: &str) -> Vec<&'static UnenforcedLength> {
        UNENFORCED_LENGTHS
            .iter()
            .filter(|unenforced| unenforced.operation == operation)
            .collect()
    }

    /// RULE: the member is taken out of the body exactly for a value its own bound would
    /// refuse, the value is carried as sent, and every other member is carried over — except
    /// a member whose rule holds only while the request names the member it scopes, which
    /// keeps its bound on a call that names none. The rows span the published bound, one past
    /// it, far past it, a multi-byte value counted in characters rather than bytes, a scoping
    /// value with and without the resource it scopes, a value no string member can be read
    /// from and a body carrying no such member at all.
    #[test]
    fn only_a_value_past_the_bound_is_taken_out_of_the_body() {
        let at_bound = "R".repeat(256);
        let past_bound = "R".repeat(257);
        let far_past = "R".repeat(4_096);
        // 200 three-byte characters: 200 CHARACTERS, 600 bytes, so a bound counted in bytes
        // would take it out and one counted in characters leaves it.
        let wide = "\u{4e2d}".repeat(200);
        // (case, operation, the body a client sent, the value the handler is served)
        let rows: Vec<(&str, &str, String, Option<String>)> = vec![
            (
                "no relay state at all",
                "CreateStudio",
                r#"{"Name":"studio"}"#.to_string(),
                None,
            ),
            (
                "a relay state at the published bound",
                "CreateStudio",
                format!(r#"{{"IdpRelayStateParameterName":"{at_bound}"}}"#),
                None,
            ),
            (
                "a relay state one character past the bound",
                "CreateStudio",
                format!(r#"{{"IdpRelayStateParameterName":"{past_bound}"}}"#),
                Some(past_bound.clone()),
            ),
            (
                "a relay state far past the bound",
                "CreateStudio",
                format!(r#"{{"IdpRelayStateParameterName":"{far_past}"}}"#),
                Some(far_past.clone()),
            ),
            (
                "a multi-byte relay state the character bound admits",
                "CreateStudio",
                format!(r#"{{"IdpRelayStateParameterName":"{wide}"}}"#),
                None,
            ),
            (
                "an editor id past the bound on the listing",
                "ListNotebookExecutions",
                format!(r#"{{"EditorId":"{past_bound}"}}"#),
                Some(past_bound.clone()),
            ),
            (
                "an editor id the bound admits on the listing",
                "ListNotebookExecutions",
                format!(r#"{{"EditorId":"{at_bound}"}}"#),
                None,
            ),
            (
                "an editor id past the bound on the start",
                "StartNotebookExecution",
                format!(r#"{{"EditorId":"{past_bound}","RelativePath":"n.ipynb"}}"#),
                Some(past_bound.clone()),
            ),
            (
                "a scoping cluster id past the bound on a tag add",
                "AddTags",
                format!(r#"{{"ResourceId":"j-ABCDEFGHIJKLM","ClusterId":"{past_bound}"}}"#),
                Some(past_bound.clone()),
            ),
            (
                "a scoping cluster id the bound admits on a tag add",
                "AddTags",
                format!(r#"{{"ResourceId":"j-ABCDEFGHIJKLM","ClusterId":"{at_bound}"}}"#),
                None,
            ),
            (
                "a scoping cluster id past the bound on a tag removal",
                "RemoveTags",
                format!(r#"{{"ResourceId":"j-ABCDEFGHIJKLM","ClusterId":"{far_past}"}}"#),
                Some(far_past.clone()),
            ),
            (
                "a scoping cluster id past the bound on a tag add that names no resource",
                "AddTags",
                format!(r#"{{"ClusterId":"{past_bound}"}}"#),
                None,
            ),
            (
                "a scoping cluster id far past the bound on a tag removal that names no \
                 resource",
                "RemoveTags",
                format!(r#"{{"TagKeys":["env"],"ClusterId":"{far_past}"}}"#),
                None,
            ),
            (
                "a relay state no string member can be read from",
                "CreateStudio",
                r#"{"IdpRelayStateParameterName":7}"#.to_string(),
                None,
            ),
            (
                "a body that is not an object",
                "CreateStudio",
                r#"["IdpRelayStateParameterName"]"#.to_string(),
                None,
            ),
        ];

        for (case, operation, sent, expected) in rows {
            let taken =
                body_without_the_unenforced_members(sent.as_bytes(), &unenforced(operation));
            let carried = taken
                .as_ref()
                .and_then(|(_, carried)| carried.first().map(|(_, value)| value.clone()));
            assert_eq!(
                carried, expected,
                "case {case:?}: expected the carried value to be {expected:?}, got {carried:?}"
            );
            // The member is gone from the served body exactly when its value was carried,
            // and every other member the request sent is still there.
            if let Some((served, carried)) = taken {
                let object: ::serde_json::Value =
                    ::serde_json::from_str(&served).expect("the rewritten body is JSON");
                for (member, _) in &carried {
                    assert!(
                        object.get(member).is_none(),
                        "case {case:?}: {member} must be out of the served body, got {served}"
                    );
                }
                let original: ::serde_json::Value =
                    ::serde_json::from_str(&sent).expect("the sent body is JSON");
                for member in original.as_object().into_iter().flat_map(|sent| sent.keys()) {
                    let taken_out = carried.iter().any(|(carried, _)| carried == member);
                    assert_eq!(
                        object.get(member).is_some(),
                        !taken_out,
                        "case {case:?}: {member} must be served exactly when it was not \
                         carried, got {served}"
                    );
                }
            }
        }
    }
}
