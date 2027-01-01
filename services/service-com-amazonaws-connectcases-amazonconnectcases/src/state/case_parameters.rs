// SPDX-License-Identifier: CC0-1.0

//! The case parameters a request may set BESIDE its `fields` list.
//!
//! `CreateCase` and `UpdateCase` each take `title`, `status` and `customerId`
//! as parameters of their own as well as through `fields`: "You can set the
//! title here or as the `title` field in `fields`, but not both"
//! (`smithy_query(query="shape", shape="CreateCaseRequest")`, member `title`),
//! and the same sentence is written for `status` and for `customerId`.
//!
//! A case holds ONE set of field values, keyed by field id, so a parameter is a
//! second way of writing the system field of that name: it is folded into the
//! request's resolved field values here, and every rule the write paths apply
//! next — the mandatory fields of a create, a template's `requiredFields`, the
//! declared type of each field — is then applied to the whole set, whichever
//! way each value was written.

use super::*;

/// The reserved system field each top-level case parameter writes a value for,
/// as `(parameter, fieldId)`. Each id is one of [`RESERVED_SYSTEM_FIELDS`], so
/// the value is type-checked against that field's declared type exactly as a
/// value written through `fields` is.
pub const CASE_PARAMETER_FIELDS: &[(&str, &str)] = &[
    ("title", "title"),
    ("status", "status"),
    ("customerId", "customer_id"),
];

/// `values` with the request's top-level case parameters folded in, in the
/// order [`CASE_PARAMETER_FIELDS`] declares them, or the modelled 400 for a
/// request that sets one of them BOTH ways.
///
/// `member` is the request member the field values arrived in, so the refusal
/// names what a client has to fix. A parameter the request leaves out writes
/// nothing: an update that names only a title changes only the title, and the
/// values the case already holds for the other fields stay as they are.
pub fn with_case_parameters(
    member: &str,
    mut values: Vec<ResolvedFieldValue>,
    parameters: [Option<String>; 3],
) -> Result<Vec<ResolvedFieldValue>, ValidationException> {
    for ((parameter, field_id), written) in CASE_PARAMETER_FIELDS.iter().zip(parameters) {
        let Some(written) = written else {
            continue;
        };
        if values.iter().any(|value| value.id == *field_id) {
            return Err(ValidationException {
                message: format!(
                    "{parameter} is set both as a request parameter and as the {field_id} field \
                     of {member}; set it in one of them, not both."
                ),
            });
        }
        values.push(ResolvedFieldValue {
            id: (*field_id).to_string(),
            value: FieldValueUnion::stringValue(written),
        });
    }
    Ok(values)
}

/// The ARN namespace a Customer Profiles profile is addressed under, as the
/// documented form of a `customer_id` value spells it: "you must provide the
/// full customer profile ARN in this format:
/// `arn:aws:profile:<region>:<account id>:domains/<profiles domain name>/profiles/<profile ID>`"
/// (`smithy_query(query="doc", shape="CreateCase")`).
const CUSTOMER_PROFILE_VENDOR: &str = "profile";

/// The first segment of that ARN's resource: the Customer Profiles domain the
/// profile belongs to.
const CUSTOMER_PROFILE_DOMAINS: &str = "domains";

/// The segment addressing the profile itself within that domain.
const CUSTOMER_PROFILE_PROFILES: &str = "profiles";

/// Whether `value` is the full customer profile ARN a `customer_id` value has to
/// be: an ARN of the Customer Profiles namespace whose resource addresses one
/// profile of one profiles domain.
///
/// The ARN is read through the one parse every service of this tree reads one
/// with ([`::service_common::arn`]), so what counts as an ARN here is what
/// counts as one everywhere else; the form its resource takes is this field's
/// own documented one.
pub fn is_customer_profile_arn(value: &str) -> bool {
    let Some(arn) = ::service_common::arn::parse(value) else {
        return false;
    };
    if arn.vendor != CUSTOMER_PROFILE_VENDOR {
        return false;
    }
    let mut segments = arn.resource.split('/');
    matches!(
        (
            segments.next(),
            segments.next(),
            segments.next(),
            segments.next(),
            segments.next(),
        ),
        (
            Some(CUSTOMER_PROFILE_DOMAINS),
            Some(profiles_domain),
            Some(CUSTOMER_PROFILE_PROFILES),
            Some(profile),
            None,
        ) if !profiles_domain.is_empty() && !profile.is_empty()
    )
}

/// The sentence a write is refused with for a value that is not a valid value of
/// the field it writes: the fixed text and the field id the value was written
/// against, which is what tells a client which of the values it sent to fix.
pub fn invalid_field_value(field_id: &str) -> String {
    format!("Invalid value for field: {field_id}.")
}

/// The first field among `written` whose value is not a valid value OF THAT
/// FIELD, or `None` when every value is one the field accepts.
///
/// A field's declared `FieldType` says which union variant its values take,
/// which [`Domain::mismatched_field_value`] holds every write to; this is the
/// other half — the values of the declared type that the FIELD still does not
/// accept. Today that is the case's customer reference, whose values the service
/// documents as the full profile ARN of a Customer Profiles profile
/// ([`is_customer_profile_arn`]) and nothing else; every other field accepts
/// every value of its declared type, so a write against one is not judged here.
pub fn invalidly_written_field<'a, I>(written: I) -> Option<String>
where
    I: IntoIterator<Item = (&'a str, &'a FieldValueUnion)>,
{
    written.into_iter().find_map(|(field_id, value)| {
        (field_id == CASE_CUSTOMER_FIELD_ID && !customer_reference_is_valid(value))
            .then(|| field_id.to_string())
    })
}

/// Whether one value written for the case's customer reference is a valid value
/// of that field. The union's own empty member is how a field is cleared rather
/// than a reference to a profile, so it names none and is accepted; a value of
/// any other variant is not a value of the field's declared `Text` type at all,
/// which the type check every write path applies refuses in its own words.
fn customer_reference_is_valid(value: &FieldValueUnion) -> bool {
    match value {
        FieldValueUnion::stringValue(text) => is_customer_profile_arn(text),
        _ => true,
    }
}
