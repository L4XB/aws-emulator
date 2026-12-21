// SPDX-License-Identifier: CC0-1.0

//! What a value naming ONE Config rule has to be, and how Config refuses a value at a
//! member carrying one that is not.
//!
//! The requirement is the member's own, and nothing beyond it:
//! `smithy_query(query="shape", shape="ConfigRuleName")` gives `@length(1, 128)` and
//! `@pattern("\\S")`, so the only things asked of the value are that it holds a
//! non-whitespace character and that it is no longer than the bound. No character SET is
//! stated for it anywhere in the model, and recorded behaviour shows the wire admitting
//! values written with characters a name could not be assembled from — the ARN of a rule
//! sent where its name belongs, a value carrying interior or surrounding whitespace — and
//! answering them from the LOOKUP the operation performs rather than as a malformed
//! request. So a value that satisfies the member's own rule is resolved exactly as the
//! request sent it, and a value nothing is held under is that operation's own
//! "no such resource" refusal, never a request-validation one.
//!
//! The refusal below is therefore only ever the member's own rule restated for a handler
//! driven on its own: in the assembled emulator the request boundary judges `@length` and
//! `@pattern` before any handler runs, so a value reaching a handler has already passed
//! both. It is the same request-validation refusal that boundary answers with — AWS's
//! envelope over one clause naming the member, quoting the value and advertising the
//! expression — so a caller cannot tell from the answer WHICH layer judged the name. The
//! expression it advertises is [`CONFIG_RULE_NAME_EXPRESSION`], the one the refusal seam in
//! `crate::service` states for the same shape at the boundary, held here so the two layers
//! cannot drift.

use ::aws_smithy_schema_server::constraints::path;
use ::smithy_server_runtime::{Violation, ViolationKind};

/// The model's own name for the member a request names ONE Config rule by
/// (`smithy_query(query="operation",
/// operation="DeleteConfigRule,GetCustomRulePolicy,PutExternalEvaluation")`: every one of
/// them declares it as `ConfigRuleName`).
const CONFIG_RULE_NAME_MEMBER: &str = "ConfigRuleName";

/// The most characters a Config rule name carries: the member's own `@length` maximum
/// (`smithy_query(query="shape", shape="ConfigRuleName")` gives `@length(1, 128)`).
const CONFIG_RULE_NAME_MAX_CHARS: i64 = 128;

/// The expression Config ADVERTISES at a MEMBER carrying a Config rule name, for a value
/// that broke that member's `@pattern`: the service's own rendering of `\S`, which asks
/// for one non-whitespace character anywhere in the value. RECORDED behaviour quotes this
/// for a blank value at such a member, and the refusal seam in `crate::service` states it
/// for the same shape at the boundary, so the two layers cannot be told apart by their
/// wording.
pub const CONFIG_RULE_NAME_EXPRESSION: &str = r".*\S.*";

/// The expression the ELEMENT constraint set of a COLLECTION of rule names states: the
/// characters Config writes rule names with.
///
/// A collection's elements are stated as the whole set an element has to satisfy, and
/// RECORDED behaviour nests this character rule in that set rather than the member's own
/// rendering above — so the two are held apart here and each is stated where it was
/// recorded. Read by the refusal seam in `crate::service`, which owns the element-set
/// rendering.
pub const CONFIG_RULE_NAME_ELEMENT_EXPRESSION: &str = "[A-Za-z0-9_-]+";

/// The requirement of the member's own `name` breaks, or `None` when it breaks none of
/// them: longer than the `@length` maximum, or holding no non-whitespace character at all
/// (`@pattern("\\S")`).
///
/// The pattern is read here rather than compiled: `\S` asks for one non-whitespace
/// character ANYWHERE in the value, which IS this reading of it, so no pattern has to be
/// compiled per request to say so. A value past the bound is stated for its LENGTH alone —
/// the pattern asks about the characters it holds, which a value that long has no shortage
/// of.
fn broken_requirement(name: &str) -> Option<ViolationKind> {
    let held = i64::try_from(name.chars().count()).unwrap_or(i64::MAX);
    if held > CONFIG_RULE_NAME_MAX_CHARS {
        return Some(ViolationKind::MaxLength(CONFIG_RULE_NAME_MAX_CHARS));
    }
    if !name.chars().any(|character| !character.is_whitespace()) {
        return Some(ViolationKind::Pattern(
            CONFIG_RULE_NAME_EXPRESSION.to_string(),
        ));
    }
    None
}

/// Whether `name` is a value that names a Config rule: the member's own requirements, and
/// only those — at least one non-whitespace character (`@pattern("\\S")`) inside the
/// `@length` maximum.
pub fn is_config_rule_name(name: &str) -> bool {
    broken_requirement(name).is_none()
}

/// The refusal a member carrying a Config rule name answers `name` with, or `None` when
/// `name` names a rule ([`is_config_rule_name`]) — which every value the request boundary
/// admitted does.
///
/// AWS's envelope over the clauses the value broke: the value the request carried, the
/// member it carried it at — the lowerCamel path the protocol boundary reports that member
/// by ([`path::member`]) — and the requirement it failed. Both the clauses and the envelope
/// are rendered by the framework and `services/common`, the two places that own that
/// wording, so this refusal reads exactly like the boundary's refusal of the same member.
///
/// The quoted value is the one the caller sent, VERBATIM, padding and all: that quoted
/// text is the only place the refusal reports the rejected input back.
pub fn config_rule_name_refusal(name: &str) -> Option<String> {
    let clause = Violation {
        path: path::member(CONFIG_RULE_NAME_MEMBER),
        kind: broken_requirement(name)?,
        value: Some(name.to_string()),
        sensitive: false,
    }
    .message();
    ::service_common::validation_message::envelope_over(&[clause])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A value names a Config rule exactly when the member's own rule admits it: one
    /// non-whitespace character inside the `@length` maximum, whatever characters it is
    /// written with.
    #[test]
    fn a_rule_name_is_any_value_the_member_admits() {
        // Admitted rows differ along WHAT the value is written with: letters, both cases,
        // digits, the underscore, the hyphen, a dot, a colon and a slash (the ARN of a rule
        // sent where its name belongs), an interior space, surrounding padding, a non-ASCII
        // letter, and the longest name the member's own `@length` admits (128).
        let longest = "x".repeat(128);
        for value in [
            "rule",
            "Rule",
            "RULE1",
            "s3-bucket-versioning-enabled",
            "rule_with_underscores",
            "0",
            "a-b_c-1",
            "norule.dotted",
            "arn:aws:config:us-west-2:000000000000:config-rule/config-rule-abc123",
            "rule/one",
            "my rule",
            " rule ",
            "  padded  ",
            "règle",
            longest.as_str(),
        ] {
            assert!(
                is_config_rule_name(value),
                "case {value:?}: expected a value the member admits"
            );
            let refusal = config_rule_name_refusal(value);
            assert!(
                refusal.is_none(),
                "case {value:?}: a value the member admits is not refused, got {refusal:?}"
            );
        }

        // Refused rows differ along HOW the value misses the member's own rule: no
        // character at all, whitespace only (one space, several, and other whitespace),
        // and one character past the `@length` maximum.
        let past_the_bound = "y".repeat(129);
        let non_blank = format!(
            "Member must satisfy regular expression pattern: {CONFIG_RULE_NAME_EXPRESSION}"
        );
        for (value, requirement) in [
            ("", non_blank.clone()),
            (" ", non_blank.clone()),
            ("   ", non_blank.clone()),
            ("\t\n", non_blank.clone()),
            (
                past_the_bound.as_str(),
                format!("Member must have length less than or equal to {CONFIG_RULE_NAME_MAX_CHARS}"),
            ),
        ] {
            assert!(
                !is_config_rule_name(value),
                "case {value:?}: expected no rule name"
            );
            let refusal = config_rule_name_refusal(value)
                .unwrap_or_else(|| panic!("case {value:?}: expected a refusal"));
            assert_eq!(
                refusal,
                format!(
                    "1 validation error detected: Value '{value}' at 'configRuleName' failed \
                     to satisfy constraint: {requirement}"
                ),
                "case {value:?}: expected AWS's envelope over the one clause, got {refusal:?}"
            );
        }
    }

    /// The clause names the member by the lowerCamel path the boundary reports, read off
    /// the model's own member name rather than spelled a second time.
    #[test]
    fn the_clause_names_the_member_the_boundary_reports() {
        assert_eq!(
            path::member(CONFIG_RULE_NAME_MEMBER),
            "configRuleName",
            "expected the lowerCamel path spelling of {CONFIG_RULE_NAME_MEMBER:?}"
        );
    }
}
