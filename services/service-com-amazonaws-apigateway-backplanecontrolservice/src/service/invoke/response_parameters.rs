// SPDX-License-Identifier: CC0-1.0

//! The `responseParameters` of an integration response, resolved onto the HEADERS the call
//! answers with.
//!
//! One concern, in one place: which declared headers an answer carries
//! ([`mapped_response_headers`]), what one mapping expression resolves to for this call
//! ([`mapped_response_value`]) and what a JSON expression over the backend's own payload names
//! ([`integration_body_value`]). The serving above decides WHICH integration response was
//! selected; this is where that response's mappings become header values.

use super::*;

/// The response headers the call answers with: API Gateway returns only the headers the
/// METHOD response declares, mapped as the INTEGRATION response says.
///
/// Each mapping is resolved from the SOURCE it names ([`mapped_response_value`]): the
/// literal of a static value, a header or a JSON value of what the integration answered,
/// one `$context` value of this call, or one variable of the invoked stage. A mapping
/// whose source carries nothing maps nothing, and the header is then not sent at all —
/// there is no value for it to carry.
///
/// The answer's payload is read as a JSON document AT MOST ONCE per response, however many
/// mappings name a JSON expression over it: the work is then the payload's size plus one
/// lookup per mapping, rather than the PRODUCT of how large a backend's answer is and how
/// many mappings a developer stored.
pub(super) fn mapped_response_headers(
    method: Option<&MethodEntry>,
    selected: &GetIntegrationResponseOutput,
    status: u16,
    inputs: &TemplateInputs,
    answer: &IntegrationAnswer,
) -> BTreeMap<String, Vec<String>> {
    let declared = method
        .and_then(|method| method.method_responses.get(&status.to_string()))
        .and_then(|response| response.response_parameters.as_ref());
    let mut document: Option<::serde_json::Value> = None;
    let mut read_body = false;
    let mut mapped = BTreeMap::new();
    for (key, value) in selected.response_parameters.iter().flatten() {
        let Some(name) = key.strip_prefix(METHOD_RESPONSE_HEADER_PREFIX) else {
            continue;
        };
        if declared.is_none_or(|declared| !declared.contains_key(key)) {
            continue;
        }
        if !read_body
            && value.starts_with(crate::ops::put_integration_response::INTEGRATION_RESPONSE_BODY_PREFIX)
        {
            read_body = true;
            document = answer
                .payload
                .as_deref()
                .and_then(|payload| ::serde_json::from_slice(payload).ok());
        }
        if let Some(resolved) = mapped_response_value(value, inputs, answer, document.as_ref()) {
            // A mapping declares ONE value for the header, so the name carries exactly it.
            mapped.insert(name.to_string(), vec![resolved]);
        } else {
            // The source the mapping names carries no value for this call, so the header
            // is not sent — which is what AWS does, and is also what a mapping naming
            // something this emulator does not resolve looks like. Said once per such
            // mapping, so the two are told apart from the trace rather than from a
            // missing header.
            tracing::warn!(
                header = %name,
                mapping = %value,
                "the response parameter mapping resolves nothing for this call, so the \
                 header is not sent"
            );
        }
    }
    mapped
}

/// What one `responseParameters` mapping expression resolves to for this call, or `None`
/// when the source it names carries no value here (and when it is written in a form this
/// emulator does not read).
///
/// The forms are the ones the control plane accepts for the member
/// ([`crate::ops::put_integration_response::is_integration_response_mapping_value`]), so a
/// mapping a developer could store is a mapping this resolves: the one grammar is read in
/// one place on both sides.
///
/// `document` is what the integration answered, read as JSON once by the caller, or `None`
/// for an answer that is no JSON document (and for one nothing asked to read).
pub(super) fn mapped_response_value(
    value: &str,
    inputs: &TemplateInputs,
    answer: &IntegrationAnswer,
    document: Option<&::serde_json::Value>,
) -> Option<String> {
    use crate::ops::put_integration_response::{
        CONTEXT_MAPPING_PREFIX, INTEGRATION_RESPONSE_BODY_PREFIX,
        INTEGRATION_RESPONSE_HEADER_PREFIX, STAGE_VARIABLE_MAPPING_PREFIX,
    };

    if let Some(literal) = static_mapping_literal(value) {
        return Some(literal.to_string());
    }
    if let Some(name) = value.strip_prefix(INTEGRATION_RESPONSE_HEADER_PREFIX) {
        // A header name is compared case-insensitively, as the wire compares one, and the
        // FIRST value under it is what a single-valued mapping expression names.
        return answer
            .headers
            .iter()
            .find(|(held, _)| held.eq_ignore_ascii_case(name))
            .and_then(|(_, values)| values.first().cloned());
    }
    if let Some(expression) = value.strip_prefix(INTEGRATION_RESPONSE_BODY_PREFIX) {
        // A JSON expression naming no field of what the backend answered carries the EMPTY
        // value, so the header is SENT and carries nothing: the mapping named a source the
        // answer has, a field of it that this answer does not, which is a value of this call
        // rather than a mapping that resolves nothing.
        return Some(
            document
                .and_then(|document| integration_body_value(expression, document))
                .unwrap_or_default(),
        );
    }
    // The WHOLE body the backend answered, which the prefixed form above is the one-field
    // case of: the header carries that payload as the text it is, and nothing for an answer
    // that carried none.
    if value == crate::ops::put_integration_response::INTEGRATION_RESPONSE_BODY_SOURCE {
        return Some(
            answer
                .payload
                .as_deref()
                .map(|payload| String::from_utf8_lossy(payload).into_owned())
                .unwrap_or_default(),
        );
    }
    if let Some(variable) = value.strip_prefix(CONTEXT_MAPPING_PREFIX) {
        return inputs.context.get(variable).cloned();
    }
    if let Some(name) = value.strip_prefix(STAGE_VARIABLE_MAPPING_PREFIX) {
        return inputs.stage_variables.get(name).cloned();
    }
    None
}

/// The value the JSON expression `expression` names in `document` — what the integration
/// answered — as the header carries it, or `None` when it names no single value there.
///
/// `expression` is the member's own form, "a valid JSON expression without the `$`
/// prefix", so the `$` root is put back and the path is read through the shared bounded
/// reader of a JSON reference path — the same one a mapping template's `$input.json`
/// reference is applied through, so one caller-stored path is read one way. A string value
/// is the text itself; any other JSON value is its JSON rendering, which is what a header
/// can carry.
pub(super) fn integration_body_value(
    expression: &str,
    document: &::serde_json::Value,
) -> Option<String> {
    // A path naming an element of the root array opens with the index itself, so the root
    // is written without the member separator for it.
    let path = if expression.starts_with('[') {
        format!("${expression}")
    } else {
        format!("$.{expression}")
    };
    match ::service_common::json_reference_path::select(&path, document)? {
        ::serde_json::Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
    }
}
