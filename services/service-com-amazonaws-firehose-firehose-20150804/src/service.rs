// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-firehose-firehose-20150804` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. EDITED HERE: a request this endpoint's own JSON-RPC surface owns — one
//!   whose `x-amz-target` names no operation of this API, and one whose body the JSON wire
//!   could not read — is served by that surface (`front_door`); every other request resolves
//!   to the SAME operation the generated routing table holds, wrapped in
//!   `authorization::Authorized` so IAM decides the call before the handler runs.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. Firehose words those refusals itself: the clause names the
//!   member path and the constraint and never the value that was rejected, a
//!   `@pattern` is reported as the expression a value must satisfy rather than as the
//!   model's anchored string (see `constraint_clause` / `reported_pattern`), and a value
//!   submitted as an element of a list of constrained strings is reported against the list
//!   with that element's whole constraint set, whose `@pattern` clause quotes the
//!   expression with exactly the look-around clauses the offending element broke
//!   (`element_constraints`), an
//!   enumerated type's value set is
//!   listed in the order the table it is held in is walked, over the order this service's
//!   own set is built in (`enum_value_sets`), and the clauses of one refusal are stated in
//!   the order the CONSTRAINT CLASS decides rather than the order the validating walk
//!   collected them in (`clause_order`).
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. EDITED HERE: a target naming this API and an operation
//!   it does not publish is this endpoint's own unknown-operation refusal (`front_door`),
//!   not the framework's modelled-but-unregistered signal.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.
//!
//! This file also owns the sentences the HANDLERS state for the rules they enforce
//! themselves (`already_exists_message` and friends), so every operation words the same
//! refusal the same way instead of spelling its own — and the modelled constraints the
//! request boundary cannot enforce (`check_tag_keys` / `check_tag_key_characters` /
//! `check_tag_key_list` / `bucket_arn_violations` / `prefix_violations` /
//! `non_blank_violations`), so a handler
//! judging one refuses in the words the boundary would have used, and a handler judging
//! SEVERAL of them states every violation the request carries in ONE report
//! (`check_constraints` over those readers), the way the boundary walk accumulates its own.
//! The namespace a tag key may not open with is BOTH:
//! a request-shape clause of `TagKey`'s pattern where a request addresses a STORED tag
//! set, and the service's own tag policy (`RESERVED_TAG_KEYS_MESSAGE` /
//! `names_reserved_tag_key`) where a request carries a tag set for a resource it creates.
//!
//! WHICH of the shared stated value-set orders this service takes, and the evidence for
//! it, is `enum_value_sets` — which also publishes the order an enumerated type's own set
//! is built in, for the one type this checkout's model declares in another order.

mod authorization;
mod clause_order;
mod enum_value_sets;
pub mod front_door;

use aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use aws_smithy_schema::{Schema, ShapeId, ShapeType, TraitMap};
use aws_smithy_schema_server::constraints::{validate, PatternTrait};
use smithy_server_runtime::{
    http, ErasedOperation, OperationRoutingTable, Refusal, Refused, Service, Violation,
    ViolationKind,
};
use std::sync::{Arc, LazyLock};

/// The error code this service answers an input-constraint violation with: the
/// `ValidationException` the framework's own renderer names for a request refused at the
/// model's boundary (HTTP 400). Restated here because `override_refusal` replaces the
/// code and the message together.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The error code Firehose answers a value that is not an IAM role ARN with.
///
/// NOT a modelled shape — the service model carries no `InvalidParameterValueException`,
/// and `CreateDeliveryStream`'s modelled error set is `InvalidArgumentException`,
/// `InvalidKMSResourceException`, `LimitExceededException`, `ResourceInUseException`
/// (`smithy_query(query="operation", operation="CreateDeliveryStream")`). Firehose
/// nevertheless answers a role ARN of the wrong SHAPE under this code rather than under
/// the generic constraint error: it validates the role itself, and it is the code a
/// client branches on, so it is what this service answers too.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The `@pattern` a `RoleARN` member carries
/// (`smithy_query(query="shape", shape="RoleARN")`), which is what says a value is being
/// read as an IAM role ARN rather than as any other constrained string. Every `RoleARN`
/// member of every operation targets that one shape, so matching the expression — and not
/// a member path — is what makes the rule below hold wherever a role is taken.
const ROLE_ARN_PATTERN: &str = r"^arn:.*:iam::\d{12}:role/[a-zA-Z_0-9+=,.@\-_/]+$";

/// What Firehose states for a role ARN that does not have the shape of one: the fault is
/// the role, and the sentence names neither the value nor the member, because a role is
/// validated by the service and not by the generic constraint walk.
const INVALID_ROLE_ARN: &str = "Invalid role ARN.";

/// What Firehose states for an Amazon S3 destination configuration it has to build whole —
/// a destination of a new type merges no parameter of the old one — that carries no role:
/// the parameter that is missing and the destination it is required for, as fixed text
/// with nothing of the request in it, and nothing of why the service merged no value.
pub const REQUIRED_S3_ROLE_ARN: &str = "Role ARN is required for S3 destination";

/// Render one constraint violation the way Firehose states it: the member path and the
/// violated constraint, and NOTHING of the value that was rejected.
///
/// Returns `None` for a violation class this service has no wording for, which lets
/// [`constraint_envelope`] decline the whole refusal and keep the framework's wording
/// rather than invent a sentence for it ([`ViolationKind`] is `#[non_exhaustive]`, so a
/// class can be added upstream).
fn constraint_clause(violation: &Violation) -> Option<String> {
    // An enumerated type's admissible values are stated in the order the table they are
    // held in is walked rather than in the order the schema presented them, over the order
    // the service's own set is built in, so the violation is re-ordered before its
    // requirement is worded (`enum_value_sets`). Only the values move: the member path, the
    // subject and the requirement's wording are built below either way, and every other
    // violation class comes back untouched.
    let violation = &enum_value_sets::as_this_service_states(violation);
    let requirement = constraint_requirement(&violation.kind)?;
    // A value submitted as an ELEMENT of a list of constrained strings has no member name
    // of its own, so it is reported against the LIST it was submitted in, and with that
    // element shape's whole constraint SET rather than the one clause that failed.
    if let Some(member) = tag_key_list_member(&violation.path) {
        return Some(element_clause(
            member,
            &tag_key_constraints(violation.value.as_deref()),
        ));
    }
    // Every clause names the member ONLY, whichever constraint was broken: the values this
    // service constrains include record payloads (`Data`, up to 1,024,000 bytes) and tag
    // values, and none of them belongs in a 400 body. An ABSENT member has no submitted
    // value to name either, so no value token stands between `Value` and `at` for one — the
    // clause states the member that was expected and the requirement it broke, and nothing
    // of what the request did or did not carry there.
    Some(format!(
        "Value at '{}' failed to satisfy constraint: {requirement}",
        violation.path
    ))
}

/// The requirement one violated constraint states, with no subject and no member path —
/// the half of a clause that describes the CONSTRAINT.
///
/// `None` for a violation class this service has no wording for, which lets
/// [`constraint_envelope`] decline the whole refusal and keep the framework's wording
/// rather than invent a sentence for it ([`ViolationKind`] is `#[non_exhaustive]`, so a
/// class can be added upstream).
fn constraint_requirement(kind: &ViolationKind) -> Option<String> {
    Some(match kind {
        ViolationKind::MissingRequiredMember => "Member must not be null".to_string(),
        ViolationKind::MinLength(min) => {
            format!("Member must have length greater than or equal to {min}")
        }
        ViolationKind::MaxLength(max) => {
            format!("Member must have length less than or equal to {max}")
        }
        ViolationKind::MinValue(min) => {
            format!("Member must have value greater than or equal to {min}")
        }
        ViolationKind::MaxValue(max) => {
            format!("Member must have value less than or equal to {max}")
        }
        ViolationKind::Pattern(pattern) => pattern_requirement(&reported_pattern(pattern)),
        ViolationKind::EnumValue(allowed) => {
            format!("Member must satisfy enum value set: [{}]", allowed.join(", "))
        }
        ViolationKind::UniqueItems => "Member must have unique values".to_string(),
        _ => return None,
    })
}

/// The requirement clause one `@pattern` states, over the expression a refusal QUOTES for
/// it — which is not quite the expression the model spells ([`reported_pattern`]) and not
/// quite the one an element constraint set quotes ([`element_constraints`]). One sentence
/// for the whole family, so the expression is the only part that differs between them.
fn pattern_requirement(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// Every requirement of an element constraint SET, worded as the clause about a named member
/// of the same shape is — except for the expression a `@pattern` clause quotes, which carries
/// exactly the LOOK-AROUND clauses the offending element broke.
///
/// A set states what the list ADMITS rather than the one clause an element failed, so every
/// requirement of the element shape is listed whichever of them the value missed; the
/// expression the `@pattern` requirement quotes, on the other hand, is the one the offending
/// value was read by. A look-around is a clause about one part of the value — the namespace a
/// key may not open with, the blankness a value may not be — so a value that satisfied it was
/// refused by the expression's own character description and is stated by that description
/// alone, while a value that BROKE the look-around's clause is stated by the expression the
/// look-around is part of, the form the model spells ([`reported_pattern`]). That is what
/// `states_look_around` carries, decided by the caller from the offending value. The clause
/// about a NAMED member quotes the modelled expression either way, because there the
/// expression describes the single value that was rejected. Which values are REFUSED is not
/// decided here at all: the set is wording, and every clause of the expression is enforced.
fn element_constraints(kinds: &[ViolationKind], states_look_around: bool) -> Vec<String> {
    kinds
        .iter()
        .filter_map(|kind| match kind {
            ViolationKind::Pattern(pattern) => {
                let reported = reported_pattern(pattern);
                Some(pattern_requirement(&if states_look_around {
                    reported
                } else {
                    without_look_around(&reported)
                }))
            }
            kind => constraint_requirement(kind),
        })
        .collect()
}

/// `expression` with every look-around group it carries removed, and nothing else changed —
/// the rest of the expression is quoted exactly as it stands, anchors included.
///
/// A `(` that is escaped or inside a character class opens no group, and a group that is
/// never closed is left alone: an expression this function cannot read is quoted as it
/// stands rather than half-rewritten.
fn without_look_around(expression: &str) -> String {
    let mut kept = String::with_capacity(expression.len());
    let mut rest = expression;
    while let Some(start) = look_around_opener(rest) {
        let Some(end) = group_end(&rest[start..]) else {
            break;
        };
        kept.push_str(&rest[..start]);
        rest = &rest[start + end..];
    }
    kept.push_str(rest);
    kept
}

/// Where `expression`'s first look-around group opens — `(?=`, `(?!`, `(?<=` or `(?<!` —
/// skipping a `(` that is escaped or inside a character class.
fn look_around_opener(expression: &str) -> Option<usize> {
    scan(expression, |index, character, in_class| {
        (character == '(' && !in_class && opens_look_around(&expression[index..])).then_some(index)
    })
}

/// Whether `expression` opens with a look-around group.
fn opens_look_around(expression: &str) -> bool {
    ["(?=", "(?!", "(?<=", "(?<!"]
        .iter()
        .any(|opener| expression.starts_with(opener))
}

/// How far past the `(` that opens `expression` its matching `)` sits, or `None` when the
/// group is never closed. Nested groups are counted, and a `)` that is escaped or inside a
/// character class closes nothing.
fn group_end(expression: &str) -> Option<usize> {
    let mut depth = 0usize;
    scan(expression, |index, character, in_class| {
        if in_class {
            return None;
        }
        match character {
            '(' => {
                depth += 1;
                None
            }
            ')' => {
                depth = depth.saturating_sub(1);
                (depth == 0).then_some(index + character.len_utf8())
            }
            _ => None,
        }
    })
}

/// Walk `expression` as a regular expression is read — honouring escapes and character
/// classes — and answer the first thing `found` reports for a character outside an escape.
fn scan<T>(expression: &str, mut found: impl FnMut(usize, char, bool) -> Option<T>) -> Option<T> {
    let mut in_class = false;
    let mut escaped = false;
    for (index, character) in expression.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match character {
            '\\' => {
                escaped = true;
                continue;
            }
            '[' if !in_class => in_class = true,
            ']' if in_class => in_class = false,
            _ => {}
        }
        if let Some(answer) = found(index, character, in_class) {
            return Some(answer);
        }
    }
    None
}

/// The clause for a value submitted as an element of a list of constrained strings: the
/// LIST member it was submitted in, and every constraint that list's elements carry, in
/// the order a refusal lists them.
///
/// The element shape is what is constrained and the element has no member name, so there
/// is no path below the list to report one constraint at — the whole set is what describes
/// the element the list admits.
fn element_clause(member: &str, constraints: &[String]) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: Member must satisfy constraint: \
         [{}]",
        constraints.join(", ")
    )
}

/// A `@pattern` expression as a constraint message REPORTS it, which is not quite the
/// expression the model spells.
///
/// A reported expression describes a WHOLE value — the clause says what a member must
/// satisfy, not what it must contain somewhere — so the model's anchoring is normalised
/// away and whatever the model left unanchored is spelled out instead:
///
/// * anchored at BOTH ends, the anchors are dropped, so `^[a-zA-Z0-9_.-]+$` is reported as
///   `[a-zA-Z0-9_.-]+`;
/// * anchored at ONE end, the other end admits any run of characters, and the reported
///   expression spells that run out rather than dropping the anchor and describing a
///   narrower language than the constraint enforces: `^https://` is reported as
///   `https://.*`;
/// * anchored at NEITHER end the constraint is satisfied by an occurrence anywhere in the
///   value, which is what the expression already says, so it is reported as spelled;
/// * a TOP-LEVEL alternation cannot lose its anchoring branch by branch without changing
///   the language it accepts, so for one anchored at both ends the anchoring is restated
///   once around the whole group: `^$|\.[0-9a-z]+$` is reported as `^(|\.[0-9a-z]+)$`;
/// * an expression carrying a LOOK-AROUND keeps the anchoring the model spells — the
///   look-around is positioned by the anchor it sits behind, so an expression without it
///   admits values the constraint refuses — except an end anchor standing behind an
///   unbounded run of ANY character, which that run already reaches on its own:
///   `^(?!\s*$).+$` is reported as `^(?!\s*$).+`, and `^(?!aws:)[\p{L}]*$` as the model
///   spells it, look-ahead included.
///
/// Every form describes exactly the values the constraint admits. A clause about an
/// ELEMENT of a list states the element shape's whole constraint SET rather than the one
/// clause that failed, and quotes the expression this function reports LESS the clauses a
/// look-around the offending value SATISFIED states ([`element_constraints`]).
fn reported_pattern(pattern: &str) -> String {
    let anchored_start = pattern.starts_with('^');
    let anchored_end = without_end_anchor(pattern).is_some();
    if carries_look_around(pattern) {
        return match without_end_anchor(pattern) {
            Some(body) if ends_with_any_character_run(body) => body.to_string(),
            _ => pattern.to_string(),
        };
    }
    let body = unanchored(pattern);
    let branches = top_level_alternatives(body);
    match branches.as_slice() {
        [] | [_] => match (anchored_start, anchored_end) {
            // One end anchored: the value continues past the expression, so the run the
            // constraint leaves free is stated rather than left implied.
            (true, false) => format!("{body}{ANY_CHARACTER_RUN}"),
            (false, true) => format!("{ANY_CHARACTER_RUN}{body}"),
            _ => body.to_string(),
        },
        // Anchored at one end only, or not at all: there is no total match to normalise,
        // and grouping it would state a narrower language than the constraint enforces.
        _ if !(anchored_start && anchored_end) => pattern.to_string(),
        branches => format!(
            "^({})$",
            branches
                .iter()
                .map(|branch| unanchored(branch))
                .collect::<Vec<&str>>()
                .join("|")
        ),
    }
}

/// The expression for a run of any characters, which is what an end a model left
/// unanchored admits.
const ANY_CHARACTER_RUN: &str = ".*";

/// Whether `expression` ends in an UNBOUNDED run of any character (`.*` or `.+`). Such a
/// run reaches a value's last character by itself, so an end anchor behind one states
/// nothing the expression does not state already.
fn ends_with_any_character_run(expression: &str) -> bool {
    let Some(atom) = ['*', '+']
        .iter()
        .find_map(|quantifier| expression.strip_suffix(*quantifier))
    else {
        return false;
    };
    atom.ends_with('.') && !tail_is_escaped(atom)
}

/// Whether the last character of `expression` is escaped by a backslash — an escaped dot
/// is a literal dot and not the any-character class.
fn tail_is_escaped(expression: &str) -> bool {
    let Some(last) = expression.chars().next_back() else {
        return false;
    };
    let head = &expression[..expression.len() - last.len_utf8()];
    (head.len() - head.trim_end_matches('\\').len()) % 2 == 1
}

/// A `@pattern` expression without the anchors a model may spell it with.
fn unanchored(pattern: &str) -> &str {
    let body = pattern.strip_prefix('^').unwrap_or(pattern);
    without_end_anchor(body).unwrap_or(body)
}

/// `pattern` without its end anchor, or `None` when it has none. A `$` escaped by a
/// backslash is a literal dollar sign inside the expression, not the end anchor, so it
/// stays.
fn without_end_anchor(pattern: &str) -> Option<&str> {
    let trimmed = pattern.strip_suffix('$')?;
    let backslashes = trimmed.len() - trimmed.trim_end_matches('\\').len();
    (backslashes % 2 == 0).then_some(trimmed)
}

/// Whether `expression` carries a look-around group — `(?=`, `(?!`, `(?<=` or `(?<!`. A
/// `(` that is escaped or inside a character class is a literal parenthesis and opens no
/// group.
fn carries_look_around(expression: &str) -> bool {
    look_around_opener(expression).is_some()
}

/// The branches of `expression`'s top-level alternation — the `|`s that are not inside a
/// group, a character class or an escape. A single-branch answer means the expression is
/// not an alternation at all.
fn top_level_alternatives(expression: &str) -> Vec<&str> {
    let mut branches = Vec::new();
    let mut start = 0;
    let mut depth = 0usize;
    let mut in_class = false;
    let mut escaped = false;
    for (index, character) in expression.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match character {
            '\\' => escaped = true,
            '[' if !in_class => in_class = true,
            ']' if in_class => in_class = false,
            '(' if !in_class => depth += 1,
            ')' if !in_class => depth = depth.saturating_sub(1),
            '|' if !in_class && depth == 0 => {
                branches.push(&expression[start..index]);
                start = index + character.len_utf8();
            }
            _ => {}
        }
    }
    branches.push(&expression[start..]);
    branches
}

/// The message a refusal states: the AWS envelope (`N validation error(s) detected: `)
/// over one clause per violation, in the order this service states them
/// ([`clause_order`]) rather than in the order the validating walk collected them.
///
/// `None` declines the whole refusal — see [`constraint_clause`].
fn constraint_envelope(violations: &[Violation]) -> Option<String> {
    let clauses: Vec<String> = clause_order::as_this_service_states_them(violations)
        .into_iter()
        .map(constraint_clause)
        .collect::<Option<Vec<String>>>()?;
    violation_envelope(&clauses)
}

/// The AWS envelope over the clauses of one refusal, counting them the way the envelope
/// states them. `None` when there is no clause at all: nothing was violated, so there is
/// no refusal to word.
fn violation_envelope(clauses: &[String]) -> Option<String> {
    match clauses.len() {
        0 => None,
        1 => Some(format!("1 validation error detected: {}", clauses[0])),
        count => Some(format!(
            "{count} validation errors detected: {}",
            clauses.join("; ")
        )),
    }
}

/// ONE refusal over every constraint of a request a HANDLER judges itself, or `Ok(())`
/// when it broke none of them.
///
/// A refusal states a clause per constraint the request broke, so the constraints below —
/// the modelled expressions the request boundary's engine cannot decide, which the handlers
/// therefore judge ([`bucket_arn_violations`] and friends) — are collected and reported
/// TOGETHER: a request that breaks several of them at once is answered the one report the
/// boundary would have stated for them, counted and ordered like any other
/// ([`constraint_envelope`]), instead of the first check's report hiding every violation
/// behind it.
pub(crate) fn check_constraints(violations: &[Violation]) -> Result<(), String> {
    match constraint_envelope(violations) {
        Some(message) => Err(message),
        None => Ok(()),
    }
}

/// The violation the request boundary would have reported for every value of `values` that
/// `admits` does not admit, each at the dotted path it was submitted at, stating `pattern`
/// as the expression the value had to satisfy.
///
/// The whole modelled expression is ONE constraint on the value, so a value that breaks any
/// clause of it is reported against the expression the model spells — which is what a
/// refusal quotes back ([`reported_pattern`]).
fn unadmitted_values<'a, I>(
    values: I,
    pattern: &str,
    admits: impl Fn(&str) -> bool,
) -> Vec<Violation>
where
    I: IntoIterator<Item = (String, &'a str)>,
{
    values
        .into_iter()
        .filter(|(_, value)| !admits(value))
        .map(|(path, _)| Violation {
            path,
            kind: ViolationKind::Pattern(pattern.to_string()),
            // The rejected value is the value, and this service states no value in a
            // constraint refusal at all — see `constraint_clause`.
            value: None,
            sensitive: false,
        })
        .collect()
}

// ---------------------------------------------------------------------------------
// The modelled constraints the request boundary cannot enforce
//
// A `@pattern` admits a value only when the WHOLE value matches the expression, and in that
// match a dot reaches no line terminator. The boundary's constraint walk decides one
// otherwise, in two ways, and a value it admits for either reason reaches a handler
// UNCHECKED:
//
// * it compiles the expression with the linear-time `regex` crate and reads one that engine
//   cannot compile as satisfied. Three of this model's expressions are such: two written
//   with a LOOK-AHEAD (which a linear-time engine has no form for) and one whose BOUNDED
//   repetition over a character class the engine declines to expand.
// * it decides the compiled expression by SEARCH rather than by whole-value match, so an
//   expression left unanchored is satisfied by a value that matches it anywhere. The
//   unanchored run of any character every custom Amazon S3 object-key prefix is constrained
//   by is such: searched for, it is satisfied by every value, including one carrying a line
//   terminator no dot reaches.
//
// A handler judges such a value itself, by the clause the engine cannot decide and the same
// walk for the rest of the expression, and words the refusal with the renderer above so it
// is the sentence the boundary would have stated for the same violation.
// ---------------------------------------------------------------------------------

/// The `@pattern` of `TagKey`, the shape every member that takes a tag key targets
/// (`smithy_query(query="shape", shape="TagKey")`): the characters a key may be written
/// with, and the reserved prefix a key may not begin with. Held as the model spells it,
/// because that expression is what a refusal reports.
const TAG_KEY_PATTERN: &str = r"^(?!aws:)[\p{L}\p{Z}\p{N}_.:\/=+\-@%]*$";

/// The prefix [`TAG_KEY_PATTERN`]'s look-ahead excludes, which Amazon Web Services keeps
/// for the tags it sets itself. A look-ahead this simple is a prefix test, so the
/// expression is decided WITHOUT a backtracking engine: this clause here, and the rest of
/// it by the walk below.
const RESERVED_TAG_KEY_PREFIX: &str = "aws:";

/// [`TAG_KEY_PATTERN`] without that clause: the characters a tag key may be written with.
const TAG_KEY_CHARACTERS: &str = r"^[\p{L}\p{Z}\p{N}_.:\/=+\-@%]*$";

/// This service's model namespace, for the shadow member schema below. It is only ever a
/// shape id's namespace; nothing reads it off the wire.
const NAMESPACE: &str = "com.amazonaws.firehose";

/// [`TAG_KEY_CHARACTERS`] hung on a member schema, so the decision below is the
/// framework's own constraint walk and the Unicode general categories the expression names
/// mean there exactly what they mean at the request boundary.
///
/// The shadow member is the shape this tree already uses for a `@pattern` a handler has to
/// apply itself (`service-com-amazonaws-amp-amazonprometheusservice/src/state.rs`, for a
/// tag key of its own): the alternative readings each cost fidelity the walk does not —
/// `char` predicates admit a combining mark `\p{L}` refuses, and a second, look-around
/// pattern engine would decide an untrusted value by backtracking where the boundary
/// decides it in linear time.
static TAG_KEY_TRAITS: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut traits = TraitMap::new();
    traits.insert(Box::new(PatternTrait::new(TAG_KEY_CHARACTERS)));
    traits
});

/// The member schema carrying [`TAG_KEY_TRAITS`]. Its name never reaches a message: a
/// refusal names the member the key was SUBMITTED at, which the checks below are given.
static M_TAG_KEY: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.firehose#CheckedMember$tagKey",
        NAMESPACE,
        "tagKey",
    ),
    ShapeType::String,
    "tagKey",
    0,
)
.with_traits(&TAG_KEY_TRAITS);

/// The root of the shadow input the walk is driven over. Its member list is empty on
/// purpose: the walk visits what [`CheckedString`] WRITES, and a root struct schema carries
/// no member name, so it contributes no path segment. The shape id is deliberately one the
/// model does not declare, so it cannot collide with a modelled shape.
static CHECKED_MEMBER_SCHEMA: Schema = Schema::new_struct(
    ShapeId::from_static(
        "com.amazonaws.firehose#CheckedMember",
        NAMESPACE,
        "CheckedMember",
    ),
    ShapeType::Structure,
    &[],
);

/// One string written for the validating walk the way the codec writes a string member,
/// against the member schema whose re-declared constraint the walk is to apply.
struct CheckedString<'a> {
    member: &'static Schema,
    value: &'a str,
}

impl SerializableStruct for CheckedString<'_> {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(self.member, self.value)
    }
}

/// Whether [`TAG_KEY_PATTERN`] admits `key`: it does not begin with the reserved prefix the
/// look-ahead excludes, and its characters are the ones the rest of the expression lists.
fn admits_tag_key(key: &str) -> bool {
    !begins_with_reserved_prefix(key) && admits_tag_key_characters(key)
}

/// Whether the character clause of [`TAG_KEY_PATTERN`] admits `key` — the half of the
/// expression that says what a key may be WRITTEN with, judged by the framework's own walk
/// over [`TAG_KEY_CHARACTERS`].
fn admits_tag_key_characters(key: &str) -> bool {
    validate(
        &CheckedString {
            member: &M_TAG_KEY,
            value: key,
        },
        &CHECKED_MEMBER_SCHEMA,
    )
    .is_empty()
}

/// Whether `key` begins with [`RESERVED_TAG_KEY_PREFIX`] — the clause
/// [`TAG_KEY_PATTERN`]'s look-ahead states, which is what keeps the prefix Amazon Web
/// Services reserves for the tags it sets itself out of every member that takes a tag key.
fn begins_with_reserved_prefix(key: &str) -> bool {
    key.starts_with(RESERVED_TAG_KEY_PREFIX)
}

/// Refuse every tag key of a request that [`TAG_KEY_PATTERN`] does not admit, each named
/// at the dotted path it was submitted at; `Ok(())` when they all satisfy it.
///
/// The whole modelled expression is ONE constraint on the value: a key written with a
/// character the class leaves out and a key beginning with the prefix the look-ahead
/// excludes break the same `@pattern`, so both are the request-shape fault the boundary
/// would have stated had its engine been able to compile that look-ahead — whatever the
/// request then meant to do with the key.
///
/// One refusal states every violating key, the way the boundary walk accumulates
/// violations rather than reporting only the first, and the clause quotes the whole
/// modelled expression whichever of its clauses the key failed — it is that one constraint
/// the key did not satisfy. The key's `@length` bounds and the `TagValue` pattern are
/// separate traits the boundary enforces itself, so they are not re-checked here.
pub(crate) fn check_tag_keys<'a, I>(keys: I) -> Result<(), String>
where
    I: IntoIterator<Item = (String, &'a str)>,
{
    check_constraints(&tag_key_violations(keys))
}

/// The violations [`check_tag_keys`] reports, for a handler that judges several of these
/// constraints at once and states them in ONE report ([`check_constraints`]).
pub(crate) fn tag_key_violations<'a, I>(keys: I) -> Vec<Violation>
where
    I: IntoIterator<Item = (String, &'a str)>,
{
    unadmitted_values(keys, TAG_KEY_PATTERN, admits_tag_key)
}

/// Refuse every tag key a request carries that the CHARACTER clause of
/// [`TAG_KEY_PATTERN`] does not admit — the half of the expression that says what a key may
/// be WRITTEN with — leaving the reserved namespace its look-ahead excludes to
/// [`names_reserved_tag_key`].
///
/// This is what a request judges its keys by where that namespace is the SERVICE's own tag
/// policy rather than the request's shape: the characters stay the request-shape fault the
/// boundary would have stated, and the namespace is answered by the operation's own
/// modelled error with [`RESERVED_TAG_KEYS_MESSAGE`].
pub(crate) fn check_tag_key_characters<'a, I>(keys: I) -> Result<(), String>
where
    I: IntoIterator<Item = (String, &'a str)>,
{
    check_constraints(&tag_key_character_violations(keys))
}

/// The violations [`check_tag_key_characters`] reports, for a handler that judges several
/// of these constraints at once and states them in ONE report ([`check_constraints`]).
pub(crate) fn tag_key_character_violations<'a, I>(keys: I) -> Vec<Violation>
where
    I: IntoIterator<Item = (String, &'a str)>,
{
    // The clause names the WHOLE modelled expression either way: the namespace its
    // look-ahead excludes is answered by the operation's own modelled error here, and a key
    // written with a character the class leaves out still broke that one `@pattern`.
    unadmitted_values(keys, TAG_KEY_PATTERN, admits_tag_key_characters)
}

/// How a request asking for a tag key in the namespace Amazon Web Services keeps for the
/// tags it sets itself is refused where that namespace is the service's own TAG POLICY: the
/// sentence names the reserved namespace and nothing of the request, so neither the
/// offending keys nor the resource they were submitted for is quoted back — one request may
/// carry several such keys and the refusal is one sentence either way.
pub(crate) const RESERVED_TAG_KEYS_MESSAGE: &str =
    "Some tag keys in the request started with 'aws:'. System tags cannot be modified.";

/// Whether any of `keys` opens with the namespace [`RESERVED_TAG_KEY_PREFIX`] names — what
/// a request carrying a tag set of its own asks before it writes anything.
pub(crate) fn names_reserved_tag_key<'a>(keys: impl IntoIterator<Item = &'a str>) -> bool {
    keys.into_iter().any(begins_with_reserved_prefix)
}

/// The characters a tag key a request asks Firehose to REMOVE a tag at may be written with.
///
/// Firehose judges those keys by a class of its OWN, beyond the modelled `TagKey` pattern:
/// the one its refusal enumerates ([`illegal_untag_tag_key_message`]) — Unicode letters,
/// white-space and `_ , / = + - @` — together with the digits and the other Unicode
/// separators a key may be written with. It admits the comma the modelled class leaves out
/// and leaves out the `.`, `:` and `%` that class lists, so a key inside the REQUEST's shape
/// can still be one this service refuses to remove a tag at. Recorded behaviour, held as the
/// class the refusal states.
const UNTAG_TAG_KEY_CHARACTERS: &str = r"^[\p{L}\p{Z}\p{N}_,\/=+\-@]*$";

/// [`UNTAG_TAG_KEY_CHARACTERS`] hung on a member schema, for the same reason
/// [`TAG_KEY_TRAITS`] is: the decision is the framework's own constraint walk, so the
/// Unicode general categories the expression names mean there what they mean at the request
/// boundary.
static UNTAG_TAG_KEY_TRAITS: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut traits = TraitMap::new();
    traits.insert(Box::new(PatternTrait::new(UNTAG_TAG_KEY_CHARACTERS)));
    traits
});

/// The member schema carrying [`UNTAG_TAG_KEY_TRAITS`]; its name never reaches a message —
/// see [`M_TAG_KEY`].
static M_UNTAG_TAG_KEY: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.firehose#CheckedMember$untagTagKey",
        NAMESPACE,
        "untagTagKey",
    ),
    ShapeType::String,
    "untagTagKey",
    0,
)
.with_traits(&UNTAG_TAG_KEY_TRAITS);

/// Whether [`UNTAG_TAG_KEY_CHARACTERS`] admits `key`.
fn admits_untag_tag_key_characters(key: &str) -> bool {
    validate(
        &CheckedString {
            member: &M_UNTAG_TAG_KEY,
            value: key,
        },
        &CHECKED_MEMBER_SCHEMA,
    )
    .is_empty()
}

/// Whether any of `keys` is written with a character Firehose does not remove a tag at —
/// what an `UntagDeliveryStream` asks before it removes anything.
pub(crate) fn names_illegal_untag_tag_key<'a>(keys: impl IntoIterator<Item = &'a str>) -> bool {
    keys.into_iter()
        .any(|key| !admits_untag_tag_key_characters(key))
}

/// How a request asking to remove a tag at a key written with a character Firehose does not
/// admit there is refused: the sentence names the stream the keys were submitted for and the
/// account it belongs to, and then states the characters a key may be written with — never
/// the offending keys, one request may carry several.
pub fn illegal_untag_tag_key_message(stream_arn: &str) -> String {
    format!(
        "Failed to untag hose {stream_arn} under account {} because some tags contained \
         illegal characters. The allowed characters are Unicode letters, white-spaces, \
         '_',',','/','=','+','-','@'.",
        ::engine::emulator_account_id()
    )
}

/// Refuse a LIST of tag keys under the constraint [`check_tag_keys`] applies to a named
/// one.
///
/// An element has no member name of its own, so the refusal names the list ONCE however
/// many of its elements violate the pattern, and states the whole constraint set the
/// list's elements carry — see [`element_clause`]. The keys that violated it are what the
/// set's `@pattern` clause is quoted for ([`tag_key_constraints`]).
pub(crate) fn check_tag_key_list(keys: &[String]) -> Result<(), String> {
    let offending: Vec<&str> = keys
        .iter()
        .map(String::as_str)
        .filter(|key| !admits_tag_key(key))
        .collect();
    if offending.is_empty() {
        return Ok(());
    }
    let clauses = vec![element_clause(
        &tag_keys_member(),
        &tag_key_constraints(offending),
    )];
    match violation_envelope(&clauses) {
        Some(message) => Err(message),
        None => Ok(()),
    }
}

/// Every constraint the elements of a list of tag keys carry, in the order a refusal
/// lists them: `TagKey`'s `@length(1..128)` and its `@pattern`
/// (`smithy_query(query="shape", shape="TagKey")`). Each clause is worded as an element
/// constraint set words it ([`element_constraints`]), so the expression the set quotes is
/// decided by `offending` — the keys the refusal is about: one of them opening with the
/// namespace the expression's look-ahead excludes is a violation of that look-ahead's own
/// clause, and is stated by the modelled expression in full; keys that satisfied it broke the
/// character description alone and are stated by that description.
fn tag_key_constraints<'a>(offending: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    element_constraints(
        &[
            ViolationKind::MaxLength(TAG_KEY_MAX_LENGTH),
            ViolationKind::MinLength(TAG_KEY_MIN_LENGTH),
            ViolationKind::Pattern(TAG_KEY_PATTERN.to_string()),
        ],
        names_reserved_tag_key(offending),
    )
}

/// `TagKey`'s modelled `@length` bounds (`smithy_query(query="shape", shape="TagKey")`),
/// which the request boundary enforces and a refusal about an element of a list of tag
/// keys states alongside the pattern.
const TAG_KEY_MIN_LENGTH: i64 = 1;
const TAG_KEY_MAX_LENGTH: i64 = 128;

/// The member a list of tag keys is submitted at, in the casing a dotted path spells it
/// with. `UntagDeliveryStream`'s `TagKeys` is the one list of tag keys this service takes
/// (`smithy_query(query="operation", operation="UntagDeliveryStream")`).
fn tag_keys_member() -> String {
    ::aws_smithy_schema_server::constraints::path::member("TagKeys")
}

/// The list member `path` names an ELEMENT of, when it names an element of a list of tag
/// keys; `None` for every other path.
///
/// A list element's path is the list member, the element's 1-based position and the step
/// into it, and nothing below that — which is exactly what says the constrained value has
/// no member name of its own.
fn tag_key_list_member(path: &str) -> Option<&str> {
    let (head, step) = path.rsplit_once('.')?;
    let (member, position) = head.rsplit_once('.')?;
    let element = ::aws_smithy_schema_server::constraints::path::element(1);
    let (_, collection_step) = element.split_once('.')?;
    (step == collection_step
        && !position.is_empty()
        && position.chars().all(|digit| digit.is_ascii_digit())
        && member == tag_keys_member())
    .then_some(member)
}

/// The `@pattern` of `BucketARN`, the shape every member that takes an Amazon S3
/// destination bucket targets (`smithy_query(query="shape", shape="BucketARN")`). Held as
/// the model spells it, because that expression is what a refusal reports.
///
/// It says a destination bucket is named by an Amazon S3 bucket ARN and by nothing else:
/// an S3 bucket ARN carries neither Region nor account (`arn:<partition>:s3:::<name>`), so
/// a value that is not an ARN, or an ARN of another service, satisfies it nowhere.
const BUCKET_ARN_PATTERN: &str = r"^arn:.*:s3:::[\w\.\-]{1,255}$";

/// [`BUCKET_ARN_PATTERN`] with its one bounded repetition written as an UNBOUNDED one, so
/// the boundary's own engine can compile it, plus [`MAX_BUCKET_ARN_NAME_CHARS`] applied to
/// that run separately. The two together admit exactly the values the model's expression
/// does — the run's character class excludes `:`, so the run a match consumes can only be
/// the one after the last `:s3:::`.
const BUCKET_ARN_FORM: &str = r"^arn:.*:s3:::[\w\.\-]+$";

/// The upper bound [`BUCKET_ARN_PATTERN`]'s repetition states on the bucket-name run.
const MAX_BUCKET_ARN_NAME_CHARS: usize = 255;

/// [`BUCKET_ARN_FORM`] hung on a member schema, for the same reason [`TAG_KEY_TRAITS`] is:
/// the decision is then the framework's own constraint walk rather than a second reading
/// of the expression.
static BUCKET_ARN_TRAITS: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut traits = TraitMap::new();
    traits.insert(Box::new(PatternTrait::new(BUCKET_ARN_FORM)));
    traits
});

/// The member schema carrying [`BUCKET_ARN_TRAITS`]. Its name never reaches a message —
/// see [`M_TAG_KEY`].
static M_BUCKET_ARN: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.firehose#CheckedMember$bucketARN",
        NAMESPACE,
        "bucketARN",
    ),
    ShapeType::String,
    "bucketARN",
    0,
)
.with_traits(&BUCKET_ARN_TRAITS);

/// Whether [`BUCKET_ARN_PATTERN`] admits `bucket_arn`: it has the form of an Amazon S3
/// bucket ARN and the bucket name it carries is within the bound that expression states.
///
/// The name is read by [`crate::state::delivery::bucket_name`], the one reading of a
/// `BucketARN`'s resource part in this crate. Both tests have to hold, so reading the name
/// as the part after the last colon is exact here: the form above admits no colon in the
/// run it bounds.
fn admits_bucket_arn(bucket_arn: &str) -> bool {
    let Some(name) = crate::state::delivery::bucket_name(bucket_arn) else {
        return false;
    };
    name.chars().count() <= MAX_BUCKET_ARN_NAME_CHARS
        && validate(
            &CheckedString {
                member: &M_BUCKET_ARN,
                value: bucket_arn,
            },
            &CHECKED_MEMBER_SCHEMA,
        )
        .is_empty()
}

/// Every destination bucket ARN of a request that [`BUCKET_ARN_PATTERN`] does not admit, as
/// the violation the boundary would have reported for it, each named at the dotted path it
/// was submitted at.
///
/// One refusal states every violating value, the way the boundary walk accumulates
/// violations rather than reporting only the first, and in the words that walk would have
/// used — this is a modelled constraint the request boundary could not apply, not a rule
/// of this service's own. The handler states them, with every other constraint it judges
/// itself, through [`check_constraints`].
pub(crate) fn bucket_arn_violations<'a, I>(bucket_arns: I) -> Vec<Violation>
where
    I: IntoIterator<Item = (String, &'a str)>,
{
    unadmitted_values(bucket_arns, BUCKET_ARN_PATTERN, admits_bucket_arn)
}

/// The `@pattern` of the shapes every custom Amazon S3 object-key prefix targets — `Prefix`
/// and `ErrorOutputPrefix` (`smithy_query(query="shape", shape="Prefix,ErrorOutputPrefix")`).
/// Held as the model spells it, because that expression is what a refusal reports.
///
/// It is an unanchored run of any character, which is the form the boundary's walk decides by
/// SEARCH and therefore reads as satisfied by every value.
const PREFIX_PATTERN: &str = ANY_CHARACTER_RUN;

/// Whether [`PREFIX_PATTERN`] admits `prefix`: the WHOLE value is a run of any character,
/// which is a run no line terminator belongs to.
///
/// A dot stands for any character of ONE line, so a value carrying a line terminator is not a
/// run of them however long the run is — the expression is a whole-value match, and no part
/// of this one reaches past the first terminator. The test needs no pattern engine at all:
/// the expression constrains nothing else about the value.
fn admits_prefix(prefix: &str) -> bool {
    !prefix.chars().any(is_line_terminator)
}

/// Whether `character` ends a line, and so is a character no dot of an expression reaches:
/// the line feed, the carriage return, the next-line control and the Unicode line and
/// paragraph separators.
fn is_line_terminator(character: char) -> bool {
    matches!(
        character,
        '\n' | '\r' | '\u{0085}' | '\u{2028}' | '\u{2029}'
    )
}

/// Every custom Amazon S3 object-key prefix of a request that [`PREFIX_PATTERN`] does not
/// admit, as the violation the boundary would have reported for it, each named at the dotted
/// path it was submitted at.
///
/// Beside [`bucket_arn_violations`] for the same reason and in the same shape: these are
/// modelled constraints the request boundary could not apply, not rules of this service's
/// own, so one refusal states every violating value in the words that walk would have used.
/// The handler states them, with every other constraint it judges itself, through
/// [`check_constraints`] — and before any rule of the SERVICE's own is read, exactly as the
/// boundary would have.
pub(crate) fn prefix_violations<'a, I>(prefixes: I) -> Vec<Violation>
where
    I: IntoIterator<Item = (String, &'a str)>,
{
    unadmitted_values(prefixes, PREFIX_PATTERN, admits_prefix)
}

/// The `@pattern` of the shapes that admit any value EXCEPT a blank one — `HttpEndpointName`
/// and `HttpEndpointAttributeName` (`smithy_query(query="shape",
/// shape="HttpEndpointName,HttpEndpointAttributeName")`). Held as the model spells it,
/// because that expression is what a refusal reports.
///
/// Its look-ahead says the value is not whitespace to its very end, which is the clause the
/// boundary's engine has no form for; the rest says the value is one or more characters of a
/// single line.
const NON_BLANK_PATTERN: &str = r"^(?!\s*$).+$";

/// [`NON_BLANK_PATTERN`] without that clause: one or more characters, none of them a line
/// break.
const NON_BLANK_CHARACTERS: &str = "^.+$";

/// [`NON_BLANK_CHARACTERS`] hung on a member schema, for the same reason
/// [`TAG_KEY_TRAITS`] is: the decision is then the framework's own constraint walk rather
/// than a second reading of the expression.
static NON_BLANK_TRAITS: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut traits = TraitMap::new();
    traits.insert(Box::new(PatternTrait::new(NON_BLANK_CHARACTERS)));
    traits
});

/// The member schema carrying [`NON_BLANK_TRAITS`]. Its name never reaches a message — see
/// [`M_TAG_KEY`].
static M_NON_BLANK: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.firehose#CheckedMember$nonBlank",
        NAMESPACE,
        "nonBlank",
    ),
    ShapeType::String,
    "nonBlank",
    0,
)
.with_traits(&NON_BLANK_TRAITS);

/// Whether [`NON_BLANK_PATTERN`] admits `value`: it is not whitespace all the way to its
/// end — the clause the look-ahead states, a test over the whole value that needs no
/// backtracking engine — and its characters are what the rest of the expression admits.
fn admits_non_blank(value: &str) -> bool {
    !value.chars().all(char::is_whitespace)
        && validate(
            &CheckedString {
                member: &M_NON_BLANK,
                value,
            },
            &CHECKED_MEMBER_SCHEMA,
        )
        .is_empty()
}

/// Every value of a request that [`NON_BLANK_PATTERN`] does not admit, as the violation the
/// boundary would have reported for it, each named at the dotted path it was submitted at.
///
/// One refusal states every violating member, the way the boundary walk accumulates
/// violations rather than reporting only the first, and in the words that walk would have
/// used — this is a modelled constraint the request boundary could not apply, not a rule of
/// this service's own. Some of these members are `@sensitive` and the clause states the
/// value on none of them either way (see [`constraint_clause`]). The handler states them,
/// with every other constraint it judges itself, through [`check_constraints`].
pub(crate) fn non_blank_violations<'a, I>(values: I) -> Vec<Violation>
where
    I: IntoIterator<Item = (String, &'a str)>,
{
    unadmitted_values(values, NON_BLANK_PATTERN, admits_non_blank)
}

/// Every member of an HTTP endpoint destination that targets a non-blank shape, each at the
/// dotted path it was submitted at: the endpoint's `Name` and the `AttributeName` of every
/// common attribute the request configuration carries
/// (`smithy_query(query="shape", shape="HttpEndpointConfiguration,\
/// HttpEndpointRequestConfiguration,HttpEndpointCommonAttribute")`).
///
/// Shared by the create and the update paths: the two carry the same
/// `HttpEndpointConfiguration` and `HttpEndpointRequestConfiguration` shapes under their
/// own destination member, which is what `destination_member` names.
pub(crate) fn non_blank_http_endpoint_members<'a>(
    destination_member: &str,
    endpoint: Option<&'a crate::ops::types::HttpEndpointConfiguration>,
    request_configuration: Option<&'a crate::ops::types::HttpEndpointRequestConfiguration>,
) -> Vec<(String, &'a str)> {
    use ::aws_smithy_schema_server::constraints::path;

    let mut found: Vec<(String, &str)> = Vec::new();
    if let Some(name) = endpoint.and_then(|endpoint| endpoint.name.as_deref()) {
        found.push((
            path::join(&[
                path::member(destination_member),
                path::member("EndpointConfiguration"),
                path::member("Name"),
            ]),
            name,
        ));
    }
    let attributes = request_configuration
        .and_then(|configuration| configuration.common_attributes.as_deref())
        .unwrap_or_default();
    for (index, attribute) in attributes.iter().enumerate() {
        found.push((
            path::join(&[
                path::member(destination_member),
                path::member("RequestConfiguration"),
                path::member("CommonAttributes"),
                path::element(index + 1),
                path::member("AttributeName"),
            ]),
            attribute.attribute_name.as_str(),
        ));
    }
    found
}

// ---------------------------------------------------------------------------------
// Refusal wording for the rules the HANDLERS enforce
//
// Firehose scopes these sentences to the ACCOUNT whose namespace the stream names live
// in: a stream name is unique per account per Region, so the account is what tells two
// collisions apart, and a lookup that found nothing reports only the account it was
// scoped to — never the name that was probed, which would answer "does this stream
// exist?" for a caller enumerating names. The account is the emulator's canonical one
// (`engine::emulator_account_id`), never a literal.
//
// They live beside the refusal rendering above so every operation words the same
// refusal the same way; a handler calls them rather than spelling a sentence itself.
// ---------------------------------------------------------------------------------

/// A create whose name is already taken: the requested name and the account whose
/// namespace it is taken in.
pub fn already_exists_message(name: &str) -> String {
    format!(
        "Firehose {name} under accountId {} already exists",
        ::engine::emulator_account_id()
    )
}

/// A control-plane read, delete, tag change or destination update that resolved no
/// stream: the account the lookup was scoped to, and not the name it was given.
pub fn not_found_message() -> String {
    format!(
        "Firehose under account {} not found.",
        ::engine::emulator_account_id()
    )
}

/// An ENCRYPTION CHANGE that resolved no stream. The same fact as
/// [`not_found_message`] and the same scoping rule — the account, never the probed name —
/// in the wording the encryption path states it in: the noun is `accountId` and the
/// sentence carries no terminal period.
///
/// Firehose does not word this fact identically across its surface, so each path keeps
/// its own template ([`not_found_message`] for the control-plane reads, delete, tag
/// changes and destination update, [`put_not_found_message`] for the data plane) and
/// none of them stands in for another.
pub fn encryption_not_found_message() -> String {
    format!(
        "Firehose under accountId {} not found",
        ::engine::emulator_account_id()
    )
}

/// Which way an encryption change goes, so the two refusals below are stated for the call
/// that was made rather than for one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncryptionChange {
    /// `StartDeliveryStreamEncryption`.
    Enable,
    /// `StopDeliveryStreamEncryption`.
    Disable,
}

impl EncryptionChange {
    /// The verb the refusal names this change with.
    fn verb(self) -> &'static str {
        match self {
            Self::Enable => "enable",
            Self::Disable => "disable",
        }
    }
}

/// An encryption change the STREAM's own state blocks: the stream and the status it is in,
/// stated for whatever that status is.
pub fn encryption_blocked_by_stream_message(
    change: EncryptionChange,
    name: &str,
    status: &str,
) -> String {
    format!(
        "Cannot {} encryption on firehose: {name} when it is in {status} status",
        change.verb()
    )
}

/// An encryption change the stream's ENCRYPTION state blocks: the stream and the
/// encryption status that blocks it.
pub fn encryption_blocked_by_encryption_message(
    change: EncryptionChange,
    name: &str,
    status: &str,
) -> String {
    format!(
        "Cannot {} encryption on firehose: {name} when encryption is in {status} status",
        change.verb()
    )
}

/// A disable with nothing to disable: the stream, and the state its encryption is ALREADY
/// in, which is the state the call asks for.
///
/// Stated as a fact about the stream rather than as a status this call is waiting on
/// ([`encryption_blocked_by_encryption_message`]), because no change is in flight: the
/// stream simply has no encryption in force to turn off, whichever way it came to have
/// none.
pub fn encryption_already_disabled_message(name: &str) -> String {
    format!("Cannot disable encryption on firehose: {name} when encryption is already disabled")
}

/// An update the stream's current state blocks: the stream and the status it is in.
pub fn update_blocked_message(name: &str, status: &str) -> String {
    format!("Cannot update firehose: {name} when it is in {status} status")
}

/// A conditional update whose `CurrentDeliveryStreamVersionId` is not the stream's: both
/// version ids, so a client can see which revision it was working from.
pub fn version_mismatch_message(name: &str, current: &str, specified: &str) -> String {
    format!(
        "Cannot update firehose: {name} since the current version id: {current} and \
         specified version id: {specified} do not match"
    )
}

/// An update naming a destination id the stream does not have: the id the request named.
pub fn destination_not_found_message(destination_id: &str) -> String {
    format!("Destination Id {destination_id} not found")
}

/// A switch into or out of the Amazon OpenSearch Service destination types, which Firehose
/// does not support ("Switching between Amazon OpenSearch Service and other services is not
/// supported" — `UpdateDestination`).
pub const UNSUPPORTED_SEARCH_TYPE_CHANGE: &str =
    "Changing the destination type to/from Elasticsearch/Amazonopensearchservice/\
     AmazonOpenSearchServerless from/to other destinations is not supported at this time.";

/// A switch into or out of the HTTP endpoint destination type, which Firehose does not
/// support either — however many of the new type's parameters the update carries.
pub const UNSUPPORTED_HTTP_ENDPOINT_TYPE_CHANGE: &str =
    "Changing the destination type to or from HttpEndpoint is not supported at this time.";

/// A switch into or out of the Apache Iceberg Tables destination type, which Firehose does
/// not support either.
///
/// Beside the two sentences above, and the same shape of sentence: it names the destination
/// type boundary that may not be crossed and no parameter at all, so the refusal reads as
/// the constraint it is rather than as an invitation to supply more of the new type.
pub const UNSUPPORTED_ICEBERG_TYPE_CHANGE: &str =
    "Changing the destination type to or from Iceberg is not supported at this time.";

/// An update that would turn the dynamic partitioning of an Amazon S3 destination on, or
/// off, which Firehose does not apply to a stream that is already delivering
/// (`crate::state::destination_change`).
///
/// Wholly fixed text, in either direction: the sentence states the SETTING that cannot be
/// moved and names neither the stream, nor the version it was submitted against, nor the
/// member that carried it, because the fault is the change itself rather than one value of
/// it.
pub const UNSUPPORTED_DYNAMIC_PARTITIONING_CHANGE: &str =
    "Enabling or disabling Dynamic Partitioning is not supported at the moment";

/// An update that would turn the Amazon S3 backup a destination performs OFF, which
/// Firehose refuses for a destination whose backup is already enabled ("If backup is
/// enabled, you can't update the Firehose stream to disable it" —
/// `ExtendedS3DestinationUpdate$S3BackupMode`).
///
/// Wholly fixed text: the sentence states the change that cannot be made and names neither
/// the stream nor the member that carried it, because the fault is the change itself.
/// A narrowing of a backup whose modes select WHICH records are backed up — the Splunk and
/// Snowflake spellings — is the same refusal: whichever pair of modes a caller walks
/// backwards through, Firehose states the one sentence about the backup it will not take
/// away, and names neither the destination kind nor either mode.
pub const UNSUPPORTED_S3_BACKUP_DISABLE: &str = "Disabling S3 backup is not currently supported.";

/// An update that would take away the append-only delivery an Apache Iceberg Tables
/// destination already performs, which Firehose refuses once that delivery is in force
/// (`crate::state::destination_change`).
///
/// Wholly fixed text: the sentence names the FIELD whose setting cannot be moved back and
/// neither the stream, nor the destination it addresses, nor the version it was submitted
/// against, because the fault is the change itself rather than any value of the request.
pub const UNSUPPORTED_APPEND_ONLY_DISABLE: &str =
    "AppendOnly field cannot be disabled once set to true.";

/// A create of a stream type whose source configuration is absent: the configuration that
/// type is fed by, and the type that requires it.
pub fn mandatory_source_configuration_message(configuration: &str, stream_type: &str) -> String {
    format!("{configuration} is mandatory for {stream_type} stream type.")
}

/// An Apache Iceberg destination asking for a record backup Firehose does not perform: the
/// member the mode was submitted at and the value the request named.
///
/// The fixed text states that the destination KIND does not support the mode; the variable
/// parts are the member and the value, both read from the request, so the sentence is stated
/// for whichever unsupported value a caller names rather than asserting one of them.
pub fn unsupported_iceberg_backup_mode_message(member: &str, mode: &str) -> String {
    format!("{member}.{mode} is not supported for Iceberg as destination.")
}

/// A data processor that omits a parameter its type cannot run without: the parameter, and
/// the processor type that requires it.
///
/// Stated as a requirement of the processor TYPE the request chose, because that is what
/// makes a parameter the model leaves optional in general mandatory here.
pub fn mandatory_processor_parameter_message(parameter: &str, processor_type: &str) -> String {
    format!("{parameter} is required when {processor_type} processor is used.")
}

/// An Apache Iceberg destination that names no single DEFAULT destination table while
/// carrying no processor that routes a record to one of its own.
///
/// Wholly fixed text: it names the two processor types that would have supplied the routing
/// (`crate::state::DESTINATION_TABLE_ROUTING_PROCESSOR_TYPES`) rather than any value the
/// request carried, because the fault is the combination the configuration asked for and not
/// one parameter of it.
pub fn single_default_destination_table_message() -> String {
    "A single default destination table configuration must be provided when both Lambda and \
     MetadataExtraction processors are not provided"
        .to_string()
}

/// A destination whose custom Amazon S3 object-key prefixes Firehose could not compile: the
/// constraint the supplied prefixes do not satisfy.
///
/// The fixed text states that the fault is in the PREFIXES the request supplied, and the one
/// variable part is the constraint one of them breaks
/// (`crate::state::prefix_expression`): Firehose compiles both prefixes of each Amazon S3
/// location before it writes the configuration, so a caller is told which rule of the
/// expression language it broke rather than which member carried it.
pub fn prefix_constraint_message(constraint: String) -> String {
    format!("The supplied prefix(es) do not satisfy the following constraint: {constraint}")
}

/// A destination whose delivered object is assembled out of the whole buffer while that
/// buffer is hinted below the floor the feature assembling it raises the hint to: the member
/// the request carried the hint at, the quantity it has to reach, and the FEATURE that raises
/// it (`crate::state::destination_rules`).
///
/// The quantity carries its UNIT where the member's own name does not state it — a size is
/// named in MiBs by `BufferingHints.SizeInMBs` itself, an interval's seconds are stated in
/// the sentence — so one sentence words the whole family.
///
/// The fixed text names the feature that raises the floor, so a caller is told which member
/// it has to change and what the combination needs of it. The feature is named as the
/// configuration's own vocabulary names it, which is why it is a parameter rather than one
/// spelling for every rule.
pub fn buffering_floor_message(member: &str, floor: &str, feature: &str) -> String {
    format!("{member} must be at least {floor} when {feature} is enabled.")
}

/// A destination that converts its records to Parquet or ORC while asking Firehose to
/// compress the delivered object as well (`crate::state::destination_rules`).
///
/// Wholly fixed text, in BOTH its sentences: the fault is the COMBINATION the configuration
/// asked for rather than the format it named, so the first sentence states the one format a
/// converted object is delivered in, and the second says where a converted object's own
/// compression is configured instead — inside the output format's serializer, which is what
/// writes the object. Neither sentence interpolates anything the request or the state
/// carries, so the whole string is the refusal.
pub const CONVERSION_COMPRESSION_MESSAGE: &str =
    "The S3 destination's compression format must be set to UNCOMPRESSED when data format \
     conversion is enabled. To enable compression within the converted output format, set \
     the appropriate serialization option in the output format configuration.";

/// A destination that partitions its objects dynamically while naming an object-key prefix
/// that derives no partition from the record (`crate::state::destination_rules`).
///
/// Wholly fixed text: the sentence states what the prefix of such a destination has to
/// carry, naming neither the prefix the request supplied nor the namespaces it could have
/// written, because the fault is that the prefix places every object under one key whatever
/// the partitioning derived.
pub const DYNAMIC_PARTITIONING_PREFIX_MESSAGE: &str =
    "S3 Prefix should contain Dynamic Partitioning namespaces when Dynamic Partitioning is \
     enabled";

/// A destination that turns its Amazon S3 record backup ON while configuring no location for
/// it to write to (`crate::state::destination_rules`).
///
/// Wholly fixed text: the sentence states that the backup DESTINATION is what the request
/// left out, and names neither the member it would have travelled at nor the mode that asked
/// for the backup, because the fault is the pair rather than either value.
pub const S3_BACKUP_DESTINATION_REQUIRED_MESSAGE: &str =
    "S3 backup destination configuration is required when enabling S3 backup.";

/// A destination whose Amazon S3 BACKUP location asks for a buffer outside the bounds
/// Firehose supports for one (`crate::state::destination_rules`).
///
/// Wholly fixed text: the sentence states the bounds BOTH hints of a backup location have to
/// satisfy, whichever of them the configuration broke and whatever value it named, so nothing
/// of the request is interpolated.
pub const S3_BACKUP_BUFFERING_MESSAGE: &str =
    "S3 Backup destination configuration only supports BufferingHints.IntervalInSeconds \
     ranging from 60-900 seconds and BufferingHints.SizeInMBs ranging from 1-128 MB";

/// A destination whose CloudWatch logging is turned ON while the log GROUP it would write to
/// is not named ("This value is required if CloudWatch logging is enabled" —
/// `CloudWatchLoggingOptions$LogGroupName`).
///
/// Wholly fixed text: the sentence states the requirement the configuration broke and names
/// neither the destination that carried the block nor the value of any other member of it, so
/// one sentence words the rule for every destination kind
/// (`crate::state::destination_requirements`).
pub const CLOUDWATCH_LOG_GROUP_NAME_REQUIRED_MESSAGE: &str =
    "CloudWatch Log Group Name is required if CloudWatch Logging is enabled";

/// The same requirement for the log STREAM the destination would write its events to ("This
/// value is required if CloudWatch logging is enabled" —
/// `CloudWatchLoggingOptions$LogStreamName`), in the same fixed form.
pub const CLOUDWATCH_LOG_STREAM_NAME_REQUIRED_MESSAGE: &str =
    "CloudWatch Log Stream Name is required if CloudWatch Logging is enabled";

/// A destination configuration that indexes into an Amazon OpenSearch Service domain while
/// ADDRESSING none: it names neither the domain's ARN nor the endpoint to communicate with
/// its cluster ("Specify either this `ClusterEndpoint` or the `DomainARN` field" —
/// `AmazonopensearchserviceDestinationConfiguration$ClusterEndpoint`, and the same sentence
/// on the Elasticsearch shape).
///
/// Wholly fixed text: the sentence states the choice the configuration has to make and the
/// one case in which only one of the two addresses the domain, naming nothing the request
/// carried — the fault is that neither member is there, so there is no value to quote. One
/// sentence for both destination kinds, because they are the same offering under its old and
/// its current name and the service words the requirement in the legacy vocabulary for both
/// (`crate::state::destination_requirements`).
pub const SEARCH_DOMAIN_ADDRESS_REQUIRED_MESSAGE: &str =
    "Provide either the Elasticsearch cluster endpoint or domain arn. Must specify cluster \
     endpoint for cross account Elasticsearch cluster.";

/// A member a configuration left out that the feature it turned on cannot be built without:
/// the member, spelled as the model declares it.
///
/// The variable part is the ABSENT member and nothing else — the sentence says that the
/// member carries no value, so it is stated for whichever of them a request omitted rather
/// than asserting one of them (`crate::state::destination_requirements`).
pub fn absent_required_member_message(member: &str) -> String {
    format!("{member} must not be null")
}

/// A `Lambda` processor whose retry count lies outside the range Firehose bounds it by: the
/// bounds themselves.
///
/// The fixed text names the processor Firehose runs by invoking a function, because the retry
/// count is of that invocation; the variable parts are the two bounds, read from the rule
/// (`crate::state::LAMBDA_RETRY_FLOOR` / `crate::state::LAMBDA_RETRY_CEILING`) rather than
/// from the request, so a caller is told the range and never its own value back.
pub fn lambda_retries_range_message(floor: i64, ceiling: i64) -> String {
    format!("Number of retries for lambda must be between {floor} and {ceiling}.")
}

/// A create of a stream whose records come from a DATABASE, naming no Apache Iceberg
/// destination for them.
///
/// Wholly fixed text: a database-sourced stream delivers to Apache Iceberg Tables and to
/// nothing else, so the sentence names the destination configuration such a stream requires
/// and nothing the request carried — not the engine it named, nor the destination it named
/// instead.
pub const DATABASE_SOURCE_REQUIRES_ICEBERG_MESSAGE: &str =
    "IcebergDestinationConfiguration must be specified for Database as Source.";

/// A put that resolved no stream. Same rule as [`not_found_message`] — the account, not
/// the probed name — in the wording the data plane uses.
pub fn put_not_found_message() -> String {
    format!(
        "Firehose not found under account {}.",
        ::engine::emulator_account_id()
    )
}

/// A put refused because the stream takes data from CloudWatch Logs only: the account the
/// put was scoped to and the stream it named.
///
/// This one DOES name the stream, unlike [`put_not_found_message`]: the refusal is a
/// property of a stream the caller already named successfully, so the sentence answers
/// "does this stream exist?" for nobody who did not know already.
pub fn invalid_source_message(name: &str) -> String {
    format!(
        "Put to Firehose failed for AccountId: {}, FirehoseName: {name} \
         because the request is not originating from CloudWatch.",
        ::engine::emulator_account_id()
    )
}

/// A put refused because the stream's data comes from a configured source rather than
/// from direct puts: the `DeliveryStreamType` that says so.
///
/// The sentence names the stream's TYPE and not its name, so it is stated for whichever
/// non-direct-put type the stream carries rather than asserting one of them, and it
/// discloses no name in this account's namespace.
pub fn not_direct_put_message(stream_type: &str) -> String {
    format!("This operation is not permitted on {stream_type} delivery stream type.")
}

/// A batch put whose records together exceed the per-request ceiling: the ceiling, in the
/// megabytes the sentence states it in.
///
/// The fault is the aggregate SIZE of the records and not any one of them — each may be
/// legal on its own — so the sentence names neither a record nor a count, and the whole
/// request is refused.
pub fn records_too_large_message(limit_bytes: usize) -> String {
    /// A megabyte, as both the limit and the modelled per-record bound count it.
    const MEGABYTE: usize = 1024 * 1024;
    format!("Records size exceeds {} MB limit", limit_bytes / MEGABYTE)
}

/// A put refused because the stream it named is not accepting data: the stream the
/// request named and the account the put was scoped to.
///
/// Like [`invalid_source_message`], this one DOES name the stream: the refusal is about a
/// stream the caller already named successfully, so the sentence discloses nothing a
/// caller enumerating names could not learn from the lookup itself. The state the stream
/// is in is not part of the sentence — the data plane states that the stream is not
/// active, whichever non-`ACTIVE` state that is.
pub fn not_active_message(name: &str) -> String {
    format!(
        "Firehose {name} is not active in {} account.",
        ::engine::emulator_account_id()
    )
}

/// A delete the stream's current state blocks: the name, the account and the state that
/// blocks it, stated for whatever that state is rather than asserting a precondition of
/// its own.
pub fn blocked_delete_message(name: &str, state: &str) -> String {
    format!(
        "Firehose {name} under account {} cannot be deleted in {state} state",
        ::engine::emulator_account_id()
    )
}

/// A request that does not name EXACTLY ONE destination configuration — none, or several
/// that exclude each other.
///
/// "A Firehose stream is configured with a single destination", and "You must specify only
/// one of the following destination configuration parameters", so both faults are the one
/// arity rule and the refusal states it as one fixed sentence. It names no member either
/// way: the sentence is the same whichever destination the caller meant to configure and
/// whichever ones it supplied, so a client matching the refusal matches one text for the
/// rule rather than one per combination.
pub fn sole_destination_message() -> String {
    "Exactly one destination configuration is supported for a Firehose".to_string()
}

/// A request that supplies BOTH spellings of one destination — the member the model marks
/// `@deprecated` and the member that replaced it — naming the two that exclude each other.
///
/// This is not the arity rule above: the two members configure the SAME destination, one
/// of them in the superseded form, so the fault is that the request says it twice and the
/// service cannot tell which it meant. The refusal states the either/or between those two
/// members, so a caller is told which pair to drop one of, and it is judged before the
/// count of destinations: the more specific exclusion is what the request broke.
///
/// Fixed text over the two member names, which are read from the model
/// (`smithy_query(query="operation", operation="CreateDeliveryStream")` and
/// `"UpdateDestination"`, where `S3DestinationConfiguration` and `S3DestinationUpdate`
/// carry `@deprecated`): nothing in the sentence comes from the request.
///
/// Each caller passes the two names in the spelling ITS own refusal states them in, which is
/// recorded per operation and not one casing for the whole service: `CreateDeliveryStream`
/// names the pair as the model declares it, `UpdateDestination` names its pair in the
/// lower-camel form the wire gives a member. Only the sentence around them is shared.
pub fn exclusive_destination_members_message(deprecated: &str, replacement: &str) -> String {
    format!("Exactly one of {deprecated} or {replacement} must be specified.")
}

/// Whether a boundary refusal is ABOUT the FORM of a role ARN: one of its violations is a
/// `@pattern` violation of the `RoleARN` expression, and the request broke no `@length`
/// bound.
///
/// Keyed to the expression the model constrains every `RoleARN` member with, so the rule
/// holds for whichever member of whichever operation carried the value — the destination
/// role of a create, the source role, a VPC or secret role, the role of an update — and
/// never to a path spelled out here. A refusal that ALSO carries other violations is
/// still answered as the role fault: Firehose validates the role itself, so that is the
/// fault it reports.
///
/// A `@length` bound is the exception, because it is a MEASURE of the value rather than a
/// reading of its form, and that measure is taken over the WHOLE request before any value's
/// form is read: a refusal carrying one was decided by the boundary's walk, so it is stated
/// as that walk's report over every constraint the request broke — the bound, and the
/// expression as well for a value that is not a role ARN either — and not as this service's
/// own parameter-value sentence, whichever member carried the bound that was broken.
fn refused_role_arn(violations: &[Violation]) -> bool {
    !violations.iter().any(breaks_a_length_bound)
        && violations.iter().any(|violation| {
            matches!(&violation.kind, ViolationKind::Pattern(pattern) if pattern == ROLE_ARN_PATTERN)
        })
}

/// Whether one violation is of a `@length` bound its member declares — either end of it.
fn breaks_a_length_bound(violation: &Violation) -> bool {
    matches!(
        violation.kind,
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
    )
}

/// A role Firehose could not assume: the ARN the request named, and what to do about it.
///
/// The role ARN is the caller's own value and the sentence is built from it, which is why
/// it is stated — unlike a stream name, a role ARN is not a name in this account's
/// namespace that a refusal could disclose by echoing.
pub fn unassumable_role_message(role_arn: &str) -> String {
    format!("Firehose is unable to assume role {role_arn}. Please check the role provided.")
}

/// An Amazon S3 bucket a destination configuration names that Amazon S3 does not hold: the
/// bucket the `BucketARN` named, stated as the refusal states it.
///
/// Beside [`unassumable_role_message`] for the same reason: the sentence a destination's
/// unresolvable resource is refused with belongs with this service's other refusal wording,
/// not inside one operation. The bucket NAME is the part the sentence carries — the name is
/// the caller's own value, and a bucket name is not a name in this account's namespace a
/// refusal could disclose by echoing.
pub fn absent_bucket_message(bucket: &str) -> String {
    format!("S3 Bucket {bucket} does not exist.")
}

/// A destination table of an Apache Iceberg destination that Firehose could not read out of
/// the Data Catalog: the role it would have read it with, stated as the refusal states it.
///
/// Beside [`absent_bucket_message`] for the same reason, and the same shape of sentence: the
/// resource a destination names is resolved before the configuration is written, and the
/// refusal names the call Firehose makes for it. Firehose reads the table with the
/// configuration's role and states one refusal for both halves of that answer — a role that
/// may not make the call and a table the catalog does not hold — because the caller learns the
/// same thing from either. The ROLE is the only variable part: it is the caller's own value,
/// and the table is not named at all, so the sentence discloses nothing about what this
/// account's catalog does hold.
pub fn unreadable_glue_table_message(role_arn: &str) -> String {
    format!(
        "Role {role_arn} is not authorized to perform: glue:GetTable for the given table or \
         the table does not exist."
    )
}

/// A call the role a configuration names is not allowed to make on the resource that
/// configuration names: the role, the call and the resource, stated as the refusal states it.
///
/// Beside [`unreadable_glue_table_message`] for the same reason and in the same shape: a
/// resource a configuration names is resolved before the configuration is written, and the
/// refusal names the call Firehose makes for it. All three parts are the caller's own values —
/// the role and the resource came in the request, and the call is the one the retrieval opens
/// with — so the sentence discloses nothing about what this account otherwise holds.
pub fn unauthorized_source_read_message(role_arn: &str, action: &str, source_arn: &str) -> String {
    format!("Role {role_arn} is not authorized to perform: {action} on resource {source_arn}.")
}

/// A Kinesis data stream a source configuration names that Amazon Kinesis Data Streams does not
/// hold: the stream the `KinesisStreamARN` named, and the account the lookup was scoped to,
/// stated as the refusal states it.
///
/// Beside [`absent_bucket_message`] for the same reason and in the same shape: a resource a
/// configuration names is resolved before the configuration is written, and the refusal names
/// what could not be resolved. The stream NAME is the caller's own value, read out of the ARN it
/// supplied, so stating it discloses nothing of what this account holds; the account is the one
/// the source was looked up in, exactly as [`not_found_message`] scopes a lookup of this
/// service's own resources to it.
pub fn absent_source_stream_message(stream_name: &str) -> String {
    format!(
        "Stream {stream_name} under account {} not found.",
        ::engine::emulator_account_id()
    )
}

/// The `com-amazonaws-firehose-firehose-20150804` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The same operations the generated table holds, each wrapped in
    /// [`authorization::Authorized`] so IAM decides the call before the handler runs. Keyed by
    /// the routing key the protocol resolves — the key the generated table uses — and built
    /// from the SAME shared engine, so a wrapped operation reads and writes the one store.
    authorized: OperationRoutingTable,
    /// The endpoint's own JSON-RPC surface, which answers a request no operation of this
    /// API serves ([`front_door`]). Held on the service because
    /// [`Service::override_operation`] hands back a borrow of one of its own operations;
    /// it carries no state, so holding it costs nothing.
    front_door: front_door::EndpointSurface,
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, wrapped in
/// [`authorization::Authorized`] (IAM decides the call) and keyed by its operation shape name —
/// the routing key `ServerHttpProtocol::routing_key` resolves and the generated table is keyed
/// by.
macro_rules! authorize_operations {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                ::std::boxed::Box::new(authorization::Authorized::new(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone(&$engine)),
                    ::std::sync::Arc::clone(&$engine),
                )) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        let mut authorized = OperationRoutingTable::new();
        // EVERY operation this crate serves (one per file in `src/ops/`), because
        // authorization is a fact of the CREDENTIAL the request presented rather than of the
        // operation it named: an operation added later is added here as well, or it is served
        // to a caller IAM would have refused. `tests` below reads the operation names off this
        // crate's own Smithy model and fails when one the generated table serves is missing
        // from this list.
        authorize_operations!(
            authorized,
            engine,
            create_delivery_stream::CreateDeliveryStream,
            delete_delivery_stream::DeleteDeliveryStream,
            describe_delivery_stream::DescribeDeliveryStream,
            list_delivery_streams::ListDeliveryStreams,
            list_tags_for_delivery_stream::ListTagsForDeliveryStream,
            put_record::PutRecord,
            put_record_batch::PutRecordBatch,
            start_delivery_stream_encryption::StartDeliveryStreamEncryption,
            stop_delivery_stream_encryption::StopDeliveryStreamEncryption,
            tag_delivery_stream::TagDeliveryStream,
            untag_delivery_stream::UntagDeliveryStream,
            update_destination::UpdateDestination,
        );
        Self {
            entry: crate::ServiceDefinition::new(engine),
            authorized,
            front_door: front_door::EndpointSurface,
        }
    }
}

/// This service, built for the one engine every crate that mounts it shares: compiled once
/// here, so each of those crates links this copy instead of compiling the operation set again.
pub fn emulated_service(
    engine: Arc<::engine::InMemoryEngine>,
) -> EmulatedService<::engine::InMemoryEngine> {
    EmulatedService::new(engine)
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) => key == self.entry.identity().signing_name(),
            None => false,
        }
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // Return `Some(op)` to serve a request the model's routing key cannot name
        // correctly; `None` (the default) lets the generated routing table resolve
        // it. `req` is the whole request, so a decision that depends on the body —
        // the `Action` form field on a query protocol, say — is reachable here.
        //
        // A request this endpoint's own JSON-RPC surface owns is served by that surface
        // ([`front_door`]): one whose `x-amz-target` names no operation of this API, and
        // one whose body the JSON wire could not read into the operation it does name.
        // Which operations this endpoint publishes is the generated table's answer, so no
        // operation list is restated. Every other request resolves to `None` exactly as it
        // would in an unedited service and is served by that table.
        if front_door::unserved(req, |operation| {
            self.entry.routing_table().get(operation).is_some()
        })
        .is_some()
        {
            return Some(&self.front_door as &dyn ErasedOperation);
        }
        // NOT a re-route: the key is the one the generated table's own protocol resolves, and
        // the operation it names is the one served — wrapped in `authorization::Authorized` so
        // IAM decides the call before the handler runs. A key the model does not name, or one
        // no handler in `src/ops/` serves, resolves to `None` here exactly as it does in the
        // generated table, so the router's routing-error path is unchanged.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.authorized.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this service
        // reword it.
        //
        // Firehose states a constraint violation WITHOUT the value that violated it: the
        // message names the member path and the constraint only, and reports a `@pattern`
        // as the expression a value must satisfy rather than as the model's anchored
        // string. A request breaking several constraints at once is refused with one clause
        // per violation, stated in the order this service states them ([`clause_order`])
        // rather than in the order the walk collected them. The code stays the
        // `ValidationException` (HTTP 400) the framework would have answered; only the
        // wording changes.
        //
        // A role ARN is the exception: Firehose validates a `RoleARN` member itself, so a
        // value that is not shaped like an IAM role ARN is answered under the service's
        // own parameter-value code and sentence, and the generic constraint walk is not
        // the terminal responder for it ([`refused_role_arn`]) — unless the request broke
        // a `@length` bound, which is measured before any form is read and is reported by
        // that walk like every other request-shape fault.
        //
        // An authentication refusal keeps the framework's wording: it is not an
        // input-constraint failure.
        match refusal {
            Refusal::Invalid(violations) if refused_role_arn(violations) => Some(Refused {
                code: INVALID_PARAMETER_VALUE.to_string(),
                message: INVALID_ROLE_ARN.to_string(),
            }),
            Refusal::Invalid(violations) => Some(Refused {
                code: VALIDATION_EXCEPTION.to_string(),
                message: constraint_envelope(violations)?,
            }),
            _ => None,
        }
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501).
        //
        // Such a request carries a target that names THIS endpoint's API and an operation
        // it does not publish (a target that names no operation of this API at all is owned
        // by the surface above, which answers the framework's own envelope for it). The
        // target was read and resolved nothing, so the answer is this endpoint's
        // unknown-operation refusal ([`front_door::unknown_operation_response`]) and not
        // the framework's default, which reports an operation that is modelled but
        // unregistered — a state this service has none of, since every operation its model
        // binds is served.
        //
        // A request in NONE of this service's protocols reaches here too, and is left to
        // the framework: there is no protocol to answer it in, so there is no envelope of
        // this endpoint's to answer it with.
        if self.entry.wire_protocol(req).is_unrecognised() {
            return None;
        }
        front_door::unknown_operation_response(self.entry.wire_protocol(req).protocol())
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }
}

#[cfg(test)]
mod tests {
    //! The one thing about the wiring above that a wire test cannot see: that the
    //! hand-maintained `authorize_operations!` list is the WHOLE surface this crate serves,
    //! so no operation is served ahead of the IAM decision.

    use super::*;

    /// This service's Smithy model, as it ships beside this crate.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-firehose-firehose-20150804.json"
    );

    /// Every operation name the MODEL declares, read from the model this crate was generated
    /// from rather than from a hand-kept list — so a rule stated over "every operation of this
    /// service" is checked over the surface the model publishes.
    fn modelled_operations() -> Vec<String> {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let operations: Vec<String> = shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, _)| id.rsplit('#').next().map(str::to_string))
            .collect();
        assert_eq!(
            operations.len(),
            SERVED_OPERATIONS,
            "case \"the model's surface\": expected this service's operations, got {operations:?}"
        );
        operations
    }

    /// How many operations this API publishes, and how many this crate has a handler for —
    /// the same number, because every operation of this model is implemented
    /// (`smithy_query(query="digest")` reports twelve).
    const SERVED_OPERATIONS: usize = 12;

    /// RULE applied to the whole surface: every operation the generated routing table serves is
    /// also served behind [`authorization::Authorized`], under the same key that table is keyed
    /// by.
    ///
    /// The names come from the MODEL rather than from a second hand-kept list, so an operation
    /// that gains a handler and not an entry in `authorize_operations!` fails here instead of
    /// silently being served to a caller IAM would have refused — and a key spelled differently
    /// from the generated table's fails here instead of silently never being reached by
    /// [`EmulatedService::override_operation`].
    #[test]
    fn every_operation_this_crate_serves_is_decided_by_iam() {
        let service = EmulatedService::new(Arc::new(engine::InMemoryEngine::new()));
        let mut served = 0usize;
        for operation in modelled_operations() {
            let operation = operation.as_str();
            if service.entry.routing_table().get(operation).is_none() {
                continue;
            }
            served += 1;
            assert!(
                service.authorized.get(operation).is_some(),
                "case {operation}: every operation this crate serves is served behind the \
                 authorization gate; this one is missing from authorize_operations!, so it is \
                 served without IAM deciding the call"
            );
        }
        assert_eq!(
            served, SERVED_OPERATIONS,
            "case \"the served surface\": expected the {SERVED_OPERATIONS} operations this crate \
             has a handler for, got {served}"
        );
    }

    /// RULE: the expression an element constraint SET quotes is the reported expression less
    /// the clause a look-around states, and nothing else of it moves — the anchors, the
    /// character class and every other group stay exactly as the expression spells them.
    ///
    /// The rows span the forms this model and its neighbours spell: a look-ahead at the very
    /// front behind an anchor, one about the value itself, one in the middle of an
    /// expression, a look-BEHIND, several in one expression, a `(` that opens no group
    /// because it is escaped or inside a character class, and an expression carrying none at
    /// all — which comes back untouched.
    #[test]
    fn an_element_set_quotes_the_expression_without_its_look_around() {
        for (case, expression, expected) in [
            (
                "a look-ahead behind the start anchor",
                r"^(?!aws:)[\p{L}\p{Z}\p{N}_.:\/=+\-@%]*$",
                r"^[\p{L}\p{Z}\p{N}_.:\/=+\-@%]*$",
            ),
            ("a look-ahead about the value itself", r"^(?!\s*$).+$", r"^.+$"),
            (
                "a look-ahead in the middle of an expression",
                r"^arn:(?=aws)[a-z]+$",
                r"^arn:[a-z]+$",
            ),
            (
                "a look-behind",
                r"^[A-Za-z0-9-]{1,63}(?<!-)\.$",
                r"^[A-Za-z0-9-]{1,63}\.$",
            ),
            (
                "two look-arounds in one expression",
                r"^(?!-)[A-Za-z0-9-]+(?<!-)$",
                r"^[A-Za-z0-9-]+$",
            ),
            (
                "a nested group inside the look-ahead",
                r"^(?!(a|b)c)[a-z]+$",
                r"^[a-z]+$",
            ),
            (
                "an escaped parenthesis, which opens no group",
                r"^\(\?!x\)[a-z]+$",
                r"^\(\?!x\)[a-z]+$",
            ),
            (
                "a parenthesis inside a character class, which opens no group either",
                r"^[(?!a-z]+$",
                r"^[(?!a-z]+$",
            ),
            (
                "an expression carrying no look-around at all",
                r"^[a-zA-Z0-9_.-]+$",
                r"^[a-zA-Z0-9_.-]+$",
            ),
            ("a run of any character", ".*", ".*"),
        ] {
            let actual = without_look_around(expression);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the expression a list's element constraint SET quotes carries exactly the
    /// look-around clauses the offending element BROKE — a value that satisfied the
    /// look-around is stated by the expression's character description alone, a value that
    /// broke it by the expression the model spells — while the bound clauses of the set are
    /// stated in full whichever constraint the element missed.
    ///
    /// The rows span the ways an element of a list of tag keys can be at fault: the character
    /// class, either `@length` bound, the namespace the look-ahead excludes, a refusal about
    /// several keys at once with and without such a key among them, and a refusal whose
    /// offending value is not known at all.
    #[test]
    fn an_element_set_quotes_the_look_around_the_offending_element_broke() {
        let past_the_ceiling = "k".repeat(129);
        // (case, the keys the refusal is about, the expression the set quotes for them)
        let cases: Vec<(&str, Vec<&str>, &str)> = vec![
            ("a character the class leaves out", vec!["ke!y"], TAG_KEY_CHARACTERS),
            ("a key past the length ceiling", vec![past_the_ceiling.as_str()], TAG_KEY_CHARACTERS),
            ("the empty key, below the length floor", vec![""], TAG_KEY_CHARACTERS),
            ("the reserved prefix alone", vec!["aws:"], TAG_KEY_PATTERN),
            ("the reserved prefix in front of a key", vec!["aws:owner"], TAG_KEY_PATTERN),
            (
                "a reserved-prefix key beside one outside the class",
                vec!["ke!y", "aws:owner"],
                TAG_KEY_PATTERN,
            ),
            (
                "two keys outside the class and none in the namespace",
                vec!["ke!y", "ba*d"],
                TAG_KEY_CHARACTERS,
            ),
            ("no offending value reported at all", vec![], TAG_KEY_CHARACTERS),
        ];

        for (case, offending, quoted) in cases {
            let stated = tag_key_constraints(offending.iter().copied());
            let expected = vec![
                format!("Member must have length less than or equal to {TAG_KEY_MAX_LENGTH}"),
                format!("Member must have length greater than or equal to {TAG_KEY_MIN_LENGTH}"),
                pattern_requirement(quoted),
            ];
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a `@pattern` whose whole expression is a run of any character admits exactly the
    /// values that carry no line terminator — the match is over the WHOLE value, and a dot
    /// reaches no character that ends a line, wherever in the value it sits.
    ///
    /// The rows span the terminators (`\n`, `\r`, the next-line control and the Unicode line
    /// and paragraph separators), where one sits, and the white space and Unicode a dot DOES
    /// reach.
    #[test]
    fn a_run_of_any_character_admits_no_line_terminator() {
        for (case, value, admitted) in [
            ("the empty value", "", true),
            ("plain text", "backup/records/", true),
            ("a tab, which ends no line", "backup/\trecords/", true),
            ("a vertical tab, which ends no line either", "a\u{000B}b", true),
            ("text in another script", "生データ/", true),
            ("a line feed in the middle", "backup/\nrecords/", false),
            ("a line feed opening the value", "\nbackup/", false),
            ("a line feed closing the value", "backup/\n", false),
            ("a carriage return", "backup/\rrecords/", false),
            ("the next-line control", "backup/\u{0085}records/", false),
            ("the Unicode line separator", "backup/\u{2028}records/", false),
            (
                "the Unicode paragraph separator",
                "backup/\u{2029}records/",
                false,
            ),
            ("nothing but a terminator", "\n", false),
        ] {
            assert_eq!(
                admits_prefix(value),
                admitted,
                "case {case:?}: expected {value:?} to be {}, it was not",
                if admitted { "admitted" } else { "refused" }
            );
        }
    }
}
