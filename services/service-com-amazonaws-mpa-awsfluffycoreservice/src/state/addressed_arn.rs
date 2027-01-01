// SPDX-License-Identifier: CC0-1.0

//! The ARN grammar every ARN-valued INPUT member of this service accepts, and the refusal
//! a value outside it earns.
//!
//! RULE: a value that is not a well-formed MPA ARN of the kind its member carries is
//! refused by the OPERATION, on its modelled error channel — `ValidationException` (400)
//! — and never by the framework's constraint boundary.
//!
//! WHICH SENTENCE that refusal carries is PER MEMBER, because the text is recorded
//! behaviour and the recordings show three: a member that ADDRESSES AN APPROVAL TEAM is
//! answered the standard constraint-violation report, which names the member and the
//! expression its value had to satisfy ([`malformed_approval_team_arn`]); a member that
//! ADDRESSES AN IDENTITY SOURCE is answered the sentence that names the member it
//! rejected ([`super::invalid_identity_source_arn`], the one both operations that take an
//! `IdentitySourceArn` word that class with); and every other ARN-valued member of this
//! service is answered the one fixed sentence it words the rest of the class with
//! ([`super::invalid_arn`]), which names neither. The three have to stay distinguishable
//! by their text, so none of them is stated for another — the whole census of this
//! service's refusal wordings is in [`super`].
//!
//! WHY THE OPERATION AND NOT THE BOUNDARY. Status, error code and sentence are the same
//! either way, but only a modelled error is serialized through the error SHAPE, so only it
//! publishes the sentence under the member the model declares for it
//! (`ValidationException$Message`, `@required`, `@length(max: 1000)`, no `jsonName`, from
//! `smithy_query(query="shape",shape="ValidationException")`). A refusal raised at the
//! boundary is rendered by the protocol's pre-handler envelope instead, which writes the
//! message under a key of its own that is not a member of the shape at all: a client
//! deserializing the refusal against `ValidationException` then finds its one required
//! member absent and reads no message. So every member the model gives an ARN `@pattern`
//! is taken OFF the boundary — `skip_validation` for that member on its input shape in
//! `crate::ops::types` — and judged here, which makes WHERE the malformed-ARN class is
//! decided ONE rule for the whole service: those members are now
//! refused exactly where the members the model gives no ARN grammar always were
//! ([`super::screen_resource_arn`] for `ResourceArn`,
//! [`super::screen_identity_source_arn`] for the member that addresses an identity source,
//! [`super::malformed_approver_identity_source`] for an approver's identity source).
//!
//! Each grammar below reproduces its member's own modelled `@pattern` and `@length`, named
//! on the function, so what this service accepts cannot drift from what the model
//! declares. A `@length` measures a string in CHARACTERS, so every length bound below is
//! read in characters and never in bytes: every ARN pattern of this service puts a class
//! in the partition position that admits a character outside ASCII, so a bound counted in
//! bytes would refuse a value the member's own pattern and length admit.
//!
//! A member whose ARN names one of this service's own account-owned resources is
//! read through the ordered screen [`screen_addressed_arn`] fixes — the ARN grammar (400)
//! before the account boundary (403) — so a value that is not an ARN at all is told so and
//! a caller asking about another account's resource is never told whether it exists. That
//! screen is the ONE implementation of the order for the whole service: every other screen
//! of it is a wrapper over this one ([`screen_approval_team_arn`], [`screen_session_arn`],
//! [`super::screen_resource_arn`], [`super::screen_identity_source_arn`]), and the whole
//! membership is censused in [`super`].

use super::*;

/// Longest ARN a member that ADDRESSES one of this service's own resources may carry:
/// `ApprovalTeamArn` and `SessionArn` are both `@length(min: 20, max: 2048)`
/// (`smithy_query(query="shape",shape="ApprovalTeamArn,SessionArn")`), counted in
/// CHARACTERS, the unit this module's header states for every bound in it. The lower bound
/// needs no check of its own: the shortest value either pattern admits
/// (`arn:aws:mpa:<region>:<12 digits>:approval-team/<id>`) is already past 20 characters.
const MAX_ADDRESSED_ARN: usize = 2048;

/// Longest ARN a policy-valued member may carry: `UnqualifiedPolicyArn` and
/// `QualifiedPolicyArn` are both `@length(max: 1224)`
/// (`smithy_query(query="shape",shape="UnqualifiedPolicyArn,QualifiedPolicyArn")`), counted
/// in CHARACTERS, the same unit — their partition field is the any-character class
/// `.{1,63}`, so the unit is observable on these members as it is on the addressed ones.
const MAX_POLICY_REFERENCE: usize = 1224;

/// Longest ARN an `IdcInstanceArn` may carry, from its `@length(min: 20, max: 2048)`
/// (`smithy_query(query="shape",shape="IdcInstanceArn")`), in characters. The lower bound
/// is implied by the pattern, whose literal text alone runs past 20 characters.
const MAX_IDC_INSTANCE_ARN: usize = 2048;

/// The literal the resource field of an IAM Identity Center instance's ARN starts with,
/// from `IdcInstanceArn`'s pattern
/// (`^arn:.+:sso:::instance/(?:sso)?ins-[a-zA-Z0-9-.]{16}$`): the `sso` service, a global
/// AWS-owned resource (empty region and account), and the `instance/` resource kind.
const IDC_INSTANCE_INFIX: &str = ":sso:::instance/";

/// The optional `sso` prefix that same pattern allows in front of an instance id
/// (`(?:sso)?ins-`).
const IDC_INSTANCE_ID_ALIAS: &str = "sso";

/// The literal every IAM Identity Center instance id starts with (`ins-`).
const IDC_INSTANCE_ID_PREFIX: &str = "ins-";

/// Characters in an instance id after its prefix, from the `[a-zA-Z0-9-.]{16}` the pattern
/// fixes: exactly this many, never fewer and never more.
const IDC_INSTANCE_ID_BODY: usize = 16;

/// The resource field of an ARN of one of this service's REGIONAL, ACCOUNT-OWNED
/// resources, or `None` when `arn` is not one.
///
/// The five fields every such ARN of this service shares, as `ApprovalTeamArn`'s own
/// pattern spells them (`^arn:aws(-[^:]+)?:mpa:[a-z0-9-]{1,20}:[0-9]{12}:…$`): the `arn`
/// prefix, a partition, this service's namespace, a region and a twelve-digit account.
/// What the resource field must then hold is the caller's question —
/// [`is_service_resource_arn`] for a one-segment resource id, [`is_session_arn`] for the
/// two-segment resource a session's ARN carries.
pub(super) fn service_resource_field(arn: &str) -> Option<&str> {
    let mut fields = arn.splitn(6, ':');
    if fields.next() != Some("arn") {
        return None;
    }
    if !fields.next().is_some_and(is_arn_partition) {
        return None;
    }
    if fields.next() != Some(SERVICE_ACTION_PREFIX) {
        return None;
    }
    if !fields.next().is_some_and(is_arn_region) {
        return None;
    }
    if !fields.next().is_some_and(is_arn_account_id) {
        return None;
    }
    fields.next()
}

/// Whether `arn` is an approval team's ARN in the whole grammar
/// `GetApprovalTeamRequest$Arn` declares: the `ApprovalTeamArn` pattern
/// `^arn:aws(-[^:]+)?:mpa:[a-z0-9-]{1,20}:[0-9]{12}:approval-team/[a-zA-Z0-9._-]+$`
/// within `@length(max: 2048)`.
///
/// The one grammar every member that addresses an approval team takes — `Arn` on
/// `GetApprovalTeam`, `UpdateApprovalTeam`, `StartActiveApprovalTeamDeletion`,
/// `StartApprovalTeamBaseline` and `DeleteInactiveApprovalTeamVersion`, and
/// `ApprovalTeamArn` on `ListSessions` — so no two of them can disagree about which values
/// name a team at all.
#[must_use]
pub fn is_approval_team_arn(arn: &str) -> bool {
    arn.chars().count() <= MAX_ADDRESSED_ARN
        && is_service_resource_arn(arn, APPROVAL_TEAM_RESOURCE)
}

/// Whether `arn` is a session's ARN in the whole grammar `SessionArn` declares:
/// `^arn:aws(-[^:]+)?:mpa:[a-z0-9-]{1,20}:[0-9]{12}:session/[a-zA-Z0-9._-]+/[a-zA-Z0-9_-]+$`
/// within `@length(max: 2048)`.
///
/// A session's resource field carries TWO segments — the approval team the session belongs
/// to and the session's own id, which is why [`is_service_resource_arn`] (one segment) does
/// not answer this — and the two take different character classes: a team name may carry a
/// `.`, a session id may not.
#[must_use]
pub fn is_session_arn(arn: &str) -> bool {
    if arn.chars().count() > MAX_ADDRESSED_ARN {
        return false;
    }
    let Some(path) = service_resource_field(arn)
        .and_then(|resource| resource.strip_prefix(SESSION_RESOURCE))
        .and_then(|rest| rest.strip_prefix('/'))
    else {
        return false;
    };
    // Neither segment's class admits `/`, so the first one ends the team name and anything
    // further left in the second is refused by its own class.
    let Some((team, session)) = path.split_once('/') else {
        return false;
    };
    is_arn_resource_id(team) && is_session_id(session)
}

/// Whether `segment` fits the `[a-zA-Z0-9_-]+` session-id segment `SessionArn`'s pattern
/// declares — the team-name segment in front of it also admits `.`, this one does not.
fn is_session_id(segment: &str) -> bool {
    !segment.is_empty()
        && segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// Whether `arn` is a QUALIFIED policy reference in the whole grammar
/// `QualifiedPolicyArn` declares — an unqualified policy ARN followed by `/<version>`,
/// where the version is `$DEFAULT` or decimal digits
/// (`…/[a-zA-Z0-9_\.-]{1,1023}/(?:[\d]+|\$DEFAULT)$`) — within `@length(max: 1224)`.
///
/// The grammar of both members that carry one: `GetPolicyVersion$PolicyVersionArn`, which
/// ADDRESSES a version, and `PolicyReference$PolicyArn`, which ATTACHES one to a team.
///
/// It is the FORM alone, exactly as the member's own `@pattern` fixes it: a reference
/// whose version segment is digits the catalog holds no version under — `0`, below
/// `PolicyVersionId`'s `range(min: 1)`, or one past every version a policy has — is a
/// reference this member admits and a lookup that resolves to nothing
/// ([`parse_policy_version_arn`] is where a version is resolved), not a malformed ARN.
#[must_use]
pub fn is_qualified_policy_arn(arn: &str) -> bool {
    if arn.chars().count() > MAX_POLICY_REFERENCE {
        return false;
    }
    let Some((policy_arn, version)) = arn.rsplit_once('/') else {
        return false;
    };
    is_policy_arn(policy_arn) && is_policy_version_segment(version)
}

/// Whether `segment` fits the `(?:[\d]+|\$DEFAULT)` version segment
/// `QualifiedPolicyArn`'s pattern declares.
fn is_policy_version_segment(segment: &str) -> bool {
    segment == DEFAULT_POLICY_VERSION
        || (!segment.is_empty() && segment.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Whether `arn` is an UNQUALIFIED policy ARN in the whole grammar
/// `UnqualifiedPolicyArn` declares — `arn:<partition>:mpa:::aws:policy/<Category>/<Name>`,
/// whose partition field is the any-character class `.{1,63}`, and no version segment
/// ([`is_policy_arn`]) — within `@length(max: 1224)`.
///
/// The grammar `ListPolicyVersions$PolicyArn` takes: it names the policy whose versions
/// are listed, so a reference that already names one version is outside it.
#[must_use]
pub fn is_unqualified_policy_arn(arn: &str) -> bool {
    arn.chars().count() <= MAX_POLICY_REFERENCE && is_policy_arn(arn)
}

/// The PARTITION and the instance-id field of an IAM Identity Center instance's ARN, each
/// read exactly as `IdcInstanceArn`'s pattern writes it
/// (`^arn:.+:sso:::instance/(?:sso)?ins-[a-zA-Z0-9-.]{16}$`), or `None` when `arn` is not
/// one at all.
///
/// The partition field is `.+` — any non-empty text a line terminator aside, colons
/// included ([`is_any_character_partition`]) — so the partition is not a colon-delimited
/// field and this ARN cannot be read by splitting on colons: the resource is located from
/// the LAST occurrence of the `sso` instance infix, which is what that greedy expression
/// matches, and the partition is EVERYTHING in front of it. The instance is AWS-owned and
/// global, so its region and account fields are empty and there is no account boundary to
/// read off it.
///
/// The ONE reading of this ARN form, so whoever DERIVES a value from a field of it
/// ([`super::approval_portal_url`], from the partition) cannot read that field differently
/// from the grammar that accepted the ARN.
fn idc_instance_fields(arn: &str) -> Option<(&str, &str)> {
    if arn.chars().count() > MAX_IDC_INSTANCE_ARN {
        return None;
    }
    let rest = arn.strip_prefix("arn:")?;
    let (partition, id) = rest.rsplit_once(IDC_INSTANCE_INFIX)?;
    // `.+` bounds the partition only by the member's own `@length`, read above.
    if !is_any_character_partition(partition, MAX_IDC_INSTANCE_ARN) {
        return None;
    }
    let body = id
        .strip_prefix(IDC_INSTANCE_ID_ALIAS)
        .unwrap_or(id)
        .strip_prefix(IDC_INSTANCE_ID_PREFIX)?;
    if body.len() != IDC_INSTANCE_ID_BODY
        || !body
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'.')
    {
        return None;
    }
    Some((partition, id))
}

/// Whether `arn` is an IAM Identity Center instance's ARN in the whole grammar
/// `IdcInstanceArn` declares: `^arn:.+:sso:::instance/(?:sso)?ins-[a-zA-Z0-9-.]{16}$`
/// within `@length(max: 2048)`, read field by field by [`idc_instance_fields`].
#[must_use]
pub fn is_idc_instance_arn(arn: &str) -> bool {
    idc_instance_fields(arn).is_some()
}

/// The partition an IAM Identity Center instance's ARN names — the whole any-character
/// partition field, colons included — or `None` when `arn` is not such an ARN
/// ([`idc_instance_fields`]).
pub(super) fn idc_instance_partition(arn: &str) -> Option<&str> {
    idc_instance_fields(arn).map(|(partition, _)| partition)
}

/// Whether an operation ADDRESSED BY one of this service's own resource ARNs may act on
/// `arn`, decided in the ONE order every such operation applies. `action` is the
/// operation's name (`Self::NAME` in a handler), which an authorization refusal names as
/// the IAM action `mpa:<action>`.
///
/// 1. The ARN GRAMMAR (`grammar`, the member's own) — a value outside it identifies no
///    resource at all, so no owner can be read out of it: `ValidationException` (400),
///    worded by `malformed`, the refusal the member in question is recorded answering (the
///    module header states which members take which wording).
/// 2. The ACCOUNT BOUNDARY ([`authorize_resource_arn`]) — an ARN whose account field is
///    not the caller's is an AUTHORIZATION decision, read off the ARN itself before
///    anything about the resource it names is: `AccessDeniedException` (403).
///
/// Both precede every lookup, and in this order, for every ARN-addressed member of this
/// service: each of the screens the authorization census of [`super`] names is a wrapper
/// over this function, so the whole service decides these two classes alike.
pub fn screen_addressed_arn(
    action: &str,
    arn: &str,
    grammar: impl Fn(&str) -> bool,
    malformed: impl FnOnce() -> ValidationException,
) -> Result<(), ResourceArnRefusal> {
    if !grammar(arn) {
        return Err(ResourceArnRefusal::Invalid(malformed()));
    }
    authorize_resource_arn(action, arn).map_err(ResourceArnRefusal::Denied)?;
    Ok(())
}

/// [`screen_addressed_arn`] for a member that addresses an APPROVAL TEAM
/// ([`is_approval_team_arn`]), whose grammar violation is reported per member
/// ([`malformed_approval_team_arn`]).
///
/// `member` is the member's name as the MODEL spells it — `Arn` on the five operations
/// that address a team by that label, `ApprovalTeamArn` on `ListSessions` — because the
/// report names the member whose value was refused.
pub fn screen_approval_team_arn(
    action: &str,
    member: &str,
    arn: &str,
) -> Result<(), ResourceArnRefusal> {
    screen_addressed_arn(action, arn, is_approval_team_arn, || {
        malformed_approval_team_arn(member, arn)
    })
}

/// [`screen_addressed_arn`] for a member that addresses a SESSION ([`is_session_arn`]),
/// whose grammar violation is the one fixed sentence ([`super::invalid_arn`]).
///
/// Whether a session the ARN names EXISTS is decided afterwards, and is not disclosed:
/// see [`ComAmazonawsMpaAwsfluffycoreserviceState::visible_session`].
pub fn screen_session_arn(action: &str, arn: &str) -> Result<(), ResourceArnRefusal> {
    screen_addressed_arn(action, arn, is_session_arn, invalid_arn)
}

/// The `@pattern` every member that ADDRESSES an approval team declares, through the one
/// shape all six of them target
/// (`smithy_query(query="shape",shape="ApprovalTeamArn")`). [`is_approval_team_arn`]
/// reproduces it as a predicate; this is the text a refusal REPORTS, so the expression a
/// caller is told to satisfy is the model's own.
const APPROVAL_TEAM_ARN_PATTERN: &str =
    "^arn:aws(-[^:]+)?:mpa:[a-z0-9-]{1,20}:[0-9]{12}:approval-team/[a-zA-Z0-9._-]+$";

/// The `ValidationException` (400) a value outside [`APPROVAL_TEAM_ARN_PATTERN`] earns on
/// the member that carried it: the standard constraint-violation report, naming that
/// member and the expression the value had to satisfy.
///
/// `member` is the member's name as the MODEL spells it (`Arn`, or `ApprovalTeamArn` on
/// `ListSessions`); the report states it in the lowerCamel path a constraint clause is
/// spelled at, and quotes the value exactly as the request carried it, so a caller sending
/// several ARN-valued members reads WHICH one was refused and WHY.
#[must_use]
pub fn malformed_approval_team_arn(member: &str, arn: &str) -> ValidationException {
    ValidationException {
        message: constraint_report(member, arn, APPROVAL_TEAM_ARN_PATTERN),
    }
}

/// The report for ONE value outside its member's `@pattern`, held to the bound
/// `ValidationException$Message` declares ([`super::MAX_EXCEPTION_MESSAGE`]).
///
/// Every part of it but the member and the value is the FRAMEWORK's own text — the
/// envelope and the requirement sentence from `::service_common::validation_message`, the
/// member path from `::aws_smithy_schema_server::constraints::path` and the expression
/// without the whole-value anchors Smithy wraps a `@pattern` in
/// (`::service_common::validation::unanchored`) — so this service cannot word a constraint
/// differently from the rest of the emulator.
///
/// The VALUE is the only part a caller sizes: an addressed ARN runs to 2048 characters
/// while the message carrying it is `@length(max: 1000)`, so the echo takes what the
/// report's own prose leaves (`::service_common::validation::echoes_held_within`) and the
/// member and the expression — what the report exists to state — survive a value too long
/// to quote whole.
fn constraint_report(member: &str, value: &str, pattern: &str) -> String {
    let path = ::aws_smithy_schema_server::constraints::path::member(member);
    let requirement = ::service_common::validation_message::requirement(
        ::aws_smithy_schema_server::ViolationKind::Pattern(
            ::service_common::validation::unanchored(pattern),
        ),
    );
    let report = |echo: &str| {
        let clause =
            format!("Value '{echo}' at '{path}' failed to satisfy constraint: {requirement}");
        match ::service_common::validation_message::envelope_over(::std::slice::from_ref(&clause)) {
            Some(rendered) => rendered,
            None => clause,
        }
    };
    let held = ::service_common::validation::echoes_held_within(
        MAX_EXCEPTION_MESSAGE,
        report("").len(),
        &[value],
    );
    bounded_message(report(held.first().map_or(value, String::as_str)))
}

/// The one-sentence malformed-ARN refusal ([`super::invalid_arn`], 400) a value carried by
/// a member documented to hold an ARN earns when it is outside that member's grammar, or
/// `None` when it is inside it. The members that address an approval team are the one class
/// worded otherwise ([`malformed_approval_team_arn`]).
///
/// A POLICY-valued member has no account boundary to decide — a policy and its versions
/// are AWS-owned and global — so the grammar is the whole screen, and it is read before
/// the catalog is: a value that is not a policy reference at all names no version whatever
/// the catalog holds.
#[must_use]
fn malformed_arn(arn: &str, grammar: impl Fn(&str) -> bool) -> Option<ValidationException> {
    (!grammar(arn)).then(invalid_arn)
}

/// The refusal `GetPolicyVersion$PolicyVersionArn` earns for a value that is not a
/// qualified policy reference ([`is_qualified_policy_arn`]).
#[must_use]
pub fn malformed_policy_version_arn(arn: &str) -> Option<ValidationException> {
    malformed_arn(arn, is_qualified_policy_arn)
}

/// The refusal `ListPolicyVersions$PolicyArn` earns for a value that is not an unqualified
/// policy ARN ([`is_unqualified_policy_arn`]).
#[must_use]
pub fn malformed_policy_arn(arn: &str) -> Option<ValidationException> {
    malformed_arn(arn, is_unqualified_policy_arn)
}

/// The refusal a `Policies` list earns when any `PolicyReference$PolicyArn` in it is not a
/// qualified policy reference ([`is_qualified_policy_arn`]), or `None` when every entry is
/// one.
///
/// Read before the attach gate
/// ([`ComAmazonawsMpaAwsfluffycoreserviceState::unattachable_policy_reference`]): a value
/// that is not a policy reference at all is the malformed-ARN class, not a reference the
/// catalog happens not to hold.
#[must_use]
pub fn malformed_policy_reference<'a, I>(policy_arns: I) -> Option<ValidationException>
where
    I: IntoIterator<Item = &'a str>,
{
    policy_arns
        .into_iter()
        .any(|arn| !is_qualified_policy_arn(arn))
        .then(invalid_arn)
}

/// The refusal `IamIdentityCenter$InstanceArn` earns for a value that is not an IAM
/// Identity Center instance's ARN ([`is_idc_instance_arn`]).
#[must_use]
pub fn malformed_idc_instance_arn(arn: &str) -> Option<ValidationException> {
    malformed_arn(arn, is_idc_instance_arn)
}

#[cfg(test)]
mod tests {
    use super::{is_approval_team_arn, APPROVAL_TEAM_ARN_PATTERN, MAX_ADDRESSED_ARN};

    /// RULE: the expression a refusal REPORTS for an approval-team member is the one the
    /// service screens that member with, so a caller told to satisfy it is told the truth.
    ///
    /// The rows are judged twice — by the predicate the handlers screen with
    /// ([`is_approval_team_arn`]) and by the modelled expression itself, run through the
    /// engine every `@pattern` of this tree is applied with
    /// (`::service_common::unapplied_patterns::modelled_pattern_admits`) — and the two must
    /// agree. They span what the expression generalises over: each field of the ARN in turn
    /// (prefix, partition, namespace, region, account, resource kind, resource id), the
    /// character classes each field admits, and the resource kinds of this service's other
    /// ARNs.
    #[test]
    fn the_reported_expression_is_the_grammar_the_service_screens_with() {
        let rows: [(&str, &str, bool); 16] = [
            ("the shortest admitted form", "arn:aws:mpa:a:000000000000:approval-team/t", true),
            (
                "every class the resource id admits",
                "arn:aws:mpa:us-east-1:123456789012:approval-team/Team.Alpha_1-9",
                true,
            ),
            (
                "a partition suffix",
                "arn:aws-us-gov:mpa:us-gov-west-1:123456789012:approval-team/t",
                true,
            ),
            (
                "a region of twenty characters, the class maximum",
                "arn:aws:mpa:12345678901234567890:123456789012:approval-team/t",
                true,
            ),
            ("not an ARN at all", "not-an-arn-at-all", false),
            ("the prefix alone", "arn", false),
            (
                "the prefix in the wrong case",
                "ARN:aws:mpa:us-east-1:123456789012:approval-team/t",
                false,
            ),
            (
                "an empty partition",
                "arn::mpa:us-east-1:123456789012:approval-team/t",
                false,
            ),
            (
                "a partition outside the aws family",
                "arn:azure:mpa:us-east-1:123456789012:approval-team/t",
                false,
            ),
            (
                "another service's namespace",
                "arn:aws:iam:us-east-1:123456789012:approval-team/t",
                false,
            ),
            (
                "an upper-case region",
                "arn:aws:mpa:US-EAST-1:123456789012:approval-team/t",
                false,
            ),
            (
                "a region of twenty-one characters",
                "arn:aws:mpa:123456789012345678901:123456789012:approval-team/t",
                false,
            ),
            (
                "an account of eleven digits",
                "arn:aws:mpa:us-east-1:00000000000:approval-team/t",
                false,
            ),
            (
                "a session ARN, another resource kind of this service",
                "arn:aws:mpa:us-east-1:123456789012:session/t/s-1",
                false,
            ),
            (
                "an empty resource id",
                "arn:aws:mpa:us-east-1:123456789012:approval-team/",
                false,
            ),
            (
                "a resource id carrying a character outside its class",
                "arn:aws:mpa:us-east-1:123456789012:approval-team/t!",
                false,
            ),
        ];

        for (case, value, admitted) in rows {
            assert_eq!(
                is_approval_team_arn(value),
                admitted,
                "case {case:?}: the screen judged {value:?} differently from {admitted}"
            );
            assert_eq!(
                ::service_common::unapplied_patterns::modelled_pattern_admits(
                    APPROVAL_TEAM_ARN_PATTERN,
                    value
                ),
                admitted,
                "case {case:?}: the reported expression judged {value:?} differently from the \
                 screen"
            );
        }
    }

    /// The member's `@length` is a bound of its own, beside the expression: a value the
    /// expression admits is still outside the member's grammar one character past that
    /// maximum, which is why the screen is not the expression alone.
    #[test]
    fn the_length_maximum_bounds_the_grammar_beside_the_expression() {
        let prefix = "arn:aws:mpa:us-east-1:123456789012:approval-team/";
        for (case, characters, inside) in [
            ("at ApprovalTeamArn's maximum", MAX_ADDRESSED_ARN, true),
            ("one character past it", MAX_ADDRESSED_ARN + 1, false),
        ] {
            let value = format!("{prefix}{}", "t".repeat(characters - prefix.len()));
            assert_eq!(
                value.chars().count(),
                characters,
                "case {case:?}: the row was built {} characters long",
                value.chars().count()
            );
            assert_eq!(
                is_approval_team_arn(&value),
                inside,
                "case {case:?}: a {characters}-character value was judged {}",
                !inside
            );
            // The expression itself says nothing about length, which is the point: both
            // rows satisfy it.
            assert!(
                ::service_common::unapplied_patterns::modelled_pattern_admits(
                    APPROVAL_TEAM_ARN_PATTERN,
                    &value
                ),
                "case {case:?}: the expression must admit a value of any length"
            );
        }
    }
}
