// SPDX-License-Identifier: CC0-1.0

//! How this service words a value outside a member's modelled `@length`.
//!
//! A member carrying a `@length` — the element count of a list, or the length of a string
//! inside one — is walked by the framework while the request is validated, so a value outside
//! the bound is refused BEFORE the handler runs: structurally, a [`Refusal::Invalid`] carrying
//! a [`ViolationKind::MinLength`] or [`ViolationKind::MaxLength`] at the member's path. The
//! framework's own wording reports the bound and the length that missed it under the generic
//! validation code, which is a code NO operation of this service models: a client catching the
//! modelled `InvalidParameterValueException` or `InvalidParameterCombinationException` never
//! catches it, so the repair logic keyed on those classes is dead code against a list that is
//! too long or too short. ElastiCache states such a request as the fault IT calls it — HTTP
//! 400, `InvalidParameterValue` for a value its own member cannot hold, and
//! `InvalidParameterCombination` where the remedy lies across two members — with the sentence
//! it words for that fault.
//!
//! The rule is therefore the one [`super::enum_value`] states for the sibling class of
//! modelled constraint, and this module is the same shape: a TABLE ([`WORDED_MEMBERS`]) keyed
//! by the member the violation is at and the bound it missed, holding the code and the
//! sentence the service answers with. The bound is part of the key because the two ends of one
//! `@length` are different faults: a list that names too MANY values is a bad value, while a
//! user-id list that names NONE is the request asking for no change at all.
//!
//! Two of this API's `@length` bounds are deliberately NOT here, because the service's own rule
//! is not the modelled per-member one: the update-action target lists bound the COMBINED number
//! of replication groups and cache clusters a call may name, which no per-member walk can see,
//! so those members keep their constraints off the boundary walk altogether (`skip_validation`
//! on the three operations' inputs) and their handlers apply the combined bound
//! ([`super::batch_update_targets`]).
//!
//! A member the table does not hold keeps the framework's whole answer: unlike an enum
//! violation, whose code and sentence are the class's own for every member of this API
//! ([`super::enum_value`]), which end of which bound a request missed is a different fault from
//! member to member — a list that is too long is a bad value, a list that names nothing is a
//! request asking for nothing — so a member joins the table when the fault AWS answers and the
//! sentence it words are known.

use smithy_server_runtime::{Refusal, Refused, ViolationKind};

/// The awsQuery error code ElastiCache names a bad parameter value with, which is what the
/// `InvalidParameterValueException` the operations taking these members model renders as.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The awsQuery error code ElastiCache names an incompatible — or incomplete — set of
/// parameters with, which is what `InvalidParameterCombinationException` renders as.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";

/// `ServiceUpdateStatus`: more statuses than the filter takes. Wholly fixed text, naming
/// neither the count the request sent nor the bound it passed.
pub const TOO_MANY_SERVICE_UPDATE_STATUSES: &str =
    "Too many values provided for service update status.";

/// `UpdateActionStatus`: the same sentence for the sibling status filter of the same
/// operation.
///
/// INFERRED from that sibling rather than observed, the way [`super::enum_value`] words this
/// member's bad-value sentence: the two filters are the same kind of member of one operation,
/// so the service states their count bound the same way. A later recording corrects the
/// wording here.
pub const TOO_MANY_UPDATE_ACTION_STATUSES: &str =
    "Too many values provided for update action status.";

/// A user-id list member holding no user id: either an element that is the empty string, or —
/// where the request's own remedy is to name one — a list naming nothing at all. Wholly fixed
/// text, naming neither the member nor the position.
pub const USER_ID_REQUIRED: &str = "User id is required.";

/// `ModifyUserGroup`: the change names no user to add and none to remove. The remedy lies
/// across the two members rather than in either one, which is why the service answers the
/// combination class — and why the sentence names neither member, but the list of identifiers
/// both carry.
pub const USER_IDENTIFIERS_REQUIRED: &str =
    "Please specify the list of user identifiers to be added or removed.";

/// Which end of a `@length` a row is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bound {
    /// The value is SHORTER than the minimum — an empty list, or an empty element.
    Minimum,
    /// The value is LONGER than the maximum.
    Maximum,
}

/// One member whose `@length` refusal this service words itself.
///
/// A named record rather than a tuple, so each part says what it is where it is read.
struct WordedMember {
    /// The member, as [`super::member_path::member_path`] spells the position the violation is
    /// at: lowerCamel, the step into a collection spelled `member`, and no element position.
    member: &'static str,
    /// Which end of the bound this row words.
    bound: Bound,
    /// The awsQuery code the refusal carries — the fault class the service calls it.
    code: &'static str,
    /// The sentence the refusal carries. Fixed text: the service states the rule the request
    /// broke rather than the length that broke it.
    sentence: &'static str,
}

/// Every member of this API whose `@length` refusal ElastiCache words itself.
///
/// The status filters are `DescribeServiceUpdates` and `DescribeUpdateActions`'
/// `ServiceUpdateStatus` (`@length(min: 0, max: 3)`) and the latter's `UpdateActionStatus`
/// (`@length(min: 0, max: 9)`), so a count past the bound arrives at the LIST member itself.
///
/// The user-id lists are `CreateUserGroup$UserIds` and `ModifyUserGroup$UserIdsToAdd` /
/// `UserIdsToRemove`, all three targeting `UserIdListInput` — `@length(min: 1)` over a `UserId`
/// that is itself `@length(min: 1)` (`smithy_query(query="shape", shape="UserIdListInput")`) —
/// so an empty ELEMENT arrives at `<member>.member` and an empty LIST at the member itself.
/// Which class the empty list is answered under is the operation's own: a modify naming no id
/// in EITHER list is asking for nothing, which is the combination across the two members, while
/// a create's `UserIds` is one member that carries no id — and `CreateUserGroup` models no
/// combination error at all (`smithy_query(query="operation",
/// operation="CreateUserGroup,ModifyUserGroup")`).
const WORDED_MEMBERS: &[WordedMember] = &[
    WordedMember {
        member: "serviceUpdateStatus",
        bound: Bound::Maximum,
        code: INVALID_PARAMETER_VALUE,
        sentence: TOO_MANY_SERVICE_UPDATE_STATUSES,
    },
    WordedMember {
        member: "updateActionStatus",
        bound: Bound::Maximum,
        code: INVALID_PARAMETER_VALUE,
        sentence: TOO_MANY_UPDATE_ACTION_STATUSES,
    },
    WordedMember {
        member: "userIds.member",
        bound: Bound::Minimum,
        code: INVALID_PARAMETER_VALUE,
        sentence: USER_ID_REQUIRED,
    },
    WordedMember {
        member: "userIds",
        bound: Bound::Minimum,
        code: INVALID_PARAMETER_VALUE,
        sentence: USER_ID_REQUIRED,
    },
    WordedMember {
        member: "userIdsToAdd.member",
        bound: Bound::Minimum,
        code: INVALID_PARAMETER_VALUE,
        sentence: USER_ID_REQUIRED,
    },
    WordedMember {
        member: "userIdsToRemove.member",
        bound: Bound::Minimum,
        code: INVALID_PARAMETER_VALUE,
        sentence: USER_ID_REQUIRED,
    },
    WordedMember {
        member: "userIdsToAdd",
        bound: Bound::Minimum,
        code: INVALID_PARAMETER_COMBINATION,
        sentence: USER_IDENTIFIERS_REQUIRED,
    },
    WordedMember {
        member: "userIdsToRemove",
        bound: Bound::Minimum,
        code: INVALID_PARAMETER_COMBINATION,
        sentence: USER_IDENTIFIERS_REQUIRED,
    },
];

/// How this service words `refusal` when it is a value outside a modelled `@length` at a member
/// [`WORDED_MEMBERS`] holds, or `None` to leave it to the renderer that would otherwise answer.
///
/// Only a LENGTH violation is reworded, and only at those members: a request refused for
/// anything else keeps the diagnosis that names what it failed.
pub fn length_value_refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    // The FIRST such violation, which is the member a caller fixing the request changes next.
    // One value can miss two constraints at once — the empty element of a user-id list misses
    // the member's minimum AND its pattern — and the length is what the service answers,
    // because a value that is not there has no form to judge.
    let worded = violations.iter().find_map(|violation| {
        let bound = match violation.kind {
            ViolationKind::MinLength(_) => Bound::Minimum,
            ViolationKind::MaxLength(_) => Bound::Maximum,
            _ => return None,
        };
        let member = super::member_path::member_path(violation);
        WORDED_MEMBERS
            .iter()
            .find(|worded| worded.member == member && worded.bound == bound)
    })?;
    Some(Refused {
        code: worded.code.to_string(),
        message: worded.sentence.to_string(),
    })
}
