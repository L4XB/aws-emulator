// SPDX-License-Identifier: CC0-1.0

//! The rules a request that BINDS or RECONFIGURES an extension is held to, judged against
//! the release the entry runs.
//!
//! `CreateProfileEntry` and `UpdateProfileEntry` carry the same configuration members —
//! the version policy, the settings, the approved capability paths and the per-interface
//! options — and the release they are judged against is selected the same way, so each rule
//! lives here ONCE and both operations apply it. Otherwise a create and an update could
//! judge one entry's configuration differently, and an entry an update left behind would
//! not be one a create could have made.
//!
//! What this module does NOT decide is the error CLASS each refusal is answered in: every
//! function here hands back the modelled exception, and the operation lifts it into its own
//! error channel.

use std::collections::{BTreeMap, HashMap};

use crate::ops::types::*;

use super::{
    field_constraint, selector_prefix, semantic_error, semantic_errors, Extension,
    ExtensionVersion, PROBLEM_REQUIRED_CAPABILITY_REQUIRES_APPROVAL, PROBLEM_UNKNOWN_CAPABILITY,
    PROBLEM_UNKNOWN_INTERFACE, UPDATE_STRATEGY_MANUAL,
};

/// The dotted path of the version selector, as `FieldConstraint$field` spells a nested
/// member ("such as `versionPolicy.versionSelector`").
pub const VERSION_SELECTOR_FIELD: &str = "versionPolicy.versionSelector";

/// Why a selector that leaves a segment open is refused under the `MANUAL` update
/// strategy.
pub const MANUAL_SELECTOR_CONSTRAINT: &str =
    "must correspond to a specific extension version when versionPolicy.updateStrategy \
     is MANUAL";

/// Why a selector no released version satisfies is refused.
pub const SELECTOR_MATCHES_NO_RELEASE_CONSTRAINT: &str =
    "must select a released version of the extension";

/// The request member carrying the capability paths an entry approves.
pub const APPROVE_FIELD: &str = "approve";

/// The request member carrying an entry's per-interface options.
pub const INTERFACES_FIELD: &str = "interfaces";

/// Why a request that sets an interface's base path is refused.
pub const BASE_PATH_CONSTRAINT: &str = "is set by the service and cannot be set by the request";

/// Why a `settings` document carrying a null inside an array is refused: "An array replaces
/// the whole stored array, and a null inside an array is rejected."
pub const SETTINGS_NULL_IN_ARRAY_CONSTRAINT: &str = "must not carry a null inside an array";

// How a refusal writes the requirement a DECLARED setting's value broke. The published
// definition states the value's type and its bounds ("The type and constraints for this
// setting's value"), and a refusal states the one the value broke in the same notation this
// service writes a modelled bound in (`crate::state::input_fields`):
// `len(min,max)` for a length, `between(min,max)` for a numeric interval
// ([`super::INTERVAL_NOTATION`]), `regexp(expression)` for a pattern, and a one-sided
// interval or a declared value set where the definition states only one of them.
//
// Beside the requirement, each refusal carries "The value the constraint evaluated: the
// field's value, or its length when the constraint is len" (`FieldConstraint$value`), so a
// caller reading the refusal can tell WHICH value of a multi-key settings document was
// rejected. `Settings` is `@sensitive` — "Setting values are sensitive, so they are redacted
// from logs" — which governs what is LOGGED and not what the refusal the caller asked for
// reports back about the value it just sent.

/// The JSON type each kind of setting definition admits, as a refusal names it.
fn declared_type(definition: &SettingDefinition) -> &'static str {
    match definition {
        SettingDefinition::String(_) => "a string",
        SettingDefinition::Integer(_) => "a whole number",
        SettingDefinition::Float(_) => "a number",
        SettingDefinition::Boolean(_) => "true or false",
        SettingDefinition::Array(_) => "an array",
        SettingDefinition::Group(_) => "an object of the group's settings",
    }
}

/// The modelled refusal for a submitted setting value that breaks the definition the
/// extension publishes for that setting, or `None` when every value a request carries
/// satisfies its own definition.
///
/// The submitted settings "are validated against the extension's settings definitions", and
/// a definition is "The type and constraints for this setting's value": so a value of the
/// wrong JSON type, a string outside its declared length, pattern or value set, a number
/// outside its declared interval, an array outside its declared size or holding an item its
/// item definition does not admit, and a group member breaking its own nested definition are
/// each refused. A value for a setting the release does NOT declare is
/// [`super::unknown_setting`]'s refusal, not this one.
///
/// A null is admitted wherever a value may go: "A setting that is omitted or null takes its
/// default, if it has one", so a null asks for the default rather than for a value.
///
/// The value itself never reaches the refusal: `Settings` is `@sensitive`, so the refusal
/// names the setting's dotted path and the requirement its value broke.
pub fn setting_value_refusal(
    release: &ExtensionVersion,
    submitted: Option<&::aws_smithy_types::Document>,
) -> Option<ValidationException> {
    let violation = members_violation(
        release.settings(),
        submitted?,
        super::SETTINGS_FIELD.to_string(),
        1,
    )?;
    Some(super::validation_failure(vec![
        ValidationError::fieldConstraint(violation),
    ]))
}

/// The first violation among the members of `document` that `settings` declares, at the
/// member path `path`, or `None` when they all satisfy their definitions.
///
/// The members are judged in sorted order, so a document breaking several definitions is
/// refused with the same one named every time, and the descent stops at
/// [`super::MAX_SETTINGS_DEPTH`], so neither a submitted document nor a published schema can
/// run the stack out.
fn members_violation(
    settings: &[Setting],
    document: &::aws_smithy_types::Document,
    path: String,
    depth: usize,
) -> Option<FieldConstraint> {
    let ::aws_smithy_types::Document::Object(members) = document else {
        return None;
    };
    if depth > super::MAX_SETTINGS_DEPTH {
        return None;
    }
    let submitted: BTreeMap<&str, &::aws_smithy_types::Document> = members
        .iter()
        .map(|(name, value)| (name.as_str(), value))
        .collect();
    submitted.into_iter().find_map(|(name, value)| {
        let setting = settings.iter().find(|setting| setting.id == name)?;
        value_violation(
            &setting.definition,
            value,
            format!("{path}.{name}"),
            depth + 1,
        )
    })
}

/// The violation `value` commits against `definition` at the member path `path`, or `None`
/// when it satisfies it.
fn value_violation(
    definition: &SettingDefinition,
    value: &::aws_smithy_types::Document,
    path: String,
    depth: usize,
) -> Option<FieldConstraint> {
    // The same ceiling every other walk over a settings document honours, so a document and
    // a published schema that nest inside each other cannot run the stack out.
    if depth > super::MAX_SETTINGS_DEPTH {
        return None;
    }
    // "A setting that is omitted or null takes its default, if it has one": a null asks for
    // the default rather than giving a value, so no definition judges it.
    if matches!(value, ::aws_smithy_types::Document::Null) {
        return None;
    }
    let wrong_type = || {
        Some(super::constraint_violation(
            &path,
            evaluated_value(value).as_deref(),
            &format!("must be {}", declared_type(definition)),
        ))
    };
    match definition {
        SettingDefinition::String(spec) => match value {
            ::aws_smithy_types::Document::String(text) => string_violation(spec, text, &path),
            _ => wrong_type(),
        },
        SettingDefinition::Integer(spec) => match whole_number(value) {
            Some(whole) => interval_violation(
                spec.min.map(|min| min as f64),
                spec.max.map(|max| max as f64),
                whole as f64,
                &path,
                evaluated_value(value).as_deref(),
            ),
            None => wrong_type(),
        },
        SettingDefinition::Float(spec) => match number(value) {
            Some(number) => interval_violation(
                spec.min,
                spec.max,
                number,
                &path,
                evaluated_value(value).as_deref(),
            ),
            None => wrong_type(),
        },
        SettingDefinition::Boolean(_) => match value {
            ::aws_smithy_types::Document::Bool(_) => None,
            _ => wrong_type(),
        },
        SettingDefinition::Array(spec) => match value {
            ::aws_smithy_types::Document::Array(items) => array_violation(spec, items, path, depth),
            _ => wrong_type(),
        },
        SettingDefinition::Group(group) => match value {
            ::aws_smithy_types::Document::Object(_) => {
                members_violation(&group.settings, value, path, depth)
            }
            _ => wrong_type(),
        },
    }
}

/// The violation `text` commits against the string definition `spec`.
fn string_violation(spec: &StringSetting, text: &str, path: &str) -> Option<FieldConstraint> {
    let counted = i64::try_from(text.chars().count()).unwrap_or(i64::MAX);
    if let Some(violation) = length_violation(
        spec.min_length.map(i64::from),
        spec.max_length.map(i64::from),
        counted,
        path,
    ) {
        return Some(violation);
    }
    if let Some(pattern) = spec.pattern.as_deref() {
        // The published pattern is the extension's own, so it is compiled per release rather
        // than cached against a `'static` expression; one that does not compile judges
        // nothing, as a model this service cannot read never refuses a value.
        if ::regex::Regex::new(pattern).is_ok_and(|compiled| !compiled.is_match(text)) {
            return Some(super::constraint_violation(
                path,
                Some(text),
                &format!("regexp({pattern})"),
            ));
        }
    }
    match spec.r#enum.as_deref() {
        // "An explicit list of allowed values. The deployer must choose from this set."
        Some(allowed) if !allowed.iter().any(|value| value == text) => {
            Some(super::constraint_violation(
                path,
                Some(text),
                &format!("enum({})", allowed.join(",")),
            ))
        }
        _ => None,
    }
}

/// "The value the constraint evaluated" for `value`, as the request wrote it: a scalar
/// renders as itself, and a composite value renders as nothing — an object or an array is no
/// single value, so a refusal about its TYPE names the member and the type it must have and
/// carries no value of its own. (A null is never refused: it asks for the setting's default.)
fn evaluated_value(value: &::aws_smithy_types::Document) -> Option<String> {
    match value {
        ::aws_smithy_types::Document::String(text) => Some(text.clone()),
        ::aws_smithy_types::Document::Bool(value) => Some(value.to_string()),
        ::aws_smithy_types::Document::Number(number) => Some(match number {
            ::aws_smithy_types::Number::PosInt(number) => number.to_string(),
            ::aws_smithy_types::Number::NegInt(number) => number.to_string(),
            ::aws_smithy_types::Number::Float(number) => rendered_number(*number),
        }),
        _ => None,
    }
}

/// The violation the `items` of an array commit against the array definition `spec`: its
/// declared size first, then the first item its item definition does not admit.
fn array_violation(
    spec: &ArraySetting,
    items: &[::aws_smithy_types::Document],
    path: String,
    depth: usize,
) -> Option<FieldConstraint> {
    let counted = i64::try_from(items.len()).unwrap_or(i64::MAX);
    if let Some(violation) = length_violation(
        spec.min_length.map(i64::from),
        spec.max_length.map(i64::from),
        counted,
        &path,
    ) {
        return Some(violation);
    }
    items.iter().enumerate().find_map(|(index, item)| {
        value_violation(
            &spec.item_definition,
            item,
            format!("{path}[{index}]"),
            depth + 1,
        )
    })
}

/// The violation a `counted` length commits against the bounds `min` and `max`, either of
/// which the definition may leave out.
fn length_violation(
    min: Option<i64>,
    max: Option<i64>,
    counted: i64,
    path: &str,
) -> Option<FieldConstraint> {
    bound_violation(
        min.map(|min| min as f64),
        max.map(|max| max as f64),
        counted as f64,
        path,
        super::LENGTH_NOTATION,
        Some(&counted.to_string()),
    )
}

/// The violation `value` commits against the interval `min`..`max`, either end of which the
/// definition may leave out.
///
/// `evaluated` is the value as the REQUEST wrote it, which is what the interval judged; a
/// value with no scalar rendering ([`evaluated_value`]) is no number and never reaches here.
fn interval_violation(
    min: Option<f64>,
    max: Option<f64>,
    value: f64,
    path: &str,
    evaluated: Option<&str>,
) -> Option<FieldConstraint> {
    bound_violation(min, max, value, path, super::INTERVAL_NOTATION, evaluated)
}

/// The requirement `value` broke, written in `notation` with the ends the definition
/// declares: both of them, or the one it declares where it declares one.
///
/// `evaluated` is "The value the constraint evaluated: the field's value, or its length when
/// the constraint is len" — the length for a `len` refusal, since that is what the check
/// counted, and the value itself for a numeric interval.
fn bound_violation(
    min: Option<f64>,
    max: Option<f64>,
    value: f64,
    path: &str,
    notation: &str,
    evaluated: Option<&str>,
) -> Option<FieldConstraint> {
    let under = min.is_some_and(|min| value < min);
    let over = max.is_some_and(|max| value > max);
    if !under && !over {
        return None;
    }
    let constraint = match (min, max) {
        (Some(min), Some(max)) => format!(
            "{notation}({},{})",
            rendered_number(min),
            rendered_number(max)
        ),
        (Some(min), None) => format!("min({})", rendered_number(min)),
        (None, Some(max)) => format!("max({})", rendered_number(max)),
        (None, None) => return None,
    };
    Some(super::constraint_violation(path, evaluated, &constraint))
}

/// `value` as the whole number an integer setting declares, or `None` for a document that is
/// no whole number at all.
fn whole_number(value: &::aws_smithy_types::Document) -> Option<i64> {
    match value {
        ::aws_smithy_types::Document::Number(::aws_smithy_types::Number::PosInt(number)) => {
            i64::try_from(*number).ok()
        }
        ::aws_smithy_types::Document::Number(::aws_smithy_types::Number::NegInt(number)) => {
            Some(*number)
        }
        // A JSON number is one type on the wire, so a whole number written with a fractional
        // part is still one; a number with a fraction is not.
        ::aws_smithy_types::Document::Number(::aws_smithy_types::Number::Float(number))
            if number.fract() == 0.0 =>
        {
            Some(*number as i64)
        }
        _ => None,
    }
}

/// A number as a refusal writes it: a whole value without a fractional part, so a bound the
/// definition declares as a whole number and a value the request sent as one both read back
/// the way they were written.
fn rendered_number(value: f64) -> String {
    match value.fract() == 0.0 {
        true => format!("{value:.0}"),
        false => value.to_string(),
    }
}

/// `value` as the number a float setting declares, or `None` for a document that is no
/// number.
fn number(value: &::aws_smithy_types::Document) -> Option<f64> {
    match value {
        ::aws_smithy_types::Document::Number(number) => Some(match number {
            ::aws_smithy_types::Number::PosInt(number) => *number as f64,
            ::aws_smithy_types::Number::NegInt(number) => *number as f64,
            ::aws_smithy_types::Number::Float(number) => *number,
        }),
        _ => None,
    }
}

/// Why a version policy selects no release of the extension the entry binds.
#[derive(Debug)]
pub enum PolicyRefusal {
    /// The policy's own selector breaks a rule the model states for it: the modelled
    /// field-level refusal naming the selector.
    Field(ValidationException),
    /// The extension publishes no release at all, so the policy has nothing to select and
    /// the Cloud Extensions Runtime has nothing to run.
    NoRelease,
}

/// The release `policy` selects out of `extension`, as `(resolvedVersion, pinnedVersion)`.
///
/// `resolvedVersion` is "The extension version the entry's version policy selects", and the
/// pin is the release the entry is held to when its policy names no selector to re-select
/// from and adopts no new release: the `MANUAL` update strategy means the entry does NOT
/// move to a later release, so the release in force at the instant the policy was set is
/// recorded. An entry that constrains nothing, or that constrains with a selector, stores
/// no pin and re-resolves on every read.
pub fn selected_release(
    extension: &Extension,
    policy: Option<&VersionPolicy>,
) -> Result<(String, Option<String>), PolicyRefusal> {
    let selector = policy.and_then(|policy| policy.version_selector.as_deref());
    let manual = policy
        .and_then(|policy| policy.update_strategy.as_deref())
        .is_some_and(|strategy| strategy == UPDATE_STRATEGY_MANUAL);
    match selector {
        Some(selector) => {
            // "When MANUAL, the value must correspond to a specific Extension version": a
            // selector that leaves a segment open names a set of releases, which an entry
            // that adopts no new release cannot track.
            if manual && !selector_prefix(selector).is_some_and(|prefix| prefix.is_exact()) {
                return Err(PolicyRefusal::Field(field_constraint(
                    VERSION_SELECTOR_FIELD,
                    Some(selector),
                    MANUAL_SELECTOR_CONSTRAINT,
                )));
            }
            match extension.highest_matching(selector) {
                Some(release) => Ok((release.version.clone(), None)),
                // A selector "constrains which versions are eligible", and this one leaves
                // none eligible.
                None => Err(PolicyRefusal::Field(field_constraint(
                    VERSION_SELECTOR_FIELD,
                    Some(selector),
                    SELECTOR_MATCHES_NO_RELEASE_CONSTRAINT,
                ))),
            }
        }
        None => match extension.latest() {
            Some(release) => Ok((
                release.version.clone(),
                manual.then(|| release.version.clone()),
            )),
            None => Err(PolicyRefusal::NoRelease),
        },
    }
}

/// The modelled refusal for the capability paths `approve` holds, judged against `release`,
/// or `None` when they are exactly what that release admits.
///
/// Two halves of one rule: `approve` names "the path of a capability declared by the
/// extension", so each path has to resolve to one of the release's declared capabilities,
/// and a capability the release declares as mandatory ("Whether this capability is
/// mandatory for the extension to function") has to BE approved, since "Capabilities must
/// be explicitly approved by the deployer before the extension can use them". A request
/// that leaves mandatory capabilities out is refused once, naming every one of them.
pub fn capability_approval_refusal(
    release: &ExtensionVersion,
    approve: &[String],
) -> Option<ValidationException> {
    if let Some(unknown) = approve
        .iter()
        .find(|path| release.capability_at(path).is_none())
    {
        return Some(semantic_error(
            PROBLEM_UNKNOWN_CAPABILITY,
            APPROVE_FIELD,
            Some(unknown),
        ));
    }
    let unapproved = release.unapproved_required_capabilities(approve);
    (!unapproved.is_empty()).then(|| {
        semantic_errors(
            PROBLEM_REQUIRED_CAPABILITY_REQUIRES_APPROVAL,
            APPROVE_FIELD,
            unapproved.iter().map(String::as_str),
        )
    })
}

/// The modelled refusal for the per-interface options `interfaces` holds, judged against
/// `release`, or `None` when every one of them configures an interface that release serves.
///
/// `interfaces` is "keyed by the id of an interface the extension declares", so a key
/// naming none configures nothing, and an HTTP interface's `basePath` is "Set by the
/// service; a request that sets it is rejected."
///
/// The keys are judged in sorted order, so a request naming several unserved interfaces is
/// refused with the same one named every time.
pub fn interface_options_refusal(
    release: &ExtensionVersion,
    interfaces: Option<&HashMap<String, InterfaceOptions>>,
) -> Option<ValidationException> {
    let submitted: BTreeMap<&str, &InterfaceOptions> = interfaces
        .into_iter()
        .flatten()
        .map(|(id, options)| (id.as_str(), options))
        .collect();
    for (id, options) in submitted {
        if !release.interfaces().iter().any(|declared| declared.id == id) {
            return Some(semantic_error(
                PROBLEM_UNKNOWN_INTERFACE,
                &format!("{INTERFACES_FIELD}.{id}"),
                None,
            ));
        }
        let InterfaceOptions::Http(http) = options;
        if http.base_path.is_some() {
            return Some(field_constraint(
                &format!("{INTERFACES_FIELD}.{id}.http.basePath"),
                None,
                BASE_PATH_CONSTRAINT,
            ));
        }
    }
    None
}

/// The modelled refusal for a `settings` merge patch carrying a null inside an array, or
/// `None` for one that carries none.
///
/// "An array replaces the whole stored array, and a null inside an array is rejected":
/// a merge patch removes a member by setting it to null, which an array has no member path
/// to name, so a null inside one asks for nothing the patch can express.
///
/// The document is walked ITERATIVELY, over an explicit worklist, so a deeply nested patch
/// cannot run the stack out. Nothing of the document reaches the refusal: `Settings` is
/// `@sensitive`, so the refusal names the member and the requirement and no value.
pub fn settings_null_inside_array(
    patch: Option<&::aws_smithy_types::Document>,
) -> Option<ValidationException> {
    let mut pending: Vec<&::aws_smithy_types::Document> = vec![patch?];
    while let Some(node) = pending.pop() {
        match node {
            ::aws_smithy_types::Document::Object(members) => pending.extend(members.values()),
            ::aws_smithy_types::Document::Array(items) => {
                if items
                    .iter()
                    .any(|item| matches!(item, ::aws_smithy_types::Document::Null))
                {
                    return Some(field_constraint(
                        super::SETTINGS_FIELD,
                        None,
                        SETTINGS_NULL_IN_ARRAY_CONSTRAINT,
                    ));
                }
                pending.extend(items.iter());
            }
            _ => {}
        }
    }
    None
}

/// `patch` applied to `stored` as a JSON merge patch (RFC 7396): the settings an entry
/// holds after an update that carried `patch`, or `None` when it holds none afterwards.
///
/// "An omitted setting is unchanged, null removes a setting so it takes its default if it
/// has one, an object merges into a group's stored values, and any other value replaces the
/// stored one. An array replaces the whole stored array."
///
/// This is not the merge that computes the settings in FORCE
/// ([`super::effective_settings`]): that one lays what an entry stored over the defaults
/// the extension declares, where null is a value like any other. Here null is the patch's
/// own instruction to REMOVE, which is what makes the removed setting fall back to its
/// declared default on the next read.
///
/// The descent stops at [`super::MAX_SETTINGS_DEPTH`] — where the patch simply replaces
/// what it is applied to — so neither document can run the stack out.
pub fn merge_patched_settings(
    stored: Option<&::aws_smithy_types::Document>,
    patch: &::aws_smithy_types::Document,
) -> Option<::aws_smithy_types::Document> {
    let merged = merge_patch(stored, patch, 1)?;
    match &merged {
        // An entry whose last stored setting was removed stores no settings at all, rather
        // than an empty object: every setting it runs under is then the declared default.
        ::aws_smithy_types::Document::Object(members) if members.is_empty() => None,
        _ => Some(merged),
    }
}

/// [`merge_patched_settings`] at one level of the two documents, with `None` for a value the
/// patch removes.
fn merge_patch(
    stored: Option<&::aws_smithy_types::Document>,
    patch: &::aws_smithy_types::Document,
    depth: usize,
) -> Option<::aws_smithy_types::Document> {
    match patch {
        ::aws_smithy_types::Document::Null => None,
        ::aws_smithy_types::Document::Object(members) if depth <= super::MAX_SETTINGS_DEPTH => {
            let mut merged = match stored {
                Some(::aws_smithy_types::Document::Object(stored)) => stored.clone(),
                // A patch object applied to a value that is not an object replaces it, and
                // then merges into nothing.
                _ => Default::default(),
            };
            for (name, value) in members {
                match merge_patch(merged.get(name), value, depth + 1) {
                    Some(member) => merged.insert(name.clone(), member),
                    None => merged.remove(name),
                };
            }
            Some(::aws_smithy_types::Document::Object(merged))
        }
        _ => Some(patch.clone()),
    }
}

#[cfg(test)]
mod tests {
    use ::aws_smithy_types::Document;

    use super::*;

    /// A document from its JSON text, so a case reads as the body a caller sends.
    fn document(json: &str) -> Document {
        serde_json::from_str::<serde_json::Value>(json)
            .map(convert)
            .expect("a well-formed case document")
    }

    /// One `serde_json` value as the modelled `Settings` document.
    fn convert(value: serde_json::Value) -> Document {
        match value {
            serde_json::Value::Null => Document::Null,
            serde_json::Value::Bool(value) => Document::Bool(value),
            serde_json::Value::Number(value) => Document::Number(
                ::aws_smithy_types::Number::Float(value.as_f64().unwrap_or_default()),
            ),
            serde_json::Value::String(value) => Document::String(value),
            serde_json::Value::Array(items) => {
                Document::Array(items.into_iter().map(convert).collect())
            }
            serde_json::Value::Object(members) => Document::Object(
                members
                    .into_iter()
                    .map(|(name, value)| (name, convert(value)))
                    .collect(),
            ),
        }
    }

    /// What a merge patch does to the settings an entry stores, over the forms RFC 7396
    /// distinguishes.
    #[test]
    fn a_merge_patch_changes_only_what_it_names() {
        // (case, what the entry stored, the patch, what it stores afterwards)
        let rows: &[(&str, &str, &str, &str)] = &[
            (
                "a member the patch does not name is unchanged",
                r#"{"region":"us-west-2","retries":3}"#,
                r#"{"retries":5}"#,
                r#"{"region":"us-west-2","retries":5}"#,
            ),
            (
                "a null removes the member it names",
                r#"{"region":"us-west-2","retries":3}"#,
                r#"{"retries":null}"#,
                r#"{"region":"us-west-2"}"#,
            ),
            (
                "a null naming no stored member removes nothing",
                r#"{"region":"us-west-2"}"#,
                r#"{"retries":null}"#,
                r#"{"region":"us-west-2"}"#,
            ),
            (
                "an object merges into a group's stored values",
                r#"{"cache":{"ttl":60,"size":10}}"#,
                r#"{"cache":{"ttl":120}}"#,
                r#"{"cache":{"ttl":120,"size":10}}"#,
            ),
            (
                "an array replaces the whole stored array",
                r#"{"hosts":["a","b","c"]}"#,
                r#"{"hosts":["z"]}"#,
                r#"{"hosts":["z"]}"#,
            ),
            (
                "a scalar replaces a stored object",
                r#"{"cache":{"ttl":60}}"#,
                r#"{"cache":"off"}"#,
                r#"{"cache":"off"}"#,
            ),
            (
                "a member the entry never held is added",
                r#"{"region":"us-west-2"}"#,
                r#"{"retries":1}"#,
                r#"{"region":"us-west-2","retries":1}"#,
            ),
        ];
        for (case, stored, patch, expected) in rows {
            let actual = merge_patched_settings(Some(&document(stored)), &document(patch));
            assert_eq!(
                actual,
                Some(document(expected)),
                "case {case:?}: got {actual:?}"
            );
        }

        // The whole document, and the last setting in it, are removable: an entry that
        // holds no setting at all runs entirely on the declared defaults.
        for (case, stored, patch) in [
            ("every stored setting removed", r#"{"retries":3}"#, r#"{"retries":null}"#),
            ("the document itself removed", r#"{"retries":3}"#, "null"),
        ] {
            let actual = merge_patched_settings(Some(&document(stored)), &document(patch));
            assert_eq!(actual, None, "case {case:?}: got {actual:?}");
        }
    }

    /// Which patch carries a null an array has no member path to name.
    #[test]
    fn a_null_inside_an_array_is_refused() {
        // (case, the patch, whether it is refused)
        let rows: &[(&str, &str, bool)] = &[
            ("a null member, which removes a setting", r#"{"retries":null}"#, false),
            ("a null inside a top-level array", r#"{"hosts":["a",null]}"#, true),
            (
                "a null inside an array nested in a group",
                r#"{"cache":{"hosts":[null]}}"#,
                true,
            ),
            ("an array of values", r#"{"hosts":["a","b"]}"#, false),
            ("a null inside an object inside an array", r#"{"hosts":[{"a":null}]}"#, false),
        ];
        for (case, patch, refused) in rows {
            let actual = settings_null_inside_array(Some(&document(patch)));
            assert_eq!(
                actual.is_some(),
                *refused,
                "case {case:?}: got {actual:?}"
            );
        }
        assert!(
            settings_null_inside_array(None).is_none(),
            "a request that carries no patch carries no null"
        );
    }

    /// One setting as a release declares it, named by its id.
    fn setting(id: &str, definition: SettingDefinition) -> Setting {
        Setting {
            id: id.to_string(),
            display_name: id.to_string(),
            description: format!("The {id} setting."),
            required: Some(false),
            active_when: None,
            definition,
        }
    }

    /// A string definition with no bound at all, which the rows below narrow.
    fn string_setting() -> StringSetting {
        StringSetting {
            default: None,
            format: None,
            pattern: None,
            r#enum: None,
            min_length: None,
            max_length: None,
        }
    }

    /// A release declaring one setting per constraint KIND a definition can state: a
    /// two-ended interval on a whole number and on a fractional one, each one-sided interval,
    /// a length, a pattern, a declared value set, an array with its own item definition, and a
    /// group holding a setting of its own.
    ///
    /// Built here rather than taken from the seeded catalog: what the catalog publishes today
    /// is one set of bounds, and the rule holds for whatever a release declares.
    fn release_declaring_every_constraint_kind() -> ExtensionVersion {
        ExtensionVersion {
            version: "1.0.0".to_string(),
            overview: None,
            documentation_link: None,
            release_notes: None,
            released_at_millis: 0,
            configuration: Some(ExtensionConfiguration {
                settings: Some(vec![
                    setting(
                        "idleSeconds",
                        SettingDefinition::Integer(IntegerSetting {
                            default: None,
                            min: Some(0),
                            max: Some(900),
                        }),
                    ),
                    setting(
                        "sampleRate",
                        SettingDefinition::Float(FloatSetting {
                            default: None,
                            min: Some(0.5),
                            max: Some(2.5),
                        }),
                    ),
                    setting(
                        "retryCount",
                        SettingDefinition::Integer(IntegerSetting {
                            default: None,
                            min: Some(1),
                            max: None,
                        }),
                    ),
                    setting(
                        "budgetUnits",
                        SettingDefinition::Integer(IntegerSetting {
                            default: None,
                            min: None,
                            max: Some(100),
                        }),
                    ),
                    setting(
                        "labelText",
                        SettingDefinition::String(StringSetting {
                            pattern: Some("^[a-z]+$".to_string()),
                            min_length: Some(2),
                            max_length: Some(8),
                            ..string_setting()
                        }),
                    ),
                    setting(
                        "modeName",
                        SettingDefinition::String(StringSetting {
                            r#enum: Some(vec!["fast".to_string(), "slow".to_string()]),
                            ..string_setting()
                        }),
                    ),
                    setting(
                        "hostNames",
                        SettingDefinition::Array(Box::new(ArraySetting {
                            min_length: Some(1),
                            max_length: Some(2),
                            item_definition: Box::new(SettingDefinition::String(StringSetting {
                                min_length: Some(1),
                                max_length: Some(4),
                                ..string_setting()
                            })),
                        })),
                    ),
                    setting(
                        "groupBlock",
                        SettingDefinition::Group(GroupSetting {
                            settings: vec![setting(
                                "innerCount",
                                SettingDefinition::Integer(IntegerSetting {
                                    default: None,
                                    min: Some(0),
                                    max: Some(10),
                                }),
                            )],
                            capabilities: None,
                        }),
                    ),
                ]),
                capabilities: None,
                interfaces: None,
            }),
        }
    }

    /// What one refusal reports about the value it refused.
    #[derive(Debug, PartialEq, Eq)]
    struct Reported {
        /// "The path of the field that failed validation, with nested members joined by
        /// dots."
        field: Option<String>,
        /// "The reason why the field's value is invalid."
        constraint: Option<String>,
        /// "The value the constraint evaluated."
        value: Option<String>,
    }

    /// The one `fieldConstraint` `refusal` reports.
    fn reported(refusal: &ValidationException) -> Reported {
        match refusal.errors.as_deref() {
            Some([ValidationError::fieldConstraint(reported)]) => Reported {
                field: reported.field.clone(),
                constraint: reported.constraint.clone(),
                value: reported.value.clone(),
            },
            other => panic!("expected one fieldConstraint, got {other:?}"),
        }
    }

    /// The refusal a row expects, written as a caller reads it.
    fn refused(field: &str, constraint: &str, value: Option<&str>) -> Option<Reported> {
        Some(Reported {
            field: Some(field.to_string()),
            constraint: Some(constraint.to_string()),
            value: value.map(str::to_string),
        })
    }

    /// A submitted setting value that breaks its published definition is refused naming the
    /// setting's dotted path, the requirement it broke, and "The value the constraint
    /// evaluated: the field's value, or its length when the constraint is len" — with a
    /// bounded numeric interval written `between(min,max)`.
    #[test]
    fn a_refused_setting_reports_its_constraint_and_the_value_it_evaluated() {
        let release = release_declaring_every_constraint_kind();
        // (case, the settings the request carries, what the refusal reports about the value)
        let rows = [
            ("a whole number at the declared maximum", r#"{"idleSeconds":900}"#, None),
            ("a whole number at the declared minimum", r#"{"idleSeconds":0}"#, None),
            (
                "a whole number one past the declared maximum",
                r#"{"idleSeconds":901}"#,
                refused("settings.idleSeconds", "between(0,900)", Some("901")),
            ),
            (
                "a whole number one below the declared minimum",
                r#"{"idleSeconds":-1}"#,
                refused("settings.idleSeconds", "between(0,900)", Some("-1")),
            ),
            ("a fraction at the declared minimum", r#"{"sampleRate":0.5}"#, None),
            (
                "a fraction past the declared maximum",
                r#"{"sampleRate":2.75}"#,
                refused("settings.sampleRate", "between(0.5,2.5)", Some("2.75")),
            ),
            (
                "a value below a one-sided minimum",
                r#"{"retryCount":0}"#,
                refused("settings.retryCount", "min(1)", Some("0")),
            ),
            (
                "a value past a one-sided maximum",
                r#"{"budgetUnits":101}"#,
                refused("settings.budgetUnits", "max(100)", Some("101")),
            ),
            (
                "a string past its declared length, which reports the length it counted",
                r#"{"labelText":"abcdefghi"}"#,
                refused("settings.labelText", "len(2,8)", Some("9")),
            ),
            (
                "a string outside its declared pattern",
                r#"{"labelText":"ABCD"}"#,
                refused("settings.labelText", "regexp(^[a-z]+$)", Some("ABCD")),
            ),
            (
                "a value outside the declared value set",
                r#"{"modeName":"slower"}"#,
                refused("settings.modeName", "enum(fast,slow)", Some("slower")),
            ),
            (
                "a string where a whole number is declared",
                r#"{"idleSeconds":"none"}"#,
                refused("settings.idleSeconds", "must be a whole number", Some("none")),
            ),
            (
                "a boolean where a whole number is declared",
                r#"{"idleSeconds":true}"#,
                refused("settings.idleSeconds", "must be a whole number", Some("true")),
            ),
            (
                // An object is no single value, so there is none for the refusal to report.
                "an object where a string is declared",
                r#"{"labelText":{"inner":"value"}}"#,
                refused("settings.labelText", "must be a string", None),
            ),
            (
                "an array holding more items than declared",
                r#"{"hostNames":["a","b","c"]}"#,
                refused("settings.hostNames", "len(1,2)", Some("3")),
            ),
            (
                "an item outside the item definition's length",
                r#"{"hostNames":["abcde"]}"#,
                refused("settings.hostNames[0]", "len(1,4)", Some("5")),
            ),
            (
                "a group member outside its own interval",
                r#"{"groupBlock":{"innerCount":11}}"#,
                refused("settings.groupBlock.innerCount", "between(0,10)", Some("11")),
            ),
            (
                "a null, which asks for the setting's default",
                r#"{"idleSeconds":null}"#,
                None,
            ),
            (
                "values every declared definition admits",
                r#"{"idleSeconds":60,"sampleRate":1.25,"retryCount":3,"budgetUnits":0,
                    "labelText":"ok","modeName":"slow","hostNames":["a"],
                    "groupBlock":{"innerCount":10}}"#,
                None,
            ),
        ];
        for (case, settings, expected) in rows {
            let refusal = setting_value_refusal(&release, Some(&document(settings)));
            match expected {
                None => assert!(
                    refusal.is_none(),
                    "case {case:?}: expected the value to be admitted, got {refusal:?}"
                ),
                Some(expected) => {
                    let refusal = refusal
                        .unwrap_or_else(|| panic!("case {case:?}: expected a refusal, got none"));
                    let actual = reported(&refusal);
                    assert_eq!(actual, expected, "case {case:?}: got {actual:?}");
                }
            }
        }
    }
}
