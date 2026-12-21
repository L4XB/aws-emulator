// SPDX-License-Identifier: CC0-1.0

//! The checks over the FIELDS of a resource ARN.
//!
//! A `Resource`/`NotResource` entry is the full wildcard or an ARN, and an ARN lays its
//! fields out as `arn:<partition>:<service>:<region>:<account>:<resource>`. WHICH field is
//! wrong decides what the author has to change, so it decides the issue code too: a value
//! that is an ARN in every field but the required `arn` prefix is reported as that missing
//! prefix, an ARN whose account field is empty for a service whose resources an account
//! owns is reported as the missing account id, and a value that is not shaped like an ARN
//! at all is reported as not being a resource.
//!
//! Each of these is a grant that matches no request: IAM compares a request's resource ARN
//! against the entries a statement lists, and an entry naming a prefix no ARN carries, or
//! leaving out the account that owns the resource, matches none of them.
//!
//! The fields of a value that IS an ARN come from the workspace's one ARN parse
//! ([`service_common::arn::parse`]); what is read here is the value that is NOT one, which
//! that parse answers `None` for and no other service has to classify.

use super::*;

/// The prefix every ARN begins with, as its own field (the workspace's shared
/// [`service_common::arn::ARN_PREFIX`] carries the separator with it).
const ARN_PREFIX: &str = "arn";

// ---------------------------------------------------------------------------
// The issue codes these checks report, beside the parent module's `INVALID_ARN`.
// ---------------------------------------------------------------------------

/// A resource is an ARN in every field but the `arn` prefix it does not carry.
const INVALID_ARN_PREFIX: &str = "INVALID_ARN_PREFIX";
/// A resource ARN's account field is empty, for a service whose resources an account owns.
const MISSING_ARN_ACCOUNT: &str = "MISSING_ARN_ACCOUNT";

/// How many digits an AWS account id has, as the missing-account finding states.
const ACCOUNT_ID_DIGITS: usize = 12;

/// The service prefixes whose resource ARNs carry NO account id: the service names the
/// resource without one, so an empty account field there is the format and not a defect
/// (`arn:aws:s3:::bucket/key`, `arn:aws:apigateway:us-east-1::/restapis/id`). Every other
/// service's ARN names the account that owns the resource.
///
/// From the ARN formats those services document for their own resources. Only the services
/// named here are exempt: the catalog of every service's ARN format is not in this
/// service's model, so this list is the narrow one, and a service it does not name is read
/// as owning its resources per account.
const ACCOUNTLESS_ARN_SERVICES: &[&str] = &["s3", "apigateway"];

/// Whether the service field names a service whose ARNs carry an account id. A field
/// holding a wildcard names services on both sides of the catalog, so it is not reported.
fn owns_resources_per_account(service: &str) -> bool {
    !service.contains(['*', '?'])
        && !ACCOUNTLESS_ARN_SERVICES
            .iter()
            .any(|known| service.eq_ignore_ascii_case(known))
}

/// What is wrong with one `Resource`/`NotResource` value, when something is.
enum ResourceDefect {
    /// The value is not the wildcard and is not shaped like an ARN.
    NotAResource,
    /// Every field is an ARN's except the prefix, which is not `arn`.
    MissingPrefix,
    /// The ARN's account field is empty, for a service that owns its resources per
    /// account. Carries the resource field, which the finding names.
    MissingAccount { resource: String },
}

/// The defect in `resource`, or `None` when it names a resource.
///
/// The fields of a value that IS an ARN are read by the workspace's one ARN parse
/// ([`service_common::arn::parse`]) rather than split again here; what this adds is the
/// reading of a value that is NOT one, which that parse answers `None` for.
fn resource_defect(resource: &str) -> Option<ResourceDefect> {
    if resource == "*" {
        return None;
    }
    if !is_well_formed_resource(resource) {
        // An ARN in every field but the first is one prefix away from naming a resource,
        // which is the one thing its author has to change: everything after the first colon
        // is the rest of the ARN.
        let missing_prefix = resource.split_once(':').is_some_and(|(prefix, rest)| {
            prefix != ARN_PREFIX && is_well_formed_resource(&format!("{ARN_PREFIX}:{rest}"))
        });
        return Some(if missing_prefix {
            ResourceDefect::MissingPrefix
        } else {
            ResourceDefect::NotAResource
        });
    }
    // A well-formed resource is either the wildcard, answered above, or an ARN, so the
    // shared parse reads its fields.
    let arn = ::service_common::arn::parse(resource)?;
    if arn.account.is_empty() && owns_resources_per_account(arn.vendor) {
        return Some(ResourceDefect::MissingAccount {
            resource: arn.resource.to_string(),
        });
    }
    None
}

impl Linter<'_> {
    /// Report what is wrong with one resource entry, under the code for the field that is
    /// wrong. Nothing is reported for an entry that names a resource.
    pub(super) fn lint_resource_value(&mut self, entry: &Entry) {
        let doc = self.doc;
        let Some(defect) = resource_defect(&entry.value) else {
            return;
        };
        let location = doc.location(entry.path.clone(), entry.range);
        match defect {
            ResourceDefect::MissingPrefix => self.flag(
                FINDING_TYPE_ERROR,
                INVALID_ARN_PREFIX,
                format!("Add the required prefix ({ARN_PREFIX}) to the resource ARN."),
                vec![location],
            ),
            ResourceDefect::NotAResource => self.flag(
                FINDING_TYPE_ERROR,
                INVALID_ARN,
                format!(
                    "{} is not a resource. A resource is an ARN, such as arn:aws:s3:::bucket/*, or the wildcard *.",
                    entry.value
                ),
                vec![location],
            ),
            ResourceDefect::MissingAccount { resource } => self.flag(
                FINDING_TYPE_ERROR,
                MISSING_ARN_ACCOUNT,
                format!(
                    "The resource {resource} in the arn is missing an account id. Please provide a {ACCOUNT_ID_DIGITS} digit account id."
                ),
                vec![location],
            ),
        }
    }
}
