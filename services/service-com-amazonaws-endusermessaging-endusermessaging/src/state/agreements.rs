// SPDX-License-Identifier: CC0-1.0

//! The agreements this service publishes, and the document each of them points at.
//!
//! An agreement is "an agreement, such as the terms for a feature" (`Agreement`): it is
//! not a resource a caller creates, so no operation of this API writes one. What a
//! caller does is READ the published set (`ListAgreements`, `GetAgreement`) and record
//! that its account accepted one (`CreateAgreementAcceptance`, beside
//! [`super::AgreementAcceptanceRecord`]). The published set is therefore service
//! content, and it lives here as this emulator's catalog: one entry per
//! (`agreementName`, `agreementVersion`) pair, which is how both read operations address
//! an agreement and how an acceptance names the terms it accepted.
//!
//! The catalog spans what the modelled shape expresses, so every rule stated over an
//! agreement has something to be stated over: each `AgreementStatus` the model declares
//! (`ACTIVE`, `INACTIVE`, `ARCHIVED`), an agreement whose terms were superseded by a
//! later version, and the `archivedAt`/`effectiveAt`/`expiresAt` instants that follow
//! from a status. Versions of one agreement are listed OLDEST FIRST, which is what makes
//! the last of them the latest — the version `GetAgreement` reports when a request names
//! none.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The member a request carries an agreement's name on, as this service's refusals name
/// a member at fault in `ValidationExceptionField$path`: by the member's own name.
pub const AGREEMENT_NAME_MEMBER: &str = "agreementName";

/// The member a `GetAgreement` request carries a version on.
pub const AGREEMENT_VERSION_MEMBER: &str = "agreementVersion";

/// `agreementStatus` of an agreement whose terms are in force — a member of
/// `crate::ops::types::AGREEMENT_STATUS_VALUES`.
pub const ACTIVE_AGREEMENT_STATUS: &str = "ACTIVE";

/// `agreementStatus` of an agreement that is published but not in force: the status of
/// an upcoming feature's terms, which `GetAgreement` reports "so that you can preview
/// upcoming features".
pub const INACTIVE_AGREEMENT_STATUS: &str = "INACTIVE";

/// `agreementStatus` of an agreement that has been retired.
pub const ARCHIVED_AGREEMENT_STATUS: &str = "ARCHIVED";

/// One published agreement: a (name, version) pair, its status, and the instants that
/// status implies.
///
/// `'static` content rather than state, because nothing a caller does changes it: the
/// operations that report an agreement read it from here, and the only thing an account
/// has of its own is whether it accepted one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogAgreement {
    /// `agreementName`, inside `AgreementName`'s `@length(1..128)` and
    /// `^[A-Za-z0-9][A-Za-z0-9_-]*(\.[A-Za-z0-9_-]+)*$`.
    pub name: &'static str,
    /// `agreementVersion`, inside `AgreementVersion`'s `@length(1..32)` and the same
    /// pattern.
    pub version: &'static str,
    /// `agreementStatus`: one of [`ACTIVE_AGREEMENT_STATUS`],
    /// [`INACTIVE_AGREEMENT_STATUS`], [`ARCHIVED_AGREEMENT_STATUS`].
    pub status: &'static str,
    /// `effectiveAt` — "the date and time that the agreement takes effect", in epoch
    /// seconds.
    pub effective_at: Option<u64>,
    /// `expiresAt` — "the date and time that the agreement expires", in epoch seconds.
    pub expires_at: Option<u64>,
    /// `archivedAt` — "the date and time that the agreement was archived", in epoch
    /// seconds. Set exactly on an archived agreement, which is what being archived
    /// means.
    pub archived_at: Option<u64>,
    /// What these terms cover, in one sentence. The document the agreement's presigned
    /// URL serves is rendered from the entry's own fields and this sentence
    /// ([`agreement_document`]), so a document and the agreement it belongs to cannot
    /// disagree.
    pub covers: &'static str,
}

/// 2024-01-01T00:00:00Z in epoch seconds.
const START_OF_2024: u64 = 1_704_067_200;

/// 2025-01-01T00:00:00Z in epoch seconds.
const START_OF_2025: u64 = 1_735_689_600;

/// 2026-01-01T00:00:00Z in epoch seconds.
const START_OF_2026: u64 = 1_767_225_600;

/// Every agreement this emulator publishes, each name's versions oldest first.
///
/// One agreement per feature of this API that terms gate — the brand profile a sender
/// registers, the one-time passcodes a notify code configuration delivers, and the
/// WhatsApp channel it can deliver them over — which is the vocabulary this service's own
/// model names. The set spans the modelled `AgreementStatus` values and the superseded
/// version an acceptance can be moved off, so no rule over an agreement is left without
/// an entry to hold it.
pub const AGREEMENTS: &[CatalogAgreement] = &[
    CatalogAgreement {
        name: "BrandProfileRegistration",
        version: "1.0",
        status: ARCHIVED_AGREEMENT_STATUS,
        effective_at: Some(START_OF_2024),
        expires_at: Some(START_OF_2025),
        archived_at: Some(START_OF_2025),
        covers: "the registration of a brand profile and the attributes submitted with it",
    },
    CatalogAgreement {
        name: "BrandProfileRegistration",
        version: "2.0",
        status: ACTIVE_AGREEMENT_STATUS,
        effective_at: Some(START_OF_2025),
        expires_at: None,
        archived_at: None,
        covers: "the registration of a brand profile and the attributes submitted with it",
    },
    CatalogAgreement {
        name: "NotifyCodeDelivery",
        version: "1.0",
        status: ACTIVE_AGREEMENT_STATUS,
        effective_at: Some(START_OF_2024),
        expires_at: None,
        archived_at: None,
        covers: "the delivery of one-time passcodes to the recipients your account sends to",
    },
    CatalogAgreement {
        name: "WhatsAppBusinessMessaging",
        version: "1.0",
        status: INACTIVE_AGREEMENT_STATUS,
        effective_at: Some(START_OF_2026),
        expires_at: None,
        archived_at: None,
        covers: "messaging over the WhatsApp Business channel",
    },
];

/// The published agreement `version` of `name` names, or `None` when this catalog holds
/// no such pair.
#[must_use]
pub fn agreement(name: &str, version: &str) -> Option<&'static CatalogAgreement> {
    AGREEMENTS
        .iter()
        .find(|entry| entry.name == name && entry.version == version)
}

/// Whether this catalog publishes an agreement called `name`, in any version and any
/// status.
#[must_use]
pub fn agreement_exists(name: &str) -> bool {
    AGREEMENTS.iter().any(|entry| entry.name == name)
}

/// The latest published version of `name` — the last of its versions, since
/// [`AGREEMENTS`] lists each name's versions oldest first — or `None` for a name this
/// catalog does not publish.
///
/// This is the version `GetAgreement` reports for a request that names none, which its
/// `agreementVersion` documents as defaulting to "the latest version".
#[must_use]
pub fn latest_agreement(name: &str) -> Option<&'static CatalogAgreement> {
    AGREEMENTS.iter().rfind(|entry| entry.name == name)
}

/// The version of `name` an acceptance may record: the agreement's LATEST published
/// version, when that version's terms are in force.
///
/// One rule for both operations that write an acceptance.
/// `UpdateAgreementAcceptanceInput$acceptedAgreementVersion` states it for a version a
/// request names — "it must be the latest version of the agreement" — and a create, which
/// names none, records that same version. What an acceptance records is the terms the
/// account agreed to, and the terms in force are the `ACTIVE` ones: `GetAgreement` returns
/// the others so a caller can "preview upcoming features", not so it can accept them.
///
/// `member` is the member the refusal names, since the two callers reach this rule through
/// different members: a create through the agreement it names, an update through the
/// version it supplies.
pub fn version_an_acceptance_may_record(
    member: &str,
    name: &str,
) -> Result<&'static CatalogAgreement, crate::ops::types::ValidationException> {
    let Some(latest) = latest_agreement(name) else {
        return Err(unknown_agreement(member, name));
    };
    if latest.status != ACTIVE_AGREEMENT_STATUS {
        return Err(agreement_version_not_active(member, name, latest.version));
    }
    Ok(latest)
}

/// A catalog instant as the store keeps one: the epoch second itself, so it reaches the
/// wire through the one timestamp projection every stored instant of this service does
/// ([`super::timestamp`]).
fn catalog_instant(epoch_seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(epoch_seconds)
}

/// The modelled `Agreement` a catalog entry reports as, carrying `agreement_url` when the
/// caller asked for the document and nothing when it did not.
///
/// Every operation that projects an agreement reports it through here, so one entry has
/// one rendering whichever operation returns it — and `agreementUrl`, which "the response
/// includes only when you request the document", is the one member that differs between
/// them.
#[must_use]
pub fn agreement_view(
    entry: &CatalogAgreement,
    agreement_url: Option<String>,
) -> crate::ops::types::Agreement {
    crate::ops::types::Agreement {
        agreement_name: entry.name.to_string(),
        agreement_version: entry.version.to_string(),
        agreement_url,
        agreement_status: entry.status.to_string(),
        archived_at: entry.archived_at.map(|at| super::timestamp(catalog_instant(at))),
        effective_at: entry
            .effective_at
            .map(|at| super::timestamp(catalog_instant(at))),
        expires_at: entry.expires_at.map(|at| super::timestamp(catalog_instant(at))),
    }
}

/// `ValidationException` for an `agreementName` this service publishes no agreement
/// under.
///
/// `GetAgreement` documents exactly this refusal — "if the agreement name or version
/// doesn't exist, the operation returns a `ValidationException`" — so a name that names
/// nothing is a statement about the input rather than about a missing resource. The fixed
/// text is this refusal's; the only variable part is the name the request gave, and
/// `fieldList` names the member it arrived on.
#[must_use]
pub fn unknown_agreement(member: &str, name: &str) -> crate::ops::types::ValidationException {
    crate::ops::types::ValidationException {
        message: format!("Unknown agreement: {name}"),
        field_list: Some(vec![crate::ops::types::ValidationExceptionField {
            path: member.to_string(),
            message: "The value must name an agreement this service publishes".to_string(),
        }]),
    }
}

/// `ValidationException` for an `agreementVersion` that is not a published version of the
/// agreement the request named — the other half of the refusal `GetAgreement` documents.
#[must_use]
pub fn unknown_agreement_version(
    member: &str,
    name: &str,
    version: &str,
) -> crate::ops::types::ValidationException {
    crate::ops::types::ValidationException {
        message: format!("Unknown version of agreement {name}: {version}"),
        field_list: Some(vec![crate::ops::types::ValidationExceptionField {
            path: member.to_string(),
            message: "The value must name a published version of this agreement".to_string(),
        }]),
    }
}

/// `ValidationException` for a version a request asks to accept that is published but is
/// not the agreement's latest version, which
/// `UpdateAgreementAcceptanceInput$acceptedAgreementVersion` requires ("it must be the
/// latest version of the agreement").
///
/// The fixed text is this refusal's; its variable parts are the version the request gave,
/// the agreement it belongs to, and the latest version this service publishes for that
/// agreement — the one value the caller cannot read off its own request.
#[must_use]
pub fn not_the_latest_agreement_version(
    member: &str,
    name: &str,
    latest: &str,
    named: &str,
) -> crate::ops::types::ValidationException {
    crate::ops::types::ValidationException {
        message: format!(
            "Version {named} of agreement {name} is not the latest version: the latest \
             version is {latest}"
        ),
        field_list: Some(vec![crate::ops::types::ValidationExceptionField {
            path: member.to_string(),
            message: "The value must name the latest version of the agreement".to_string(),
        }]),
    }
}

/// `ValidationException` for a version a request asks to accept that is published but
/// whose terms are not in force.
#[must_use]
pub fn agreement_version_not_active(
    member: &str,
    name: &str,
    version: &str,
) -> crate::ops::types::ValidationException {
    crate::ops::types::ValidationException {
        message: format!(
            "Version {version} of agreement {name} is not {ACTIVE_AGREEMENT_STATUS}"
        ),
        field_list: Some(vec![crate::ops::types::ValidationExceptionField {
            path: member.to_string(),
            message: format!(
                "The value must name a version of the agreement whose status is \
                 {ACTIVE_AGREEMENT_STATUS}"
            ),
        }]),
    }
}

/// How long a presigned `agreementUrl` is good for: the one hour `Agreement$agreementUrl`
/// documents ("the URL expires after 1 hour").
pub const AGREEMENT_URL_EXPIRY: Duration = Duration::from_secs(60 * 60);

/// The path segment the agreement documents of this service are served under, inside the
/// emulator's own reserved data-plane namespace: `/_aws/agreement-document/…`.
pub const DOCUMENT_PLANE: &str = "agreement-document";

/// The path one agreement's document is addressed at: the plane, then the agreement's
/// name and version, DECODED as the model lays them out (the signer encodes them).
///
/// ONE place states the form, so the URL this service hands out and the request its
/// document plane serves back cannot disagree about it (see
/// [`parse_agreement_document_path`]).
#[must_use]
pub fn agreement_document_path(name: &str, version: &str) -> String {
    format!(
        "/{}/{DOCUMENT_PLANE}/{name}/{version}",
        ::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE
    )
}

/// The agreement name and version a document request's decoded path `segments` name, or
/// `None` when they address no agreement document at all.
///
/// Read from the same two parts [`agreement_document_path`] builds the published URL out
/// of. Any signature the URL carries is not part of WHICH document it names, so it plays
/// no part here.
#[must_use]
pub fn parse_agreement_document_path(segments: &[String]) -> Option<(String, String)> {
    let [namespace, plane, name, version] = segments else {
        return None;
    };
    if namespace != ::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE
        || plane != DOCUMENT_PLANE
        || name.is_empty()
        || version.is_empty()
    {
        return None;
    }
    Some((name.clone(), version.clone()))
}

/// `agreementUrl` for one agreement: where a caller downloads its document from, or
/// `None` when this request cannot be signed for.
///
/// Signed through the framework's URL signer, which is what makes the URL both a
/// presigned one and one this emulator ANSWERS: it signs for the emulator's current base
/// URL, so the announced host is the host the caller reached this service on rather than
/// a host only AWS serves, and the signature is what authorises the fetch for the one
/// hour [`AGREEMENT_URL_EXPIRY`] announces.
///
/// A URL that could not be signed is reported as no URL at all rather than as an
/// unsigned address: the document plane claims a presigned request and nothing else, so
/// an unsigned address would name a location nothing serves. Nothing about a catalog
/// name, a catalog version or this emulator's own endpoint makes a request unsignable,
/// so the caller that asked for the document is answered with the operation's modelled
/// server error instead ([`UNSIGNABLE_DOCUMENT_URL`]).
#[must_use]
pub fn agreement_document_url(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    name: &str,
    version: &str,
) -> Option<String> {
    let path = agreement_document_path(name, version);
    let request = smithy_server_runtime::SignedUrlRequest::new(
        smithy_server_runtime::http::Method::GET,
        ctx.identity().signing_name(),
        &path,
    );
    ctx.url_signer()
        .sign(request, AGREEMENT_URL_EXPIRY)
        .ok()
        .map(|signed| signed.as_str().to_string())
}

/// The message for the failure that is not about the request: the document URL this
/// response owes the caller could not be signed, so there is no address to report.
pub const UNSIGNABLE_DOCUMENT_URL: &str =
    "the presigned URL for this agreement's document could not be signed";

/// The document one agreement's presigned URL serves: the terms, rendered from the
/// catalog entry itself.
///
/// Every line follows from the entry, so the document a caller downloads states the same
/// facts the API reports for that agreement — including the status and the instants,
/// which is what tells a reader whether these terms are the ones in force.
#[must_use]
pub fn agreement_document(entry: &CatalogAgreement) -> String {
    let mut document = format!(
        "{} \u{2014} version {}\n\nStatus: {}\n",
        entry.name, entry.version, entry.status
    );
    for (label, instant) in [
        ("Effective", entry.effective_at),
        ("Expires", entry.expires_at),
        ("Archived", entry.archived_at),
    ] {
        if let Some(seconds) = instant {
            document.push_str(&format!("{label}: {seconds} (Unix epoch time)\n"));
        }
    }
    document.push_str(&format!(
        "\nThese terms cover {}.\nAccept them for your account with \
         CreateAgreementAcceptance, naming agreement {} and version {}.\n",
        entry.covers, entry.name, entry.version
    ));
    document
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every catalog entry is addressable by the pair both read operations name an
    /// agreement by, and the version the catalog reports as the latest is the last one
    /// published for that name.
    #[test]
    fn every_published_agreement_is_addressable_and_has_a_latest_version() {
        assert!(
            !AGREEMENTS.is_empty(),
            "case \"the catalog\": this service publishes agreements, got none"
        );
        for entry in AGREEMENTS {
            let found = agreement(entry.name, entry.version);
            assert_eq!(
                found,
                Some(entry),
                "case {:?}: the pair addresses its own entry, got {found:?}",
                (entry.name, entry.version)
            );
            let latest = latest_agreement(entry.name).expect("a published name has a latest");
            let versions: Vec<&str> = AGREEMENTS
                .iter()
                .filter(|other| other.name == entry.name)
                .map(|other| other.version)
                .collect();
            assert_eq!(
                Some(latest.version),
                versions.last().copied(),
                "case {:?}: the latest version is the last published, got {:?}",
                entry.name,
                latest.version
            );
        }
        assert!(
            agreement("NoSuchAgreement", "1.0").is_none()
                && !agreement_exists("NoSuchAgreement")
                && latest_agreement("NoSuchAgreement").is_none(),
            "case \"an unpublished name\": it reaches no entry"
        );
    }

    /// A status implies its instants: an archived agreement carries the instant it was
    /// archived at, and one that is not archived carries none.
    #[test]
    fn an_archived_agreement_is_the_one_carrying_an_archived_instant() {
        for entry in AGREEMENTS {
            let archived = entry.status == ARCHIVED_AGREEMENT_STATUS;
            assert_eq!(
                entry.archived_at.is_some(),
                archived,
                "case {:?}: status {} and archivedAt {:?} disagree",
                (entry.name, entry.version),
                entry.status,
                entry.archived_at
            );
            let view = agreement_view(entry, None);
            assert_eq!(
                (
                    view.agreement_name.as_str(),
                    view.agreement_version.as_str(),
                    view.agreement_status.as_str(),
                    view.archived_at.is_some(),
                    view.agreement_url.is_none(),
                ),
                (
                    entry.name,
                    entry.version,
                    entry.status,
                    archived,
                    true
                ),
                "case {:?}: the view reports the entry, got {view:?}",
                (entry.name, entry.version)
            );
        }
    }

    /// The version an acceptance may record is the agreement's LATEST version, and only
    /// when that version's terms are in force; an agreement whose latest version is not in
    /// force can be read but not accepted, and an unpublished name reaches nothing at all.
    #[test]
    fn the_version_an_acceptance_may_record_is_the_latest_one_in_force() {
        const MEMBER: &str = "agreementName";
        for entry in AGREEMENTS {
            let latest = latest_agreement(entry.name).expect("a published name has a latest");
            let recordable = version_an_acceptance_may_record(MEMBER, entry.name);
            match (&recordable, latest.status == ACTIVE_AGREEMENT_STATUS) {
                (Ok(found), true) => assert_eq!(
                    (found.name, found.version),
                    (latest.name, latest.version),
                    "case {:?}: the latest version in force is the one recorded, got {found:?}",
                    entry.name
                ),
                (Err(refused), false) => assert_eq!(
                    refused
                        .field_list
                        .as_ref()
                        .map(|fields| fields[0].path.clone()),
                    Some(MEMBER.to_string()),
                    "case {:?}: the refusal names the member it was asked through, got \
                     {refused:?}",
                    entry.name
                ),
                (recordable, in_force) => panic!(
                    "case {:?}: the latest version in force is {in_force}, yet the rule \
                     answered {recordable:?}",
                    entry.name
                ),
            }
        }
        let refused = version_an_acceptance_may_record(MEMBER, "NoSuchAgreement")
            .expect_err("an unpublished name reaches no version");
        assert_eq!(
            refused.message, "Unknown agreement: NoSuchAgreement",
            "case \"an unpublished name\": it is refused as an unknown agreement, got {refused:?}"
        );
    }

    /// A document's address round-trips: the path the published URL is signed for names
    /// the agreement the document belongs to, and nothing else is read from it.
    #[test]
    fn a_document_address_names_the_agreement_it_serves() {
        let namespace = ::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE;
        for entry in AGREEMENTS {
            let path = agreement_document_path(entry.name, entry.version);
            let segments: Vec<String> = path
                .strip_prefix('/')
                .unwrap_or(&path)
                .split('/')
                .map(str::to_string)
                .collect();
            let parsed = parse_agreement_document_path(&segments);
            assert_eq!(
                parsed,
                Some((entry.name.to_string(), entry.version.to_string())),
                "case {path:?}: the address names its own agreement, got {parsed:?}"
            );
            let document = agreement_document(entry);
            assert!(
                document.contains(entry.name)
                    && document.contains(entry.version)
                    && document.contains(entry.status)
                    && document.contains(entry.covers),
                "case {:?}: the document states the entry's own facts, got {document:?}",
                (entry.name, entry.version)
            );
        }
        for case in [
            vec![namespace.to_string(), DOCUMENT_PLANE.to_string()],
            vec![
                namespace.to_string(),
                "brand-profile-attribute-media".to_string(),
                "name".to_string(),
                "1.0".to_string(),
            ],
            vec![
                "other".to_string(),
                DOCUMENT_PLANE.to_string(),
                "name".to_string(),
                "1.0".to_string(),
            ],
            vec![
                namespace.to_string(),
                DOCUMENT_PLANE.to_string(),
                String::new(),
                "1.0".to_string(),
            ],
        ] {
            let parsed = parse_agreement_document_path(&case);
            assert!(
                parsed.is_none(),
                "case {case:?}: this addresses no agreement document, got {parsed:?}"
            );
        }
    }
}
