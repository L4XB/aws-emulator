// SPDX-License-Identifier: CC0-1.0

//! The constraints this service judges a request's own FIELDS against, and the refusal a
//! field that breaks one earns.
//!
//! The model states two different kinds of constraint, and this service answers them in two
//! different ways:
//!
//! * a constraint on a member the REQUEST NAMES — a label, a query parameter, a body member,
//!   a member of a structure inside one, or an element of a list it carries — is this
//!   service's own to judge, and it states the modelled `ValidationException` for it: the
//!   constant summary, the `reason` the shape requires, and one `fieldConstraint` per
//!   constraint the value broke, naming the member's dotted path, the bound as this service
//!   writes it ([`LENGTH_NOTATION`], [`PATTERN_NOTATION`], [`INTERVAL_NOTATION`],
//!   [`CHARACTER_CONSTRAINT`]) and the value the constraint evaluated. Each such member
//!   therefore carries `skip_validation` on its input shape in `crate::ops::types`, which
//!   takes the centralized request walk off it, and the operation applies the rule below
//!   instead.
//! * a constraint on the member shape INSIDE A COLLECTION the service does not name itself —
//!   a tag map's values, a tag key list's elements — stays with that walk, which reports it
//!   ahead of any handler; `crate::service` only re-words the clause it renders.
//!
//! Every rule here carries the bounds the model declares for that member's target shape, read
//! from the model with
//! `smithy_query(query="shape",shape="<Target>",model_path="services/service-com-amazonaws-cloudextensions-controlplane/smithy-model/com-amazonaws-cloudextensions-controlplane.json")`,
//! and the operations that apply it name it rather than spelling a bound of their own, so two
//! operations cannot judge one member differently. They are RESTATED here rather than read off
//! the generated schemas because `skip_validation` is what takes the walk off those members:
//! it drops exactly these constraint traits from the schema, so there is nothing left there to
//! read them from.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use crate::ops::types::*;

use super::{constraint_violation, validation_failure};

/// How a refusal writes a `@length` bound: `len(<min>,<max>)`, with the minimum a `@length`
/// without one declares (`0`, the smallest length Smithy's `@length` can bound).
pub const LENGTH_NOTATION: &str = "len";

/// How a refusal writes a `@pattern`: `regexp(<expression>)`, the expression exactly as the
/// model declares it, anchors included — a client that lifts it out of the refusal
/// re-validates against the expression the check itself used.
const PATTERN_NOTATION: &str = "regexp";

/// How a refusal writes a bounded numeric interval: `between(<min>,<max>)`, both ends
/// inclusive — the counterpart of [`LENGTH_NOTATION`] for a numeric value.
///
/// The ONE token this service writes such an interval with, whether the interval is a
/// `@range` the model declares on a member a request names or the interval a published
/// extension declares for one of its settings
/// ([`super::entry_rules`]): a caller branching on the token matches one spelling for the
/// whole API.
pub const INTERVAL_NOTATION: &str = "between";

/// How a refusal names the character class of an ENCODED value — a pagination token — whose
/// characters are outside the alphabet its encoding writes.
///
/// A named class rather than the expression itself ([`PATTERN_NOTATION`]): the requirement is
/// the encoding, not a grammar the caller composes a value under, and the name is what tells
/// a paginating client that the token it holds is unreadable rather than mis-sized.
const CHARACTER_CONSTRAINT: &str = "base64Character";

/// A `@length` bound as the model declares it, with the minimum a declaration without one
/// states (`0`, the smallest length Smithy's `@length` can bound).
#[derive(Debug, Clone, Copy)]
pub struct LengthBound {
    /// The fewest characters the member admits.
    pub min: i64,
    /// The most characters it admits.
    pub max: i64,
}

/// The constraints the model declares on ONE member a request names, and the member path a
/// refusal states them at.
///
/// `@length` counts characters, as the model's `@length` does on a string.
#[derive(Debug, Clone, Copy)]
pub struct FieldRule {
    /// "The path of the field that failed validation, with nested members joined by dots."
    pub field: &'static str,
    /// The `@length` the member's target shape declares, or `None` where it declares none.
    pub length: Option<LengthBound>,
    /// The `@pattern` expression as the model writes it, or `None` where it declares none.
    pub pattern: Option<&'static str>,
    /// Whether the EMPTY string satisfies this member whatever [`Self::length`] and
    /// [`Self::pattern`] state.
    ///
    /// True for a member the empty string states NO VALUE for rather than a value of its own,
    /// which is what the recorded service admits it as: there is then nothing for the value's
    /// own length and grammar to judge. The model spells it out where the string also REMOVES
    /// a stored value, as its own shape widened to admit that string
    /// (`ClearableDescription_256` beside `Description_256`). A refusal states the bound of
    /// the VALUE — the recorded refusal of an over-long description on an update names
    /// `len(1,256)`, the description's own bound and not the widened one — so the string is
    /// admitted here instead of widening what the refusal states.
    pub admits_empty: bool,
    /// Whether a refusal about this member's PATTERN echoes the value it refused. False for
    /// a member whose value tells the caller nothing it does not already hold.
    pub echoes_value: bool,
}

impl FieldRule {
    /// A rule stating the bounds the model declares on this member's target shape.
    const fn new(
        field: &'static str,
        length: Option<LengthBound>,
        pattern: Option<&'static str>,
    ) -> Self {
        Self {
            field,
            length,
            pattern,
            admits_empty: false,
            echoes_value: true,
        }
    }

    /// This rule with the empty string admitted as the one that states no value for the
    /// member ([`Self::admits_empty`]).
    const fn admitting_empty(self) -> Self {
        Self {
            admits_empty: true,
            ..self
        }
    }

    /// This rule with the value half of its refusal withheld.
    const fn withholding(self) -> Self {
        Self {
            echoes_value: false,
            ..self
        }
    }

    /// EVERY `fieldConstraint` `value` breaks, in the order the model declares the
    /// constraints — the length first, then the pattern — and empty when it satisfies them
    /// all.
    ///
    /// A value breaking two constraints of one member earns ONE entry PER CONSTRAINT, which
    /// is what `errors` is ("A list of specific field-level validation errors"): a caller
    /// told only that a value is too short pads it and is refused again for the grammar it
    /// also broke. A length refusal reports the LENGTH the check counted ("or its length
    /// when the constraint is len"); a pattern refusal reports the value itself.
    pub fn violations(&self, value: &str) -> Vec<FieldConstraint> {
        self.violations_at(self.field, value)
    }

    /// [`Self::violations`] stated at `field` rather than at [`Self::field`], for a rule
    /// applied to a value inside a COLLECTION: the entry names the offending element, not
    /// the member that holds it ([`ElementRule`]).
    pub fn violations_at(&self, field: &str, value: &str) -> Vec<FieldConstraint> {
        if self.admits_empty && value.is_empty() {
            return Vec::new();
        }
        let mut broken = Vec::new();
        let counted = i64::try_from(value.chars().count()).unwrap_or(i64::MAX);
        if let Some(LengthBound { min, max }) = self.length {
            if counted < min || counted > max {
                broken.push(constraint_violation(
                    field,
                    Some(&counted.to_string()),
                    &format!("{LENGTH_NOTATION}({min},{max})"),
                ));
            }
        }
        if let Some(pattern) = self.pattern {
            if !matches(pattern, value) {
                broken.push(constraint_violation(
                    field,
                    self.echoes_value.then_some(value),
                    &format!("{PATTERN_NOTATION}({pattern})"),
                ));
            }
        }
        broken
    }

    /// [`Self::violations`] for a member the request may omit: an absent member breaks no
    /// constraint of its own.
    pub fn violations_in(&self, value: Option<&str>) -> Vec<FieldConstraint> {
        value.map(|value| self.violations(value)).unwrap_or_default()
    }
}

/// The constraints the model declares on the ELEMENTS of a list a request names, and the
/// bound on how many of them it may carry.
///
/// A list is judged element by element, and a refusal names the ELEMENT: "The path of the
/// field that failed validation, with nested members joined by dots", which for an element
/// is the member joined to that element's own position in the list the request sent.
#[derive(Debug, Clone, Copy)]
pub struct ElementRule {
    /// The member path the list itself sits at.
    pub member: &'static str,
    /// The most elements the member admits (`@length` on the list shape).
    pub max_entries: i64,
    /// The constraints the model declares on the element shape.
    pub element: FieldRule,
}

impl ElementRule {
    /// Every `fieldConstraint` the elements of `values` break: the list's own size bound
    /// first, then each element that breaks one, named at its own position.
    ///
    /// The positions are counted from zero, as a caller indexes the list it sent.
    pub fn violations_in(&self, values: Option<&[String]>) -> Vec<FieldConstraint> {
        let Some(values) = values else {
            return Vec::new();
        };
        let counted = i64::try_from(values.len()).unwrap_or(i64::MAX);
        if counted > self.max_entries {
            return vec![constraint_violation(
                self.member,
                Some(&counted.to_string()),
                &format!("{LENGTH_NOTATION}(0,{})", self.max_entries),
            )];
        }
        values
            .iter()
            .enumerate()
            .flat_map(|(position, value)| {
                self.element
                    .violations_at(&format!("{}.{position}", self.member), value)
            })
            .collect()
    }
}

/// How a PAGINATION TOKEN is read, which is not how a scalar member is judged: a token is an
/// encoded string this service issued, so what is asked of it is whether it is one.
///
/// A token is DECODED rather than measured. Two things make a value no rendering of bytes at
/// all, and neither is a bound: a character the alphabet does not write, and a length that
/// leaves a final group of ONE character, which encodes no byte. Either is reported as the
/// character class ([`CHARACTER_CONSTRAINT`]).
///
/// The `@length` the model declares is NOT applied: it describes the tokens the service
/// MINTS, and a caller never composes one — a value longer than any token this service issues
/// is simply a value it did not issue, which is [`super::invalid_next_token`]'s semantic
/// problem, exactly as a value of the right size that names no position is.
#[derive(Debug, Clone, Copy)]
pub struct TokenRule {
    /// The member path a refusal states the token's constraints at.
    pub field: &'static str,
    /// The alphabet the encoding writes, as the model declares it.
    pub alphabet: &'static str,
}

impl TokenRule {
    /// The `fieldConstraint` `value` breaks as a token, and none when it renders bytes at
    /// all.
    ///
    /// The entry echoes nothing: a token is opaque, so its text tells the caller nothing it
    /// does not already hold, and what is wrong is the rendering rather than one character of
    /// it.
    pub fn violations(&self, value: &str) -> Vec<FieldConstraint> {
        match self.renders_bytes(value) {
            true => Vec::new(),
            false => vec![constraint_violation(self.field, None, CHARACTER_CONSTRAINT)],
        }
    }

    /// Whether `value` is a rendering of bytes at all: every character one the alphabet the
    /// model declares writes, and a length that leaves no final group of one character.
    ///
    /// Nothing is decoded here and no codec is re-implemented: a base64 group carries 2, 3 or
    /// 4 characters (1, 2 or 3 bytes), so a length that leaves ONE character over encodes no
    /// byte and renders nothing, whatever those characters are. The empty string carries no
    /// group at all, which the modelled expression refuses too. What the bytes then MEAN is
    /// the store's to say ([`super::token_position`]), which is where the token is really
    /// decoded.
    fn renders_bytes(&self, value: &str) -> bool {
        matches(self.alphabet, value) && value.chars().count() % 4 != 1
    }

    /// [`Self::violations`] for a listing the request resumes no page of.
    pub fn violations_in(&self, value: Option<&str>) -> Vec<FieldConstraint> {
        value.map(|value| self.violations(value)).unwrap_or_default()
    }
}

/// The `@range` the model declares on ONE numeric member a request names.
#[derive(Debug, Clone, Copy)]
pub struct RangeRule {
    /// The member path a refusal states the range at.
    pub field: &'static str,
    /// The `@range` minimum.
    pub min: i32,
    /// The `@range` maximum.
    pub max: i32,
}

impl RangeRule {
    /// The `fieldConstraint` `value` breaks, and none when it is inside the range or the
    /// request omitted the member.
    pub fn violations_in(&self, value: Option<i32>) -> Vec<FieldConstraint> {
        let Some(value) = value.filter(|value| *value < self.min || *value > self.max) else {
            return Vec::new();
        };
        vec![constraint_violation(
            self.field,
            Some(&value.to_string()),
            &format!("{INTERVAL_NOTATION}({},{})", self.min, self.max),
        )]
    }
}

/// The modelled `ValidationException` reporting every constraint `violations` holds, or
/// `None` when the request broke none.
///
/// A request breaking several of them is ONE refusal carrying one `fieldConstraint` per
/// broken constraint, which is what `errors` is ("A list of specific field-level validation
/// errors"), in the order the operation applies the rules.
pub fn field_refusal(violations: Vec<Vec<FieldConstraint>>) -> Option<ValidationException> {
    let errors: Vec<ValidationError> = violations
        .into_iter()
        .flatten()
        .map(ValidationError::fieldConstraint)
        .collect();
    (!errors.is_empty()).then(|| validation_failure(errors))
}

/// Whether `value` satisfies the Smithy `@pattern` `expression`.
///
/// Smithy pattern semantics are a find rather than an anchored match, which is
/// `::regex::Regex::is_match`; every expression this module names is anchored by the model
/// itself. Compiled expressions are cached, so each compiles at most once per process, and
/// an expression that does not compile is treated as matching — a model this service cannot
/// read is never a reason to refuse a value a caller was entitled to send.
fn matches(expression: &'static str, value: &str) -> bool {
    static COMPILED: LazyLock<Mutex<HashMap<&'static str, ::regex::Regex>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));

    /// The cache, taken for a lookup and for an insert and never held across a compile or a
    /// match; poisoning is recovered from rather than propagated, since a compiled
    /// expression cannot be corrupted by a panic elsewhere.
    fn locked() -> std::sync::MutexGuard<'static, HashMap<&'static str, ::regex::Regex>> {
        COMPILED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    let cached = locked().get(expression).cloned();
    if let Some(compiled) = cached {
        return compiled.is_match(value);
    }
    let Ok(compiled) = ::regex::Regex::new(expression) else {
        return true;
    };
    locked().entry(expression).or_insert_with(|| compiled.clone());
    compiled.is_match(value)
}

// The expressions the model declares, named once each because several members share one.

/// `Identifier`: "A value used to look up a resource. Accepts either the resource's id or
/// name", so its pattern is the union of the `Id` and `Name` productions.
const IDENTIFIER_PATTERN: &str = r"^([a-z0-9]{10,63}|[a-z][a-z0-9]+([_-][a-z0-9]+)*)$";

/// `Name`: a lowercase name with single separators between its parts.
const NAME_PATTERN: &str = r"^[a-z][a-z0-9]+([_-][a-z0-9]+)*$";

/// `Description_256`: text that "must not start with a space or contain control
/// characters".
const DESCRIPTION_PATTERN: &str = r"^[^ \p{Cc}][^\p{Cc}]*$";

/// `RoleArn`: the ARN of an IAM role.
const ROLE_ARN_PATTERN: &str = r"^arn:[a-z0-9-]+:iam:[a-z0-9-]*:[0-9]{0,12}:role/[a-zA-Z0-9/_+=,.@-]+$";

/// `ExtensionId`: "its namespace and name joined by a colon".
const EXTENSION_ID_PATTERN: &str = r"^[a-z0-9]{3,16}:[a-z][a-z0-9]+([_-][a-z0-9]+)*$";

/// `ClientToken`: printable ASCII.
const CLIENT_TOKEN_PATTERN: &str = r"^[!-~]+$";

/// `NextToken`: the alphabet this service's own tokens are written in.
const NEXT_TOKEN_PATTERN: &str = r"^[A-Za-z0-9_-]+$";

/// `Arn`: "The Amazon Resource Name (ARN) that uniquely identifies a Cloud Extensions
/// resource" — the partition, this service's own vendor field, a region, an account id or
/// the published-resource token, and the resource's own path.
const RESOURCE_ARN_PATTERN: &str =
    r"^arn:[a-z0-9-]+:cloudextensions:[a-z0-9-]*:([0-9]{0,12}|aws):[a-z]+/[a-zA-Z0-9/_:-]+$";

/// `CapabilityPath`: "a capability id, optionally followed by dot-separated child ids or
/// list indexes", as this service PUBLISHES the expression.
///
/// The same language the model's own spelling accepts
/// (`^[a-z][a-zA-Z0-9]{2,31}(\.([a-z][a-zA-Z0-9]{2,31}|0|[1-9][0-9]?))*$`), written with
/// every group NON-CAPTURING, which is how a refusal quotes it: nothing in the expression is
/// captured, and a client that lifts the expression out of a refusal re-validates against the
/// production rather than against a capture layout. The two spellings are held to accepting
/// and rejecting exactly the same paths by this module's own tests.
const CAPABILITY_PATH_PATTERN: &str =
    r"^[a-z](?:[a-zA-Z0-9]{2,31})(?:\.(?:[a-z](?:[a-zA-Z0-9]{2,31})|0|[1-9][0-9]?))*$";

/// `SemanticVersion`: major.minor.patch, each segment without leading zeros.
const SEMANTIC_VERSION_PATTERN: &str =
    r"^(0|[1-9]\d{0,7})\.(0|[1-9]\d{0,7})\.(0|[1-9]\d{0,7})$";

/// `SemanticVersionSelector`: a version prefix, with the segments it leaves out spelled `x`,
/// `X`, `*` or omitted.
const VERSION_SELECTOR_PATTERN: &str =
    r"^(0|[1-9]\d{0,7})(\.[xX*](\.[xX*])?|\.(0|[1-9]\d{0,7})(\.([xX*]|0|[1-9]\d{0,7}))?)?$";

// The rules themselves, one per member path, each stating the bounds of the shape that
// member targets.

/// The `identifier` label of the profile- and entry-addressed operations (`Identifier`,
/// len 1..1011).
pub const IDENTIFIER: FieldRule = FieldRule::new(
    "identifier",
    Some(LengthBound { min: 1, max: 1011 }),
    Some(IDENTIFIER_PATTERN),
);

/// The `profileIdentifier` label of the entry operations (`Identifier`, len 1..1011).
pub const PROFILE_IDENTIFIER: FieldRule = FieldRule::new(
    "profileIdentifier",
    Some(LengthBound { min: 1, max: 1011 }),
    Some(IDENTIFIER_PATTERN),
);

/// The `name` a profile or an entry is created or renamed with (`Name`, len 2..32).
pub const NAME: FieldRule = FieldRule::new(
    "name",
    Some(LengthBound { min: 2, max: 32 }),
    Some(NAME_PATTERN),
);

/// The `name` a listing filters on.
///
/// A filter SELECTS ON a profile's name, so it is judged against the rule a profile name
/// itself is judged by (`Name`, len 2..32 with the name production) rather than against the
/// wider bound of the raw query member the request carries it in (`String_1_32`): a value no
/// profile name could ever hold names no profile, and a caller told the wider bound sends it
/// again. The member path is the one THIS request names it at, which is the same `name`.
pub const NAME_FILTER: FieldRule = FieldRule::new(
    "name",
    Some(LengthBound { min: 2, max: 32 }),
    Some(NAME_PATTERN),
);

/// The `description` of a create (`Description_256`, len 1..256), which admits the empty
/// string that states no description: the recorded service accepts such a create and answers
/// the description it stored, so the description's own bound and grammar judge a description
/// and not the absence of one.
pub const DESCRIPTION: FieldRule = FieldRule::new(
    "description",
    Some(LengthBound { min: 1, max: 256 }),
    Some(DESCRIPTION_PATTERN),
)
.admitting_empty();

/// The `description` of an update (`ClearableDescription_256`), which admits the empty
/// string that removes the stored one and otherwise holds a description's own bound.
pub const CLEARABLE_DESCRIPTION: FieldRule = FieldRule::new(
    "description",
    Some(LengthBound { min: 1, max: 256 }),
    Some(DESCRIPTION_PATTERN),
)
.admitting_empty();

/// The `clientToken` of a create (`ClientToken`, len 1..64).
pub const CLIENT_TOKEN: FieldRule = FieldRule::new(
    "clientToken",
    Some(LengthBound { min: 1, max: 64 }),
    Some(CLIENT_TOKEN_PATTERN),
);

/// The `extensionIdentifier` an entry binds (`ExtensionId`, len 6..49).
pub const EXTENSION_IDENTIFIER: FieldRule = FieldRule::new(
    "extensionIdentifier",
    Some(LengthBound { min: 6, max: 49 }),
    Some(EXTENSION_ID_PATTERN),
);

/// The `executionRole` an entry is created with (`RoleArn`, len 20..1011).
pub const EXECUTION_ROLE: FieldRule = FieldRule::new(
    "executionRole",
    Some(LengthBound { min: 20, max: 1011 }),
    Some(ROLE_ARN_PATTERN),
);

/// The `executionRole` an entry UPDATE sets (`ClearableRoleArn`), which admits the empty
/// string that removes the entry's own role — "so the profile's default applies" — and
/// otherwise holds a role ARN's own bound.
pub const CLEARABLE_EXECUTION_ROLE: FieldRule = FieldRule::new(
    "executionRole",
    Some(LengthBound { min: 20, max: 1011 }),
    Some(ROLE_ARN_PATTERN),
)
.admitting_empty();

/// The `extensionDefaults.executionRole` a profile sets (`ClearableRoleArn`), which admits
/// the empty string that removes the stored default and otherwise holds a role ARN's own
/// bound.
pub const DEFAULT_EXECUTION_ROLE: FieldRule = FieldRule::new(
    "extensionDefaults.executionRole",
    Some(LengthBound { min: 20, max: 1011 }),
    Some(ROLE_ARN_PATTERN),
)
.admitting_empty();

/// The `versionPolicy.versionSelector` an entry constrains its releases with
/// (`SemanticVersionSelector`, which declares no `@length`).
pub const VERSION_SELECTOR: FieldRule = FieldRule::new(
    "versionPolicy.versionSelector",
    None,
    Some(VERSION_SELECTOR_PATTERN),
);

/// The `extensionVersion` a catalog read asks for (`SemanticVersion`, which declares no
/// `@length`).
pub const EXTENSION_VERSION: FieldRule =
    FieldRule::new("extensionVersion", None, Some(SEMANTIC_VERSION_PATTERN));

/// The `versionSelector` a version listing filters its releases with
/// (`SemanticVersionSelector`, which declares no `@length`). The same production
/// [`VERSION_SELECTOR`] holds an entry's policy to, stated at the member path THIS request
/// names it at.
pub const VERSION_SELECTOR_FILTER: FieldRule =
    FieldRule::new("versionSelector", None, Some(VERSION_SELECTOR_PATTERN));

/// The `nextToken` a listing resumes from (`NextToken`, the base64url alphabet), read as the
/// encoded token it is rather than as a scalar member.
pub const NEXT_TOKEN: TokenRule = TokenRule {
    field: "nextToken",
    alphabet: NEXT_TOKEN_PATTERN,
};

/// The capability paths an entry `approve`s (`CapabilityPathList`, at most 100 elements of
/// `CapabilityPath`, len 3..128 over the capability-path production).
pub const APPROVE: ElementRule = ElementRule {
    member: "approve",
    max_entries: 100,
    element: FieldRule::new(
        "approve",
        Some(LengthBound { min: 3, max: 128 }),
        Some(CAPABILITY_PATH_PATTERN),
    ),
};

/// The `resourceArn` the ARN-addressed tagging operations name a resource by (`Arn`, len
/// 20..1011 over this service's ARN production).
///
/// Judged by the layer in front of this service rather than reported as a `fieldConstraint`
/// ([`super::foreign_resource_arn`]), which is why nothing here echoes the value: that layer
/// states one fixed sentence per class and names neither the value nor the expression.
pub const RESOURCE_ARN: FieldRule = FieldRule::new(
    "resourceArn",
    Some(LengthBound { min: 20, max: 1011 }),
    Some(RESOURCE_ARN_PATTERN),
)
.withholding();

/// The `maxResults` a listing asks for (`MaxResults`, range 1..100).
pub const MAX_RESULTS: RangeRule = RangeRule {
    field: "maxResults",
    min: 1,
    max: 100,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// The one violation `broken` holds, with the case named when it holds another number.
    fn only(case: &str, broken: &[FieldConstraint]) -> FieldConstraint {
        assert_eq!(
            broken.len(),
            1,
            "case {case:?}: expected one broken constraint, got {broken:?}"
        );
        broken[0].clone()
    }

    /// A length refusal names the bound in the service's own notation and reports the length
    /// the check counted, not the value.
    #[test]
    fn a_length_refusal_states_the_bound_and_the_length() {
        let value = "x".repeat(257);
        let violation = only(
            "a 257-character description",
            &DESCRIPTION.violations(&value),
        );
        assert_eq!(
            violation.field.as_deref(),
            Some("description"),
            "got {violation:?}"
        );
        assert_eq!(
            violation.constraint.as_deref(),
            Some("len(1,256)"),
            "got {violation:?}"
        );
        assert_eq!(violation.value.as_deref(), Some("257"), "got {violation:?}");
    }

    /// A pattern refusal names the expression the model declares and echoes the value it
    /// refused.
    #[test]
    fn a_pattern_refusal_states_the_expression() {
        let violation = only(
            "a user ARN where a role ARN belongs",
            &EXECUTION_ROLE.violations("arn:aws:iam::000000000000:user/not-a-role"),
        );
        assert_eq!(
            violation.constraint.as_deref(),
            Some(&format!("regexp({ROLE_ARN_PATTERN})")[..]),
            "got {violation:?}"
        );
        assert_eq!(
            violation.value.as_deref(),
            Some("arn:aws:iam::000000000000:user/not-a-role"),
            "got {violation:?}"
        );
    }

    /// RULE: a value that breaks SEVERAL of its member's constraints earns one entry per
    /// broken constraint, in the order the model declares them — the length, then the
    /// pattern — so a caller is told every rule it has to satisfy rather than the first one.
    ///
    /// The rows span what the rule generalises over: which constraints a value breaks (the
    /// length alone, the pattern alone, both, neither) and which member declares them.
    #[test]
    fn every_constraint_a_value_breaks_is_reported() {
        let name_pattern = format!("regexp({NAME_PATTERN})");
        // (case, the rule, the value, the constraints it earns in order)
        let rows: &[(&str, FieldRule, &str, &[&str])] = &[
            (
                "a name filter one character short of the profile-name rule",
                NAME_FILTER,
                "q",
                &["len(2,32)", &name_pattern],
            ),
            (
                "a name filter inside the length but outside the grammar",
                NAME_FILTER,
                "Quorum",
                &[&name_pattern],
            ),
            (
                "a name filter the empty string",
                NAME_FILTER,
                "",
                &["len(2,32)", &name_pattern],
            ),
            (
                "a name filter that is a profile name",
                NAME_FILTER,
                "audit-profile",
                &[],
            ),
            (
                "a client token one character past its bound, inside its alphabet",
                CLIENT_TOKEN,
                &"t".repeat(65),
                &["len(1,64)"],
            ),
        ];
        for (case, rule, value, expected) in rows {
            let broken = rule.violations(value);
            let stated: Vec<&str> = broken
                .iter()
                .filter_map(|entry| entry.constraint.as_deref())
                .collect();
            assert_eq!(
                stated, *expected,
                "case {case:?}: expected {expected:?}, got {broken:?}"
            );
        }
    }

    /// RULE: a pagination token is read as the encoded value it is — a character the encoding
    /// does not write, and a length that leaves a final group of one character, each make it
    /// no rendering of bytes at all — and the refusal names that character class and echoes
    /// nothing.
    ///
    /// The rows span what the rule generalises over: a token outside the alphabet, the empty
    /// token, a length that leaves a group of one, each other length a group can leave, and a
    /// token far longer than any this service mints.
    #[test]
    fn a_token_is_read_as_a_rendering_of_bytes() {
        // (case, the token, whether it renders bytes at all)
        let rows: &[(&str, String, bool)] = &[
            (
                "a token carrying a character the alphabet does not write",
                "not a token".to_string(),
                false,
            ),
            (
                "a token carrying base64's own padding, which this alphabet does not write",
                "dG9rZW4=".to_string(),
                false,
            ),
            ("the empty token", String::new(), false),
            (
                "a single character, which encodes no byte",
                "a".to_string(),
                false,
            ),
            (
                "a length that leaves a final group of one character",
                "t".repeat(1025),
                false,
            ),
            (
                "a length that leaves a group of two, which encodes one byte",
                "t".repeat(1026),
                true,
            ),
            (
                "a length that leaves a group of three, which encodes two bytes",
                "t".repeat(1027),
                true,
            ),
            (
                "a length of whole groups, far past any token this service mints",
                "t".repeat(4096),
                true,
            ),
            ("a token of the alphabet, in whole groups", "AbC-9_dE".to_string(), true),
        ];
        for (case, token, renders) in rows {
            let broken = NEXT_TOKEN.violations(token);
            let stated: Vec<&str> = broken
                .iter()
                .filter_map(|entry| entry.constraint.as_deref())
                .collect();
            let expected: Vec<&str> = match renders {
                true => Vec::new(),
                false => vec!["base64Character"],
            };
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {broken:?}"
            );
            assert!(
                broken.iter().all(|entry| entry.value.is_none()),
                "case {case:?}: a token is opaque and is never echoed, got {broken:?}"
            );
        }
    }

    /// One list a request carries, and the `(field, constraint)` pairs its elements earn.
    struct ElementCase<'c> {
        case: &'c str,
        /// The elements the request sends, in order.
        elements: &'c [&'c str],
        /// The `(field, constraint)` pairs the refusal states, in order.
        expected: &'c [(&'c str, &'c str)],
    }

    /// RULE: a constraint an ELEMENT of a list breaks is reported at that element — the
    /// member joined to the element's own position, counted from zero — and the list's own
    /// size bound is reported at the member.
    ///
    /// The rows span what the rule generalises over: which element breaks a rule (the first,
    /// a later one, several), which constraint it breaks, and a list that breaks none.
    #[test]
    fn an_elements_constraint_is_reported_at_that_element() {
        let path_pattern = format!("regexp({CAPABILITY_PATH_PATTERN})");
        let rows = [
            ElementCase {
                case: "the first element outside the capability-path grammar",
                elements: &["ParameterStoreRead"],
                expected: &[("approve.0", &path_pattern)],
            },
            ElementCase {
                case: "a later element outside it, the ones before it inside",
                elements: &["secretsmanager", "cacheFiles", "Not.A.Path"],
                expected: &[("approve.2", &path_pattern)],
            },
            ElementCase {
                case: "two elements, each outside it",
                elements: &["Nope", "alsoNope.X"],
                expected: &[("approve.0", &path_pattern), ("approve.1", &path_pattern)],
            },
            ElementCase {
                case: "an element shorter than the element shape admits",
                elements: &["ab"],
                expected: &[("approve.0", "len(3,128)"), ("approve.0", &path_pattern)],
            },
            ElementCase {
                case: "every element a capability path",
                elements: &["secretsmanager", "parameterStoreRead.0", "cache.files1"],
                expected: &[],
            },
            ElementCase {
                case: "no element at all",
                elements: &[],
                expected: &[],
            },
        ];
        for ElementCase {
            case,
            elements,
            expected,
        } in rows
        {
            let values: Vec<String> = elements.iter().map(|path| (*path).to_string()).collect();
            let broken = APPROVE.violations_in(Some(&values));
            let stated: Vec<(&str, &str)> = broken
                .iter()
                .map(|entry| {
                    (
                        entry.field.as_deref().unwrap_or_default(),
                        entry.constraint.as_deref().unwrap_or_default(),
                    )
                })
                .collect();
            assert_eq!(
                stated, *expected,
                "case {case:?}: expected {expected:?}, got {broken:?}"
            );
        }

        // One element past the list's own bound is the MEMBER's constraint, reported once
        // however many elements there are.
        let too_many: Vec<String> = (0..101).map(|_| "secretsmanager".to_string()).collect();
        let over = only("101 approvals", &APPROVE.violations_in(Some(&too_many)));
        assert_eq!(over.field.as_deref(), Some("approve"), "got {over:?}");
        assert_eq!(over.constraint.as_deref(), Some("len(0,100)"), "got {over:?}");
        assert_eq!(over.value.as_deref(), Some("101"), "got {over:?}");
    }

    /// RULE: the capability-path expression a refusal quotes accepts and rejects exactly the
    /// paths the model's own spelling of it does — the two differ only in whether their
    /// groups capture.
    ///
    /// The rows span what the expressions generalise over: one segment at each end of the
    /// segment-length bound, several segments, a list index as a segment, and each way a path
    /// can break the production (an uppercase first character, a segment too short, a leading
    /// zero in an index, an index past two digits, an empty segment).
    #[test]
    fn the_published_capability_path_expression_accepts_what_the_model_does() {
        /// The model's own spelling, as
        /// `smithy_query(query="shape",shape="CapabilityPath")` reports it.
        const AS_MODELLED: &str = r"^[a-z][a-zA-Z0-9]{2,31}(\.([a-z][a-zA-Z0-9]{2,31}|0|[1-9][0-9]?))*$";

        let rows: &[(&str, &str)] = &[
            ("the shortest segment the production admits", "abc"),
            ("the longest one", &"a".repeat(32)),
            ("one past the longest", &"a".repeat(33)),
            ("several segments", "parameterStoreRead.ttlSeconds.cacheFiles"),
            ("a list index as a segment", "secretsmanager.0"),
            ("a two-digit index", "secretsmanager.99"),
            ("a three-digit index", "secretsmanager.100"),
            ("an index with a leading zero", "secretsmanager.01"),
            ("an uppercase first character", "ParameterStoreRead"),
            ("a segment of two characters", "ab"),
            ("an empty segment", "secretsmanager..files"),
            ("a segment separated by something else", "secrets/manager"),
            ("nothing at all", ""),
        ];
        for (case, path) in rows {
            assert_eq!(
                matches(CAPABILITY_PATH_PATTERN, path),
                matches(AS_MODELLED, path),
                "case {case:?}: the published expression and the model's must agree on \
                 {path:?}"
            );
        }
    }

    /// A value inside every bound breaks nothing, and an absent member breaks nothing
    /// either.
    #[test]
    fn a_value_inside_the_bounds_is_no_violation() {
        assert!(NAME.violations("audit-profile").is_empty());
        assert!(NAME.violations_in(None).is_empty());
        assert!(CLEARABLE_DESCRIPTION.violations("").is_empty());
        assert!(NEXT_TOKEN.violations_in(None).is_empty());
        assert!(APPROVE.violations_in(None).is_empty());
        assert!(MAX_RESULTS.violations_in(None).is_empty());
        assert!(MAX_RESULTS.violations_in(Some(100)).is_empty());
        assert!(!MAX_RESULTS.violations_in(Some(0)).is_empty());
    }
}
