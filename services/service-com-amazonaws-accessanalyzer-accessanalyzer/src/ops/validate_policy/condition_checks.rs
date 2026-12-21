// SPDX-License-Identifier: CC0-1.0

//! The checks that read a statement's `Condition` block against the rest of the statement.
//!
//! A condition does not stand on its own: what it means for the access a statement allows
//! or denies depends on the statement's EFFECT, on the ACTIONS it names and on the
//! PRINCIPALS it grants to. These checks are that reading, for the condition keys every
//! service shares — the AWS global condition context keys — as opposed to the per-service
//! keys in [`super::dynamodb_conditions`]:
//!
//! * a `Deny` conditioned on a resource tag, over actions of a service that does not
//!   authorize on resource tags, denies none of those actions — a `SECURITY_WARNING`,
//!   unless the policy already denies those actions in a statement without that condition,
//!   which is the remediation the finding recommends;
//! * a resource policy granting to an AWS SERVICE principal without naming the source of
//!   the call it makes reaches every caller that service acts for — a `SECURITY_WARNING`;
//! * a grant guarded by a condition key whose value the CALLER supplies is guarded by
//!   nothing an unauthorized caller cannot set — a `SECURITY_WARNING`;
//! * a clause whose pattern is the bare wildcard is met by every request, so the key it
//!   names adds nothing — a `SUGGESTION`.
//!
//! What these checks deliberately do NOT cover, so that silence here is not read as a
//! pass: each catalog below is the narrow one (the services, the forgeable keys and the
//! source keys it names, and no others), because the catalog of every service's condition
//! keys is not in this service's model.

use super::*;

// ---------------------------------------------------------------------------
// The issue codes these checks report, each named after the check that reports it.
// ---------------------------------------------------------------------------

/// A `Deny` tests a resource tag over actions of a service that does not authorize on one,
/// so those actions are not denied.
const DENY_WITH_UNSUPPORTED_TAG_CONDITION_KEY_FOR_SERVICE: &str =
    "DENY_WITH_UNSUPPORTED_TAG_CONDITION_KEY_FOR_SERVICE";
/// A resource policy grants to a service principal without naming the source of the call.
const RESTRICT_ACCESS_TO_SERVICE_PRINCIPAL: &str = "RESTRICT_ACCESS_TO_SERVICE_PRINCIPAL";
/// A grant is guarded by a condition key the caller itself supplies the value for.
const UNTRUSTWORTHY_CONDITION_KEY: &str = "UNTRUSTWORTHY_CONDITION_KEY";
/// A clause compares its key against the bare wildcard, which every request matches.
const REDUNDANT_KEY_DUE_TO_WILDCARD_IN_CONDITION: &str =
    "REDUNDANT_KEY_DUE_TO_WILDCARD_IN_CONDITION";

/// The global condition key that tests the TAGS of the resource a request addresses. The
/// tag it is about is named after a slash (`aws:ResourceTag/<tag-key>`).
const RESOURCE_TAG_CONDITION_KEY: &str = "aws:ResourceTag";

/// The service prefixes whose actions do not support [`RESOURCE_TAG_CONDITION_KEY`]: their
/// API authorizes on the service's OWN tag condition keys instead, so a request to one of
/// their actions carries no value for the global key and a clause testing it is never met.
/// In a `Deny` that is the dangerous direction — the statement denies none of those
/// actions.
///
/// From the condition keys each of those services documents for its actions. Only the
/// services named here are reported: the catalog of every service's condition keys is not
/// in this service's model, so this list is the narrow one.
const SERVICES_WITHOUT_RESOURCE_TAG_AUTHORIZATION: &[&str] = &["dynamodb", "iam", "sts"];

/// The condition keys whose value the CALLER of the request chooses, so an unauthorized
/// caller can set them to whatever a condition names: they identify nobody and guard
/// nothing. From the AWS global condition context keys, whose reference says each of these
/// is supplied by the requester and so is not to be relied on to prevent a request.
const UNTRUSTWORTHY_CONDITION_KEYS: &[&str] = &["aws:Referer", "aws:UserAgent"];

/// The condition keys that name the SOURCE a service principal is acting for: the resource
/// whose event drove the call, the account or the organization that owns it. One of these
/// is what keeps a grant to a service principal to the callers it is meant for. From the
/// AWS global condition context keys.
const SOURCE_CONDITION_KEYS: &[&str] = &[
    "aws:SourceArn",
    "aws:SourceAccount",
    "aws:SourceOrgID",
    "aws:SourceOrgPaths",
];

/// The `Principal` key that names an AWS SERVICE rather than an identity: the service
/// itself calls, on behalf of whatever drove it.
const SERVICE_PRINCIPAL_TYPE: &str = "Service";

/// The tag key a clause tests, when its key is [`RESOURCE_TAG_CONDITION_KEY`] for one.
///
/// The key is matched without regard to case, as IAM resolves a condition key, and the tag
/// after the slash is the author's own text.
fn resource_tag_of(key: &str) -> Option<&str> {
    let (head, tag) = key.split_once('/')?;
    (head.eq_ignore_ascii_case(RESOURCE_TAG_CONDITION_KEY) && !tag.is_empty()).then_some(tag)
}

/// The service prefix an action names: the part before the colon. The full wildcard names
/// no prefix at all — it reaches every service, so it singles out none of them, and the
/// finding below reports the prefixes a statement NAMES.
fn action_service(action: &str) -> Option<&str> {
    action.split_once(':').map(|(service, _)| service)
}

/// The strings a value holds, appended to `into`, with nothing reported about it.
///
/// This pass only READS the statements around the one being checked; every element it
/// reads is checked — and reported on — by the checks that walk that statement itself, so
/// a value of the wrong type here is silently skipped rather than reported twice.
fn plain_strings(value: &JsonValue<'_>, into: &mut Vec<String>) {
    match value {
        JsonValue::StringLit(literal) => into.push(literal.value.to_string()),
        JsonValue::Array(values) => {
            for item in &values.elements {
                if let JsonValue::StringLit(literal) = item {
                    into.push(literal.value.to_string());
                }
            }
        }
        _ => {}
    }
}

/// The statement objects a `Statement` element holds, which is one statement or an array
/// of them.
fn statement_objects<'a>(policy: &'a JsonObject<'a>) -> Vec<&'a JsonObject<'a>> {
    let Some(property) = element(policy, "Statement") else {
        return Vec::new();
    };
    match &property.value {
        JsonValue::Object(statement) => vec![statement],
        JsonValue::Array(values) => values
            .elements
            .iter()
            .filter_map(|value| match value {
                JsonValue::Object(statement) => Some(statement),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

impl Clause<'_> {
    /// Whether the clause NAMES the source of the call: a positive test (an equality or a
    /// pattern match, not a negation and not a presence test) on one of
    /// [`SOURCE_CONDITION_KEYS`], against at least one value that is not the bare wildcard.
    fn names_a_source(&self) -> bool {
        is_positive_condition_operator(self.operator)
            && SOURCE_CONDITION_KEYS.iter().any(|known| self.tests(known))
            && narrows_the_value(self.value)
    }

    /// Whether EVERY request meets the clause: a pattern comparison (`StringLike`,
    /// `ArnLike`) against a value that is nothing but `*`, which matches every string the
    /// key can hold. The negated spellings are the opposite defect and are not this check.
    fn is_always_matched(&self) -> bool {
        let Some((operator, negated, _)) = parsed_operator(self.operator) else {
            return false;
        };
        if negated || operator != Operator::StringLike {
            return false;
        }
        wildcard_values(self.value)
    }
}

/// Whether a clause's value holds a pattern that matches everything: one value that is a
/// run of `*` and nothing else. One such value is enough however the clause is qualified —
/// `ForAllValues` and `ForAnyValue` both read the listed patterns as alternatives, so a
/// value matching the wildcard matches whichever of them the request carries.
fn wildcard_values(value: &JsonValue<'_>) -> bool {
    match value {
        JsonValue::Array(values) => values.elements.iter().any(wildcard_values),
        JsonValue::StringLit(literal) => {
            let value = literal.value.trim();
            !value.is_empty() && value.chars().all(|character| character == '*')
        }
        _ => false,
    }
}

impl Linter<'_> {
    /// Read the actions of every `Deny` the policy states WITHOUT a condition, before the
    /// statements are checked one by one.
    ///
    /// One pass over the statement objects, reading three elements of each, and it stops at
    /// the same ceiling every per-statement structure is held to.
    pub(super) fn note_unconditioned_denies(&mut self, policy: &JsonObject<'_>) {
        // Held to the same ceiling as the checks themselves: a document with more
        // statements than that is refused by `lint_statements`, so nothing is read here
        // that the checks would not go on to refuse.
        for statement in statement_objects(policy).into_iter().take(MAX_STATEMENTS) {
            if self.unconditioned_denies.len() >= MAX_STATEMENTS {
                return;
            }
            if element(statement, "Condition").is_some() {
                continue;
            }
            let denies = element(statement, "Effect")
                .and_then(|effect| as_string(&effect.value))
                .is_some_and(|effect| effect.eq_ignore_ascii_case(EFFECT_DENY));
            if !denies {
                continue;
            }
            if let Some(action) = element(statement, "Action") {
                let mut found = Vec::new();
                plain_strings(&action.value, &mut found);
                self.unconditioned_denies.extend(found);
            }
        }
    }

    /// Whether the policy denies `prefix`'s actions somewhere WITHOUT the condition under
    /// test: that statement is the one the finding below recommends writing, so once the
    /// policy holds it there is nothing left to report for that service.
    fn denies_without_the_condition(&self, prefix: &str) -> bool {
        self.unconditioned_denies.iter().any(|pattern| {
            pattern.trim() == "*"
                || action_service(pattern).is_some_and(|service| action_matches(service, prefix))
        })
    }

    /// Every check that reads the statement's condition block against the rest of the
    /// statement, for one statement.
    pub(super) fn lint_condition_keys(
        &mut self,
        statement: &JsonObject<'_>,
        path: &[PathElement],
        effect: Option<&str>,
        actions: &[Entry],
        clauses: &[Clause<'_>],
    ) {
        self.lint_service_principal_source(statement, path, effect, clauses);
        self.lint_untrustworthy_condition_keys(effect, clauses);
        self.lint_redundant_wildcard_keys(clauses);
        self.lint_deny_with_unsupported_tag_key(effect, actions, clauses);
    }

    /// A resource policy granting to an AWS service principal with nothing naming the
    /// source of the call: the service calls for whatever drove it, so the grant reaches
    /// every caller that can drive the service, not only the ones the author has in mind.
    fn lint_service_principal_source(
        &mut self,
        statement: &JsonObject<'_>,
        path: &[PathElement],
        effect: Option<&str>,
        clauses: &[Clause<'_>],
    ) {
        let doc = self.doc;
        if effect != Some(EFFECT_ALLOW) || !self.is_resource_style() {
            // Only a grant can be overly permissive, and only a policy attached to a
            // resource names the principals it grants to.
            return;
        }
        let Some(property) = element(statement, "Principal") else {
            return;
        };
        let JsonValue::Object(principals) = &property.value else {
            return;
        };
        let Some(service) = principals
            .properties
            .iter()
            .rfind(|entry| entry.name.as_str().eq_ignore_ascii_case(SERVICE_PRINCIPAL_TYPE))
        else {
            return;
        };
        if clauses.iter().any(Clause::names_a_source) {
            return;
        }
        let principal_path = child(path, key("Principal"));
        self.flag(
            FINDING_TYPE_SECURITY_WARNING,
            RESTRICT_ACCESS_TO_SERVICE_PRINCIPAL,
            format!(
                "Granting access to a service principal without specifying a source is overly permissive. Use the {} condition key to grant fine-grained access.",
                or_list(SOURCE_CONDITION_KEYS)
            ),
            vec![doc.location(
                child(&principal_path, key(service.name.as_str())),
                service.range(),
            )],
        );
    }

    /// A grant guarded by a condition key the caller supplies: the value is the requester's
    /// own, so the condition keeps nobody out.
    fn lint_untrustworthy_condition_keys(&mut self, effect: Option<&str>, clauses: &[Clause<'_>]) {
        if effect != Some(EFFECT_ALLOW) {
            // A deny guarded this way is reported by no check here: it refuses access
            // rather than granting it.
            return;
        }
        for clause in clauses {
            if !self.keep_going() {
                return;
            }
            let Some(forgeable) = UNTRUSTWORTHY_CONDITION_KEYS
                .iter()
                .find(|known| clause.tests(known))
            else {
                continue;
            };
            self.flag(
                FINDING_TYPE_SECURITY_WARNING,
                UNTRUSTWORTHY_CONDITION_KEY,
                format!(
                    "The condition key {forgeable} is not a secure way to restrict access, because the caller supplies its value and can set it to anything. We recommend that you use a condition key that identifies the caller or the source of the call, such as {}.",
                    or_list(SOURCE_CONDITION_KEYS)
                ),
                vec![clause.location.clone()],
            );
        }
    }

    /// A clause whose pattern is the bare wildcard: every request matches it, so the key
    /// it names restricts nothing and only makes the condition longer.
    ///
    /// The finding names the COMPARISON the clause is written under, which is the operator
    /// with its set qualifier removed: the qualifier says how many of a request's values
    /// the comparison is applied to, and a pattern that matches everything matches whatever
    /// it is applied to.
    fn lint_redundant_wildcard_keys(&mut self, clauses: &[Clause<'_>]) {
        for clause in clauses {
            if !self.keep_going() {
                return;
            }
            if !clause.is_always_matched() {
                continue;
            }
            self.flag(
                FINDING_TYPE_SUGGESTION,
                REDUNDANT_KEY_DUE_TO_WILDCARD_IN_CONDITION,
                format!(
                    "The key {} in the condition block of {} is redundant because it is always matched. Remove this key to simplify the condition.",
                    clause.key,
                    condition_operator(clause.operator)
                ),
                vec![clause.location.clone()],
            );
        }
    }

    /// A `Deny` testing a resource tag over actions of a service that does not authorize on
    /// one: a request to those actions carries no value for the key, so the clause is never
    /// met and the statement denies none of them.
    fn lint_deny_with_unsupported_tag_key(
        &mut self,
        effect: Option<&str>,
        actions: &[Entry],
        clauses: &[Clause<'_>],
    ) {
        let doc = self.doc;
        if effect != Some(EFFECT_DENY) {
            // A grant conditioned on a key its actions do not carry admits nothing, which
            // is the safe direction; a DENY that is never met is the permissive one.
            return;
        }
        for clause in clauses {
            if !self.keep_going() {
                return;
            }
            let Some(tag) = resource_tag_of(clause.key) else {
                continue;
            };
            // The services the statement's own actions name whose requests carry no value
            // for the key, with the action entries that name them.
            let mut prefixes: Vec<&str> = Vec::new();
            let mut locations = vec![clause.location.clone()];
            for prefix in SERVICES_WITHOUT_RESOURCE_TAG_AUTHORIZATION {
                if self.denies_without_the_condition(prefix) {
                    continue;
                }
                for action in actions {
                    if !self.keep_going() {
                        return;
                    }
                    if !action_service(&action.value)
                        .is_some_and(|service| action_matches(service, prefix))
                    {
                        continue;
                    }
                    if !prefixes.contains(prefix) {
                        prefixes.push(prefix);
                    }
                    locations.push(doc.location(action.path.clone(), action.range));
                }
            }
            if prefixes.is_empty() {
                continue;
            }
            self.flag(
                FINDING_TYPE_SECURITY_WARNING,
                DENY_WITH_UNSUPPORTED_TAG_CONDITION_KEY_FOR_SERVICE,
                format!(
                    "Using the effect {EFFECT_DENY} with the condition key {RESOURCE_TAG_CONDITION_KEY}/{tag} and actions for services with the following prefixes can be overly permissive: {}. The actions for the listed services are not denied by this statement. We recommend that you move these actions to a different statement without this condition key.",
                    prefixes.join(", ")
                ),
                locations,
            );
        }
    }
}
