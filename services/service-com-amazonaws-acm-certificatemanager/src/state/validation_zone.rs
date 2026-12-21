// SPDX-License-Identifier: CC0-1.0

//! WHERE this service publishes a domain-validation challenge target, and what it renders
//! one as.
//!
//! `ResourceRecord$Value` is "the value of the CNAME record to add to your DNS database.
//! This is supplied by ACM", so the target is not an address the caller dials: it is the
//! right-hand side of a CNAME the caller PUBLISHES in its own DNS, and what follows the
//! record is a resolution the ISSUING service's validation surface performs from the public
//! root down. The zone therefore belongs to that surface — it is the same for every caller
//! and every endpoint a request arrives on — and this module is the ONE place it is decided,
//! so the certificate path (`super::domain_validation_record`) and the ACME prevalidation
//! path (`super::acme_prevalidation_resource_record`) cannot drift apart on it.
//!
//! FIXED TEXT, exactly as `ResourceRecord$Value`'s own doc writes a target out
//! (`_3639ac533e.acm-validations.aws.`): a target under any other zone is one no such
//! validation surface answers for, so the delegation structure a client checks after
//! publishing the record — and every renewal tool that parses this member — would read a
//! record ACM never hands out.
//!
//! What this environment does NOT yet do with that name is ANSWER it. A client that follows
//! the instruction all the way — publish the CNAME, then resolve the target — reaches no
//! responder, because nothing in this emulator speaks the DNS wire: the core's listener API
//! (`emulator_server::Listeners`) vends stream sockets on ephemeral ports only, so no service
//! crate can bind a datagram socket on the port DNS is served at, and no name it published
//! could be resolved to one. Until that exists, a name composed here resolves nowhere
//! whichever zone it is written in — the zone above, the zone this emulator answers its own
//! endpoint in, or its endpoint host itself — so the documented zone is what is published,
//! and this is the one function a responder would be wired into.
//!
//! Where a CHALLENGE is observed here it is observed by reading the record back out of the
//! DNS the caller published it in (`super::dns_validation`), which compares the target this
//! service handed out with the one the zone carries; no part of that depends on the zone
//! resolving anywhere, and nothing dials this name.

use super::{validation_challenge_identity, validation_label};

/// The zone a domain-validation target is published in: the validation label of the
/// service's own validation surface under the domain that surface answers from, exactly as
/// `ResourceRecord$Value`'s doc writes one out (`_3639ac533e.acm-validations.aws.`).
pub const ACM_VALIDATIONS_ZONE: &str = "acm-validations.aws";

/// The number of label characters a validation's own subdomain under the validation zone
/// ([`ACM_VALIDATIONS_ZONE`]) carries, as the recorded targets show that label: a
/// short run of lower-case alphanumerics, far shorter than the 32-character challenge
/// token beside it.
const VALIDATION_ZONE_LABEL_LENGTH: usize = 10;

/// The CNAME target a DNS validation's challenge record points at:
/// `_<token>.<per-validation label>.<validation zone>.`
///
/// Three parts, and every one of them is required: the challenge TOKEN, then the
/// validation's OWN label, then the zone the target is published in
/// ([`ACM_VALIDATIONS_ZONE`]). The middle label is what makes the target a name
/// under the validation's own subdomain of that zone rather than a name directly in it —
/// the shape a client that publishes the record and then checks the delegation structure
/// reads it as.
///
/// Both labels are derived from the OWNER of the challenge — the name a certificate's DNS
/// validation proves control of, the id of an ACME domain validation — through
/// [`validation_label`], and from the name that validation PROVES control of
/// ([`validation_challenge_identity`]) rather than from the spelling of the name it is
/// reported under — so repeated reads report the same target, a wildcard name and the name
/// it wildcards are handed the same one, two certificates validating one name are handed
/// the same one while two ACME validations of a domain differ, and no part of it comes from
/// anything the caller sent. Rendered here so the certificate path and the ACME
/// prevalidation path publish one shape.
#[must_use]
pub fn acm_validations_cname_target(owner_id: &str, domain_name: &str) -> String {
    let proven = validation_challenge_identity(domain_name);
    let token = validation_label(owner_id, &proven, "dns-value");
    let label: String = validation_label(owner_id, &proven, "dns-zone-label")
        .chars()
        .take(VALIDATION_ZONE_LABEL_LENGTH)
        .collect();
    format!("_{token}.{label}.{ACM_VALIDATIONS_ZONE}.")
}
