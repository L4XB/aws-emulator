// SPDX-License-Identifier: CC0-1.0

//! The PARAMETER TYPE slice of a pipeline definition: the declared type of each parameter
//! the definition names, whether a value can be read as that type, and the sentences
//! SageMaker refuses an unreadable one with.
//!
//! A pipeline parameter is declared with a `Type`, and both the default the definition
//! writes and the value a start call assigns are held to it: SageMaker type-checks the
//! definition when the pipeline is written and the overrides when a run is started, so a
//! value that is not of the declared type is refused rather than coerced at run time. The
//! two readings share one compatibility rule ([`pipeline_parameter_value_is_compatible`]),
//! so what a definition may DECLARE and what a start may ASSIGN cannot disagree.

use super::*;

/// The `Type` a pipeline definition's parameter may declare, as the SageMaker Python SDK
/// serialises its parameter classes: `ParameterString`, `ParameterInteger`,
/// `ParameterFloat` and `ParameterBoolean`, which a definition's `Parameters` entries carry
/// under this key beside `Name` and `DefaultValue`.
///
/// A definition naming any other type declares a parameter this reading cannot judge the
/// values of, so neither its default nor an assignment to it is type-checked: the catalog
/// is what the rule applies to, not a vocabulary this service refuses outside of.
pub const PIPELINE_PARAMETER_TYPE_STRING: &str = "String";
/// See [`PIPELINE_PARAMETER_TYPE_STRING`]: a parameter whose values are whole numbers.
pub const PIPELINE_PARAMETER_TYPE_INTEGER: &str = "Integer";
/// See [`PIPELINE_PARAMETER_TYPE_STRING`]: a parameter whose values are real numbers.
pub const PIPELINE_PARAMETER_TYPE_FLOAT: &str = "Float";
/// See [`PIPELINE_PARAMETER_TYPE_STRING`]: a parameter whose values are `true` or `false`.
pub const PIPELINE_PARAMETER_TYPE_BOOLEAN: &str = "Boolean";

/// One parameter a pipeline definition declares, as the document wrote it: the name it is
/// assigned values by, the `Type` those values are held to, and the default a run that
/// assigns none takes.
#[derive(Debug, Clone, PartialEq)]
pub struct PipelineParameterDeclaration {
    pub name: String,
    /// The declared `Type`, or `None` for an entry that declares none — a parameter whose
    /// values nothing can be held to.
    pub parameter_type: Option<String>,
    /// The `DefaultValue` as JSON, or `None` for a parameter declared without one.
    pub default_value: Option<::serde_json::Value>,
}

/// Every parameter a pipeline definition declares, in declaration order.
///
/// The one reading of a `Parameters` entry's own members: the type check of a definition
/// ([`pipeline_definition_parameter_default_violation`]) and the type check of a start
/// call's overrides ([`incompatible_pipeline_parameter_assignments`]) both read it, so the
/// two cannot disagree about what a definition declared.
#[must_use]
pub fn pipeline_definition_parameter_declarations(
    definition: &str,
) -> Vec<PipelineParameterDeclaration> {
    let Ok(parsed) = ::serde_json::from_str::<::serde_json::Value>(definition) else {
        return Vec::new();
    };
    parsed
        .get("Parameters")
        .and_then(::serde_json::Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    let name = entry.get("Name").and_then(::serde_json::Value::as_str)?;
                    Some(PipelineParameterDeclaration {
                        name: name.to_string(),
                        parameter_type: entry
                            .get("Type")
                            .and_then(::serde_json::Value::as_str)
                            .map(str::to_string),
                        default_value: entry.get("DefaultValue").cloned(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Whether `value` can be read as a value of the declared type `parameter_type`.
///
/// One rule for both readings of a parameter value, and so for both the JSON a definition
/// writes a `DefaultValue` as and the text a start call assigns (`Parameter$Value` is
/// modelled as text whatever the parameter's declared type): a value is of the type when it
/// IS a JSON value of that kind, or when it is text that spells one. So `2` and `"2"` are
/// both integers and `"three"` is none, which is what lets one rule hold a definition's
/// default and a run's override to the same declaration.
///
/// A type outside the catalog this module names admits every value: nothing here knows what
/// its values look like, so no value is refused on its account.
#[must_use]
pub fn pipeline_parameter_value_is_compatible(
    parameter_type: &str,
    value: &::serde_json::Value,
) -> bool {
    match parameter_type {
        PIPELINE_PARAMETER_TYPE_STRING => value.is_string(),
        PIPELINE_PARAMETER_TYPE_INTEGER => match value {
            // A JSON number is an integer only where it spells a whole number: `2.5` is a
            // value of the float type, not of this one.
            ::serde_json::Value::Number(number) => number.is_i64() || number.is_u64(),
            ::serde_json::Value::String(text) => text.trim().parse::<i64>().is_ok(),
            _ => false,
        },
        PIPELINE_PARAMETER_TYPE_FLOAT => match value {
            ::serde_json::Value::Number(_) => true,
            ::serde_json::Value::String(text) => text.trim().parse::<f64>().is_ok(),
            _ => false,
        },
        PIPELINE_PARAMETER_TYPE_BOOLEAN => match value {
            ::serde_json::Value::Bool(_) => true,
            ::serde_json::Value::String(text) => text.trim().parse::<bool>().is_ok(),
            _ => false,
        },
        _ => true,
    }
}

/// How SageMaker diagnoses a `DefaultValue` that is not a value of the parameter's declared
/// type: the parameter's NAME in the brackets the service quotes one in, with everything
/// else fixed text.
///
/// The defect is the pair of a declaration, so the sentence states which parameter the
/// caller has to correct and nothing of the value it wrote — a caller reads the value it
/// sent back off its own request.
#[must_use]
pub fn parameter_default_value_is_invalid(parameter: &str) -> String {
    format!("Parameter Default Value for Parameter Name [{parameter}] is invalid.")
}

/// Why SageMaker refuses this definition's `Parameters`, or `None` when every declared
/// default is a value of its parameter's declared type.
///
/// The type check a pipeline is WRITTEN with: a definition whose default cannot be read as
/// its declared type names a parameter no run could resolve, so it is refused before
/// anything is persisted rather than coerced when a step reads it. Parameters are judged in
/// declaration order, so the refusal names the first one that is wrong.
#[must_use]
pub fn pipeline_definition_parameter_default_violation(definition: &str) -> Option<String> {
    pipeline_definition_parameter_declarations(definition)
        .into_iter()
        .find_map(|declared| {
            let parameter_type = declared.parameter_type?;
            let default = declared.default_value?;
            (!pipeline_parameter_value_is_compatible(&parameter_type, &default))
                .then(|| parameter_default_value_is_invalid(&declared.name))
        })
}

/// How SageMaker opens the refusal of a start call's `PipelineParameters`: the one sentence
/// every per-parameter diagnosis below is appended to, so a caller reads one refusal for
/// everything wrong with the values it assigned.
const PIPELINE_PARAMETERS_INVALID: &str =
    "Encountered errors when validating the provided pipeline parameters. ";

/// How SageMaker diagnoses one assigned value that is not a value of the parameter's
/// declared type: the parameter, its declared `Type` and the value the request assigned,
/// each quoted, with everything else fixed text.
///
/// The sentence ends with its own trailing space, because diagnoses are run together after
/// [`PIPELINE_PARAMETERS_INVALID`].
fn pipeline_parameter_has_incompatible_value(
    parameter: &str,
    parameter_type: &str,
    value: &str,
) -> String {
    format!(
        "Parameter '{parameter}' has type '{parameter_type}' but was provided with an \
         incompatible value of '{value}'. "
    )
}

/// How SageMaker lists the assignments naming parameters the definition does not declare:
/// ONE sentence carrying every one of them, each rendered as the `Parameter(name=…,
/// value=…)` element the service lists them as, so a caller repairing its parameter set is
/// told about all of them at once rather than one at a time.
///
/// The sentence ends with its own trailing space, because diagnoses are run together after
/// [`PIPELINE_PARAMETERS_INVALID`].
fn pipeline_parameters_not_in_the_definition(undeclared: &[&Parameter]) -> String {
    let listed: Vec<String> = undeclared
        .iter()
        .map(|parameter| {
            format!(
                "Parameter(name={}, value={})",
                parameter.name, parameter.value
            )
        })
        .collect();
    format!(
        "The following provided parameters are not present in the pipeline definition: [{}]. ",
        listed.join(", ")
    )
}

/// Why SageMaker refuses the values `assigned` for the parameters `definition` declares, or
/// `None` when every one of them names a declared parameter and is a value of its declared
/// type.
///
/// The check a run is STARTED with, as ONE refusal: `Parameter$Name`'s doc — "this parameter
/// name must match a named parameter in the pipeline definition" — and the declared `Type`
/// each matching value is read as. Both are judged against the very declarations the stored
/// definition wrote, so a run cannot begin with a parameter no step could resolve, and the
/// caller is told everything wrong with the set it assigned: the assignments naming nothing
/// declared, then the values that cannot be read as the type their parameter declares, in
/// the order the request assigned them.
#[must_use]
pub fn pipeline_parameter_assignment_violation(
    definition: &str,
    assigned: &[Parameter],
) -> Option<String> {
    let declared: BTreeMap<String, Option<String>> =
        pipeline_definition_parameter_declarations(definition)
            .into_iter()
            .map(|declaration| (declaration.name, declaration.parameter_type))
            .collect();
    let mut undeclared: Vec<&Parameter> = Vec::new();
    let mut mistyped = String::new();
    for parameter in assigned {
        let Some(parameter_type) = declared.get(&parameter.name) else {
            undeclared.push(parameter);
            continue;
        };
        let Some(parameter_type) = parameter_type else {
            continue;
        };
        let value = ::serde_json::Value::String(parameter.value.clone());
        if !pipeline_parameter_value_is_compatible(parameter_type, &value) {
            mistyped.push_str(&pipeline_parameter_has_incompatible_value(
                &parameter.name,
                parameter_type,
                &parameter.value,
            ));
        }
    }
    let diagnosis = match undeclared.is_empty() {
        true => mistyped,
        false => format!(
            "{}{mistyped}",
            pipeline_parameters_not_in_the_definition(&undeclared)
        ),
    };
    (!diagnosis.is_empty()).then(|| format!("{PIPELINE_PARAMETERS_INVALID}{diagnosis}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One case of the assignment table: its name, the `(name, value)` pairs the start
    /// assigned, the pairs the refusal must list as undeclared, and the
    /// `(name, type, value)` triples it must quote as unreadable.
    type AssignmentCase = (
        &'static str,
        Vec<(&'static str, &'static str)>,
        Vec<(&'static str, &'static str)>,
        Vec<(&'static str, &'static str, &'static str)>,
    );

    /// A definition declaring `parameters`, as a `Parameters` list.
    fn definition(parameters: ::serde_json::Value) -> String {
        ::serde_json::json!({
            "Version": "2020-12-01",
            "Metadata": {},
            "Parameters": parameters,
            "Steps": [{ "Name": "Only", "Type": "Training" }],
        })
        .to_string()
    }

    /// RULE: a declared default is refused unless it can be read as the parameter's
    /// declared type, and the refusal names that parameter.
    #[test]
    fn a_declared_default_is_held_to_its_declared_type() {
        // Rows span the catalog of declared types, both forms a value arrives in (a JSON
        // value of the type and text spelling one), a type outside the catalog, a
        // declaration without a default and one without a type.
        let cases: [(&str, ::serde_json::Value, Option<&str>); 14] = [
            ("integer-as-a-number", ::serde_json::json!([{ "Name": "Rounds", "Type": "Integer", "DefaultValue": 2 }]), None),
            ("integer-as-text", ::serde_json::json!([{ "Name": "Rounds", "Type": "Integer", "DefaultValue": "2" }]), None),
            ("integer-as-a-word", ::serde_json::json!([{ "Name": "ShardCount", "Type": "Integer", "DefaultValue": "three" }]), Some("ShardCount")),
            ("integer-with-a-fraction", ::serde_json::json!([{ "Name": "Rounds", "Type": "Integer", "DefaultValue": 2.5 }]), Some("Rounds")),
            ("float-as-a-number", ::serde_json::json!([{ "Name": "Ratio", "Type": "Float", "DefaultValue": 0.5 }]), None),
            ("float-as-text", ::serde_json::json!([{ "Name": "Ratio", "Type": "Float", "DefaultValue": "0.5" }]), None),
            ("float-as-a-word", ::serde_json::json!([{ "Name": "Ratio", "Type": "Float", "DefaultValue": "half" }]), Some("Ratio")),
            ("boolean-as-a-bool", ::serde_json::json!([{ "Name": "Enabled", "Type": "Boolean", "DefaultValue": true }]), None),
            ("boolean-as-text", ::serde_json::json!([{ "Name": "Enabled", "Type": "Boolean", "DefaultValue": "false" }]), None),
            ("boolean-as-a-number", ::serde_json::json!([{ "Name": "Enabled", "Type": "Boolean", "DefaultValue": 1 }]), Some("Enabled")),
            ("string-as-text", ::serde_json::json!([{ "Name": "Text", "Type": "String", "DefaultValue": "alpha" }]), None),
            ("string-as-a-number", ::serde_json::json!([{ "Name": "Text", "Type": "String", "DefaultValue": 7 }]), Some("Text")),
            ("declared-without-a-default", ::serde_json::json!([{ "Name": "Rounds", "Type": "Integer" }]), None),
            ("a-type-outside-the-catalog", ::serde_json::json!([{ "Name": "Odd", "Type": "Duration", "DefaultValue": "PT1S" }]), None),
        ];

        for (case, parameters, expected) in cases {
            let violation = pipeline_definition_parameter_default_violation(&definition(parameters));
            let expected = expected.map(parameter_default_value_is_invalid);
            assert_eq!(
                violation, expected,
                "case {case}: expected {expected:?}, got {violation:?}"
            );
        }
    }

    /// RULE: an assignment is refused unless it names a parameter the definition declares and
    /// its value can be read as that parameter's declared type; the refusal lists every
    /// undeclared assignment and then every unreadable value, as sent.
    #[test]
    fn an_assignment_is_held_to_the_definitions_declarations() {
        let declared = definition(::serde_json::json!([
            { "Name": "Rounds", "Type": "Integer", "DefaultValue": 2 },
            { "Name": "Ratio", "Type": "Float", "DefaultValue": 0.5 },
            { "Name": "Enabled", "Type": "Boolean", "DefaultValue": true },
            { "Name": "Text", "Type": "String", "DefaultValue": "alpha" },
            { "Name": "Untyped" },
        ]));
        // Rows differ along the declared type, the value assigned, how many assignments are
        // wrong, whether the name is declared at all, and whether both defects are present.
        let cases: [AssignmentCase; 10] = [
            ("every-assignment-readable", vec![("Rounds", "11"), ("Ratio", "0.25"), ("Enabled", "false"), ("Text", "beta")], vec![], vec![]),
            ("an-integer-given-a-word", vec![("Rounds", "three")], vec![], vec![("Rounds", "Integer", "three")]),
            ("an-integer-given-a-fraction", vec![("Rounds", "1.5")], vec![], vec![("Rounds", "Integer", "1.5")]),
            ("a-float-given-a-word", vec![("Ratio", "half")], vec![], vec![("Ratio", "Float", "half")]),
            ("a-boolean-given-a-number", vec![("Enabled", "1")], vec![], vec![("Enabled", "Boolean", "1")]),
            ("a-string-takes-any-text", vec![("Text", "17")], vec![], vec![]),
            ("a-parameter-declared-without-a-type", vec![("Untyped", "anything")], vec![], vec![]),
            ("two-wrong-assignments", vec![("Rounds", "x"), ("Ratio", "y")], vec![], vec![("Rounds", "Integer", "x"), ("Ratio", "Float", "y")]),
            ("two-undeclared-names", vec![("Epochs", "3"), ("Knob", "on")], vec![("Epochs", "3"), ("Knob", "on")], vec![]),
            ("an-undeclared-name-and-an-unreadable-value", vec![("Epochs", "3"), ("Rounds", "x")], vec![("Epochs", "3")], vec![("Rounds", "Integer", "x")]),
        ];

        for (case, assigned, expected_undeclared, expected_mistyped) in cases {
            let assigned: Vec<Parameter> = assigned
                .into_iter()
                .map(|(name, value)| Parameter {
                    name: name.to_string(),
                    value: value.to_string(),
                })
                .collect();
            let refusal = pipeline_parameter_assignment_violation(&declared, &assigned);
            let expected = (!expected_undeclared.is_empty() || !expected_mistyped.is_empty())
                .then(|| {
                    let mut rendered = PIPELINE_PARAMETERS_INVALID.to_string();
                    if !expected_undeclared.is_empty() {
                        let listed: Vec<Parameter> = expected_undeclared
                            .iter()
                            .map(|(name, value)| Parameter {
                                name: (*name).to_string(),
                                value: (*value).to_string(),
                            })
                            .collect();
                        let listed: Vec<&Parameter> = listed.iter().collect();
                        rendered.push_str(&pipeline_parameters_not_in_the_definition(&listed));
                    }
                    for (name, parameter_type, value) in &expected_mistyped {
                        rendered.push_str(&pipeline_parameter_has_incompatible_value(
                            name,
                            parameter_type,
                            value,
                        ));
                    }
                    rendered
                });
            assert_eq!(
                refusal, expected,
                "case {case}: expected {expected:?}, got {refusal:?}"
            );
        }
    }
}
