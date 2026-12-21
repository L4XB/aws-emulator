// SPDX-License-Identifier: CC0-1.0

//! How many changes one `ChangeCidrCollection` request may carry, and how this service
//! states that list back when there are too many.
//!
//! # The count
//!
//! [`MAX_CHANGES`] is the count the API ACCEPTS, and it is reference data about this API
//! rather than a restatement of the model — see the evidence quoted on the constant. The
//! `@length` maximum the model declares for `CidrCollectionChanges` is the bound on the
//! FIELD: the request schema enforces that one as the content model of the `Changes`
//! element ([`crate::service::xml_schema::MAX_CHANGE_LIST_CHILDREN`]), and a body past it is
//! refused by the PARSE in the schema violation's own words. Both refusals are recorded, so
//! both layers exist; neither follows from the other.
//!
//! # Where each is answered
//!
//! The parse layer is in front of every request ([`crate::service::xml_schema`]). This one
//! is answered by the handler, over the list the request's own deserializer built — the
//! clause quotes that list, which is the only place the request's input is reported back,
//! and a handler holds it already. Nothing re-reads the body for it.
//!
//! What bounds the message is therefore the model: a list longer than the field's own
//! `@length` maximum never reaches a handler at all (the framework's constraint walk and
//! the request schema each refuse it first), so the list a clause quotes is bounded by that
//! maximum and not by the request.

use aws_smithy_schema_server::{Violation, ViolationKind};

use crate::ops::types::CidrCollectionChange;

/// The most changes one request may carry, as this API ANSWERS them.
///
/// RECORDED behaviour, and the only count consistent with the answers recorded for this
/// operation in the wire corpus this issue was derived from
/// (`cidr-collection-change-batch-size-bound`, and the teardown of
/// `route53-cidr-locations-next-token-length-bound`), set out step by step in the
/// "Resolution" section of
/// `issues/things-that-now-work/20261217T123620Z-route53-list-and-cidr-input-bounds-are-unenforced.md`:
///
/// * a request carrying exactly this many changes is SERVED (HTTP 200);
/// * a request carrying a single change more is REFUSED, stating `Member must have length
///   less than or equal to 100` — so the number is quoted from the service's own sentence
///   rather than chosen here;
/// * a `Changes` element carrying more children than the content model admits is refused by
///   the PARSE instead, in the schema violation's words
///   ([`crate::service::xml_schema::MAX_CHANGE_LIST_CHILDREN`]) — which is why the model's
///   own `@length` maximum is enforced there and this count here.
///
/// The model's `@length min 1 max 1000` on `CidrCollectionChanges`
/// (`smithy_query(query="shape",shape="CidrCollectionChanges")`) is therefore the FIELD's
/// bound, and this is the narrower count the API accepts inside it — the same layering the
/// pagination token of the CIDR collection listings has, where the model declares `@length
/// 0..1024` for the field and those APIs accept 256
/// ([`crate::service::pagination_token_bound::MAX_TOKEN_LENGTH`]), read off their answers
/// the same way.
pub const MAX_CHANGES: usize = 100;

/// The member path a clause about that list is stated at: the member's name in lowerCamel,
/// as the framework's own walk spells one
/// (`aws_smithy_schema_server::constraints::path::member`).
const CHANGES_MEMBER: &str = "changes";

/// The name the SERVICE prints one change under inside a clause, and the names it prints
/// that change's members under.
///
/// A constraint clause quotes a structure the way the AWS SDKs print a modelled one —
/// `<Name>(<member>=<value>, …)`, the form the shared walk renders a submitted structure in
/// ([`service_common::validation::SubmittedEcho`]) — and the names inside it are REFERENCE
/// DATA about this API rather than the model's own spellings: the shape the model calls
/// `CidrCollectionChange` is printed as `Change`, and its `CidrList` member as `cIDRList`,
/// which no rendering of the model's member name produces. Both are read off the refusal
/// this service is recorded answering, the way the other reference data of this service is
/// (`crate::service::STATED_VALUE_ORDERS`).
const PRINTED_CHANGE: &str = "Change";
const PRINTED_LOCATION_NAME: &str = "locationName";
const PRINTED_ACTION: &str = "action";
const PRINTED_CIDR_LIST: &str = "cIDRList";

/// One change as a clause prints it: the name this API publishes for the shape, and each
/// member beside the value the request carried for it.
fn printed_change(change: &CidrCollectionChange) -> String {
    format!(
        "{PRINTED_CHANGE}({PRINTED_LOCATION_NAME}={}, {PRINTED_ACTION}={}, \
         {PRINTED_CIDR_LIST}=[{}])",
        change.location_name,
        change.action,
        change.cidr_list.join(", ")
    )
}

/// The value a clause quotes for `changes`: the list the request submitted, printed the way
/// a clause prints a list of structures.
#[must_use]
pub fn printed_changes(changes: &[CidrCollectionChange]) -> String {
    let printed: Vec<String> = changes.iter().map(printed_change).collect();
    format!("[{}]", printed.join(", "))
}

/// The clause a request carrying `changes` earns from the accepted count, or `None` when
/// the request is inside it.
///
/// The clause is the framework's own rendering of a `@length` maximum
/// ([`Violation::message`], wrapped in the envelope the framework builds), so a list
/// refused here and a value refused by the constraint walk are stated in one voice: only
/// the count and the value half — the list the request carried — are this module's.
#[must_use]
pub fn over_the_change_maximum(changes: &[CidrCollectionChange]) -> Option<String> {
    if changes.len() <= MAX_CHANGES {
        return None;
    }
    aws_smithy_schema_server::envelope(&[Violation {
        path: CHANGES_MEMBER.to_string(),
        kind: ViolationKind::MaxLength(i64::try_from(MAX_CHANGES).unwrap_or(i64::MAX)),
        value: Some(printed_changes(changes)),
        sensitive: false,
    }])
}

#[cfg(test)]
mod tests {
    //! The clause a submitted list earns, with the envelope and the operation it refuses
    //! covered end to end by the crate's integration suite.

    use super::*;

    /// A list of `count` changes, each naming `location` and one block of its own.
    fn changes(count: usize, location: &str) -> Vec<CidrCollectionChange> {
        (0..count)
            .map(|index| CidrCollectionChange {
                location_name: location.to_string(),
                action: "PUT".to_string(),
                cidr_list: vec![format!("10.{}.{}.0/24", index / 256, index % 256)],
            })
            .collect()
    }

    /// RULE: a request carrying more changes than the API accepts earns the clause naming
    /// the member, the count and the list it submitted; one inside that count earns none.
    ///
    /// The rows span the counts at and around the accepted count.
    #[test]
    fn only_a_request_past_the_accepted_count_earns_the_clause() {
        for accepted in [1, MAX_CHANGES - 1, MAX_CHANGES] {
            assert_eq!(
                over_the_change_maximum(&changes(accepted, "edge_a")),
                None,
                "case {accepted} change(s): a list inside the accepted count earns no clause"
            );
        }
        for over in [MAX_CHANGES + 1, MAX_CHANGES + 64] {
            let submitted = changes(over, "edge_a");
            let clause = over_the_change_maximum(&submitted).unwrap_or_else(|| {
                panic!("case {over} changes: a list past the accepted count must earn a clause")
            });
            let expected = format!(
                "1 validation error detected: Value '{}' at '{CHANGES_MEMBER}' failed to \
                 satisfy constraint: Member must have length less than or equal to {MAX_CHANGES}",
                printed_changes(&submitted)
            );
            assert_eq!(
                clause, expected,
                "case {over} changes: expected the clause naming the member, the count and the \
                 submitted list"
            );
        }
    }

    /// RULE: the list is printed the way the AWS SDKs print a list of modelled structures —
    /// each member under the name this API publishes for it, in the order the request
    /// carried them.
    ///
    /// The rows span the blocks one change carries, since that member is itself a list.
    #[test]
    fn the_submitted_list_is_printed_as_the_sdks_print_one() {
        let one = CidrCollectionChange {
            location_name: "edge_a".to_string(),
            action: "PUT".to_string(),
            cidr_list: vec!["10.0.0.0/24".to_string()],
        };
        let several = CidrCollectionChange {
            location_name: "site-b".to_string(),
            action: "DELETE_IF_EXISTS".to_string(),
            cidr_list: vec!["2001:db8::/32".to_string(), "198.51.100.0/24".to_string()],
        };
        let none = CidrCollectionChange {
            location_name: "edge_c".to_string(),
            action: "PUT".to_string(),
            cidr_list: Vec::new(),
        };
        assert_eq!(
            printed_changes(&[one, several, none]),
            "[Change(locationName=edge_a, action=PUT, cIDRList=[10.0.0.0/24]), \
             Change(locationName=site-b, action=DELETE_IF_EXISTS, \
             cIDRList=[2001:db8::/32, 198.51.100.0/24]), \
             Change(locationName=edge_c, action=PUT, cIDRList=[])]",
            "expected each change printed under the names this API publishes"
        );
        assert_eq!(
            printed_changes(&[]),
            "[]",
            "an empty list prints as the empty list"
        );
    }
}
