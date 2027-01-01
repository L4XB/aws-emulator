// SPDX-License-Identifier: CC0-1.0

//! WHICH certificates a proxy presents, as this service stores it.
//!
//! "An association between an ACM certificate and a proxy" (`CertificateAssociation`) is the
//! only thing this service holds about a certificate: the certificate itself is Certificate
//! Manager's resource and nothing about it is copied here — not its domain, its status or
//! its key material — so a record is the ARN the association was made against plus the
//! instants this service's own answers are read from.
//!
//! The association's own [`CertificateAssociationStatus`] is DERIVED on every read rather
//! than frozen when it was made: `AssociateCertificate` hands back an association that is
//! still being put in place (`associate-in-progress`, "the certificate is being associated
//! with the proxy"), and the clock owes it `active` ("the certificate is associated and
//! available to the proxy") [`super::PROXY_READY_AFTER`] later — whether or not anybody
//! calls again, exactly as a proxy's own status is owed `active`
//! ([`super::Proxy::status`]). The instant that move falls due is STORED
//! ([`CertificateAssociationRecord::active_at`]), so nothing sleeps for it.
//!
//! The same holds in the other direction: `DisassociateCertificate` hands back the same
//! record being taken away again (`disassociate-in-progress`, "the certificate is being
//! removed from the proxy"), and the clock owes it `disassociated` ("the certificate is not
//! associated with the proxy") one span later
//! ([`CertificateAssociationRecord::disassociated_at`]). Once that removal has fallen due
//! the proxy presents the certificate no more, so the record is dropped
//! ([`Proxy::prune_disassociated`]) — materialising what the clock already owed — and
//! associating the certificate again makes a FRESH association rather than answering the
//! one the proxy gave up.

use std::collections::btree_map::Entry;
use std::time::SystemTime;

use super::{as_timestamp, Proxy, PROXY_READY_AFTER};
use crate::ops::types::{CertificateAssociation, CertificateAssociationStatus};

/// The status code of an association that is still being put in place:
/// `CertificateAssociationStatusCode`'s `associate-in-progress`, "the certificate is being
/// associated with the proxy"
/// (`smithy_query(query="shape",shape="CertificateAssociationStatusCode")`).
pub const ASSOCIATION_IN_PROGRESS: &str = "associate-in-progress";

/// The status code of an association that is in place: `active`, "the certificate is
/// associated and available to the proxy".
pub const ASSOCIATION_ACTIVE: &str = "active";

/// The status code of an association that is being taken away again:
/// `disassociate-in-progress`, "the certificate is being removed from the proxy".
pub const ASSOCIATION_DISASSOCIATE_IN_PROGRESS: &str = "disassociate-in-progress";

/// The status code of an association that has been taken away: `disassociated`, "the
/// certificate is not associated with the proxy".
pub const ASSOCIATION_DISASSOCIATED: &str = "disassociated";

/// The most certificates one proxy holds associations for.
///
/// The store grows one record per `AssociateCertificate` call, so without a ceiling a
/// caller could grow one proxy's record until the host ran out of memory. AWS publishes no
/// certificates-per-proxy quota for this service, so the bound is the one the SHARED
/// certificate-association directory already accounts a single resource's references under
/// ([`::service_common::acm_certificate_associations::MAX_CERTIFICATES_PER_RESOURCE`]) —
/// so nothing this store holds goes unaccounted for in the directory the service that owns
/// the certificates reads. Past it an association is refused with the modelled
/// `ServiceQuotaExceededException` rather than stored.
pub const MAX_CERTIFICATES_PER_PROXY: usize =
    ::service_common::acm_certificate_associations::MAX_CERTIFICATES_PER_RESOURCE;

/// The message a call naming a certificate Certificate Manager holds none of is refused
/// with.
///
/// Built from the request: the identifier it named is the only thing the caller can act on,
/// and it is reported verbatim — the fixed text is `Certificate not found: ` and the
/// identifier follows it, the way this service words the same refusal about a proxy
/// ([`super::proxy_not_found_message`]).
///
/// The ONE wording, shared by every operation that resolves a `certificateIdentifier`.
pub fn certificate_not_found_message(identifier: &str) -> String {
    format!("Certificate not found: {identifier}")
}

/// The message an association past [`MAX_CERTIFICATES_PER_PROXY`] is refused with, naming
/// the ceiling it would have to fit.
pub fn certificates_per_proxy_message(limit: usize) -> String {
    format!(
        "You have reached the maximum number of certificates ({limit}) that can be \
         associated with a proxy."
    )
}

/// One certificate's association with a proxy, as stored.
///
/// Every instant is the association's own: the one it was made at, which
/// `CertificateAssociation$createdAt` reports, the one its `associate-in-progress` ->
/// `active` move falls due at, and — once the proxy has been asked to give the certificate
/// up — the one its `disassociate-in-progress` -> `disassociated` move falls due at. Its
/// status is read against them.
#[derive(Debug, Clone)]
pub struct CertificateAssociationRecord {
    /// The ARN of the ACM certificate this association was made against — the key the
    /// proxy's record holds it under and the value `certificateArn` reports.
    pub certificate_arn: String,
    /// When the association was made.
    pub associated_at: SystemTime,
    /// When this association's `associate-in-progress` -> `active` move falls due
    /// ([`PROXY_READY_AFTER`]).
    pub active_at: SystemTime,
    /// When this association's `disassociate-in-progress` -> `disassociated` move falls
    /// due, or `None` while the proxy still presents the certificate — so this is also
    /// what says whether the proxy has been asked to give it up at all.
    pub disassociated_at: Option<SystemTime>,
}

impl CertificateAssociationRecord {
    /// The association of `certificate_arn` made at `now`, with the instant the clock owes
    /// it `active` recorded from here.
    pub fn associated(certificate_arn: String, now: SystemTime) -> Self {
        Self {
            certificate_arn,
            associated_at: now,
            active_at: now + PROXY_READY_AFTER,
            disassociated_at: None,
        }
    }

    /// Whether the proxy has been asked to give this certificate up — true from the
    /// `DisassociateCertificate` call that asked for it onwards, whether or not the removal
    /// has finished.
    pub fn given_up(&self) -> bool {
        self.disassociated_at.is_some()
    }

    /// Whether the removal of this association has already fallen due, so the proxy
    /// presents the certificate no more.
    pub fn is_disassociated(&self, now: SystemTime) -> bool {
        self.disassociated_at.is_some_and(|due_at| now >= due_at)
    }

    /// Ask for this association to be taken away as of `now`, recording the instant the
    /// clock owes its `disassociated` move.
    ///
    /// `DisassociateCertificate` is `@idempotent`, so a repeat of it names a certificate
    /// this proxy is ALREADY giving up: the removal the first call accepted keeps its own
    /// due instant rather than being restarted, which is what makes the repeat report what
    /// the first call reported.
    pub fn disassociate(&mut self, now: SystemTime) {
        self.disassociated_at
            .get_or_insert(now + PROXY_READY_AFTER);
    }

    /// This association's status as of `now`.
    ///
    /// DERIVED, not stored, for the reason the module documents. `reasons` is `@required`
    /// and is empty for every code this emulator reports: no reason applies to an
    /// association that is simply being put in place, simply serving, or simply being taken
    /// away again.
    pub fn status(&self, now: SystemTime) -> CertificateAssociationStatus {
        let code = match self.disassociated_at {
            // Being given up: which of the two codes applies is the clock's answer, exactly
            // as it is for the association being put in place.
            Some(due_at) if now < due_at => ASSOCIATION_DISASSOCIATE_IN_PROGRESS,
            Some(_) => ASSOCIATION_DISASSOCIATED,
            None if now < self.active_at => ASSOCIATION_IN_PROGRESS,
            None => ASSOCIATION_ACTIVE,
        };
        CertificateAssociationStatus {
            code: code.to_string(),
            reasons: Vec::new(),
        }
    }

    /// The stored association as the `CertificateAssociation` every operation that reports
    /// one hands back.
    pub fn to_wire(&self, now: SystemTime) -> CertificateAssociation {
        CertificateAssociation {
            certificate_arn: self.certificate_arn.clone(),
            status: self.status(now),
            created_at: Some(as_timestamp(self.associated_at)),
        }
    }
}

impl Proxy {
    /// Every ACM certificate this proxy presents, in ARN order so two reads of one proxy
    /// report the same list.
    ///
    /// A certificate the proxy has been asked to give up is NOT one it presents: from that
    /// call onwards the reference belongs to the work taking it away, which the shared
    /// directory accounts for over its own settling span (`certificate_consumers`).
    pub fn presented_certificate_arns(&self) -> Vec<String> {
        self.certificate_associations
            .iter()
            .filter(|(_, association)| !association.given_up())
            .map(|(certificate_arn, _)| certificate_arn.clone())
            .collect()
    }

    /// Drop every association whose removal the clock has already made due, so what follows
    /// reads the associations as they stand NOW.
    ///
    /// This materialises what was owed at the same instant whether or not anybody called: a
    /// certificate the proxy has finished giving up is one it presents no more, so neither
    /// a listing nor a later `DisassociateCertificate` finds a record for it.
    pub fn prune_disassociated(&mut self, now: SystemTime) {
        self.certificate_associations
            .retain(|_, association| !association.is_disassociated(now));
    }

    /// Associate `certificate_arn` with this proxy as of `now`, and answer the association
    /// the proxy now holds.
    ///
    /// `AssociateCertificate` is `@idempotent`, so a repeat of it names a certificate this
    /// proxy already presents: the record that call made is answered unchanged rather than
    /// re-dated, which is what makes the repeat report what the first call reported.
    /// A certificate the proxy is GIVING UP is a different matter: the proxy no longer
    /// presents it, so there is nothing for a repeat to answer and the certificate is
    /// associated afresh, as of this call.
    pub fn associate_certificate(
        &mut self,
        certificate_arn: String,
        now: SystemTime,
    ) -> &CertificateAssociationRecord {
        match self.certificate_associations.entry(certificate_arn.clone()) {
            Entry::Occupied(held) if held.get().given_up() => {
                let record = held.into_mut();
                *record = CertificateAssociationRecord::associated(certificate_arn, now);
                record
            }
            Entry::Occupied(held) => held.into_mut(),
            Entry::Vacant(free) => {
                free.insert(CertificateAssociationRecord::associated(certificate_arn, now))
            }
        }
    }

    /// Ask this proxy to give `certificate_arn` up as of `now`, and answer the association
    /// that is being taken away — or `None` when the proxy presents no such certificate,
    /// which is the one thing `DisassociateCertificate` has nothing to report.
    pub fn disassociate_certificate(
        &mut self,
        certificate_arn: &str,
        now: SystemTime,
    ) -> Option<&CertificateAssociationRecord> {
        let association = self.certificate_associations.get_mut(certificate_arn)?;
        association.disassociate(now);
        Some(association)
    }

    /// Whether associating `certificate_arn` would take this proxy past
    /// [`MAX_CERTIFICATES_PER_PROXY`].
    ///
    /// A certificate the proxy already presents never does: a repeat of an `@idempotent`
    /// call stores nothing new, so it is answered from the record rather than refused for
    /// want of room.
    pub fn certificate_ceiling_reached(&self, certificate_arn: &str) -> bool {
        !self.certificate_associations.contains_key(certificate_arn)
            && self.certificate_associations.len() >= MAX_CERTIFICATES_PER_PROXY
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A proxy holding no association, to associate certificates with.
    fn proxy(now: SystemTime) -> Proxy {
        Proxy {
            arn: super::super::proxy_arn("us-west-2", "px", "0123456789abcdef"),
            name: "px".to_string(),
            proxy_type: "envoy".to_string(),
            proxy_version: "1.27".to_string(),
            role_arn: "arn:aws:iam::123456789012:role/elb-proxy".to_string(),
            network_configuration: crate::ops::types::ProxyNetworkConfiguration::default(),
            created_at: now,
            ready_at: now + PROXY_READY_AFTER,
            customer_kms_key_arn: None,
            config_file: None,
            config_archive: None,
            updates: ::std::collections::BTreeMap::new(),
            attributes: ::std::collections::BTreeMap::new(),
            tags: ::std::collections::BTreeMap::new(),
            certificate_associations: ::std::collections::BTreeMap::new(),
            client_token: None,
        }
    }

    /// An ACM certificate ARN of the form `CertificateIdentifier`'s pattern requires,
    /// numbered.
    fn certificate(index: usize) -> String {
        format!("arn:aws:acm:us-west-2:123456789012:certificate/cert-{index:06}")
    }

    /// RULE: an association is handed back still being put in place and the clock owes it
    /// `active` one span later, whatever instant it is read at.
    #[test]
    fn an_associations_status_is_read_against_the_clock() {
        let made_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let record = CertificateAssociationRecord::associated(certificate(1), made_at);
        // The rows span the span the move falls due over: the instant it was made, inside
        // the span, the instant it falls due, and well past it.
        let rows: &[(&str, SystemTime, &str)] = &[
            ("the instant it was made", made_at, ASSOCIATION_IN_PROGRESS),
            (
                "inside the span",
                made_at + PROXY_READY_AFTER / 2,
                ASSOCIATION_IN_PROGRESS,
            ),
            (
                "the instant it falls due",
                made_at + PROXY_READY_AFTER,
                ASSOCIATION_ACTIVE,
            ),
            (
                "well past it",
                made_at + PROXY_READY_AFTER + Duration::from_secs(3_600),
                ASSOCIATION_ACTIVE,
            ),
        ];
        for (case, read_at, expected) in rows {
            let status = record.status(*read_at);
            assert_eq!(
                status.code, *expected,
                "case {case:?}: expected status {expected}, got {status:?}"
            );
            assert!(
                status.reasons.is_empty(),
                "case {case:?}: expected no status reason, got {:?}",
                status.reasons
            );
        }
        assert_eq!(
            record.to_wire(made_at).created_at.map(|at| at.secs()),
            Some(as_timestamp(made_at).secs()),
            "case \"the reported association\": expected the instant it was made, got {:?}",
            record.to_wire(made_at).created_at
        );
    }

    /// RULE: a repeat of the `@idempotent` association answers the record the first call
    /// made, and the proxy holds one record per certificate however often it is called.
    #[test]
    fn re_associating_a_held_certificate_answers_the_record_it_already_made() {
        let made_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut held = proxy(made_at);
        let first = held.associate_certificate(certificate(1), made_at).clone();

        // The rows span what a repeat can differ in: the instant it arrives at, and
        // whether the association's own move has fallen due in between.
        let rows: &[(&str, Duration)] = &[
            ("the same instant", Duration::ZERO),
            ("inside the span", PROXY_READY_AFTER / 2),
            ("past the span", PROXY_READY_AFTER + Duration::from_secs(60)),
        ];
        for (case, later) in rows {
            let repeated = held
                .associate_certificate(certificate(1), made_at + *later)
                .clone();
            assert_eq!(
                (repeated.associated_at, repeated.active_at),
                (first.associated_at, first.active_at),
                "case {case:?}: expected the record the first call made, got {repeated:?}"
            );
            assert_eq!(
                held.presented_certificate_arns(),
                vec![certificate(1)],
                "case {case:?}: expected one association on the proxy, got {:?}",
                held.presented_certificate_arns()
            );
        }
    }

    /// RULE: a proxy holds at most [`MAX_CERTIFICATES_PER_PROXY`] associations — past the
    /// ceiling a certificate it does not already present is refused, while one it does is
    /// still answered.
    #[test]
    fn a_proxys_associations_are_bounded() {
        let made_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut held = proxy(made_at);
        for index in 0..MAX_CERTIFICATES_PER_PROXY {
            assert!(
                !held.certificate_ceiling_reached(&certificate(index)),
                "case \"filling to the ceiling\": expected room for certificate {index}, got \
                 {} association(s)",
                held.presented_certificate_arns().len()
            );
            held.associate_certificate(certificate(index), made_at);
        }
        assert!(
            held.certificate_ceiling_reached(&certificate(MAX_CERTIFICATES_PER_PROXY)),
            "case \"one past the ceiling\": expected a fresh certificate to be refused, got \
             {} association(s)",
            held.presented_certificate_arns().len()
        );
        assert!(
            !held.certificate_ceiling_reached(&certificate(0)),
            "case \"a certificate already presented\": expected the repeat to be answered at \
             the ceiling"
        );
    }

    /// RULE: an association the proxy has been asked to give up is reported as being taken
    /// away, and the clock owes it `disassociated` one span later, whatever instant it is
    /// read at — while the instant it was MADE at goes on being reported unchanged.
    #[test]
    fn a_given_up_associations_status_is_read_against_the_clock() {
        let made_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let given_up_at = made_at + Duration::from_secs(600);
        let mut record = CertificateAssociationRecord::associated(certificate(1), made_at);
        record.disassociate(given_up_at);

        // The rows span the span the removal falls due over: the instant it was asked for,
        // inside the span, the instant it falls due, and well past it.
        let rows: &[(&str, SystemTime, &str)] = &[
            (
                "the instant it was asked for",
                given_up_at,
                ASSOCIATION_DISASSOCIATE_IN_PROGRESS,
            ),
            (
                "inside the span",
                given_up_at + PROXY_READY_AFTER / 2,
                ASSOCIATION_DISASSOCIATE_IN_PROGRESS,
            ),
            (
                "the instant it falls due",
                given_up_at + PROXY_READY_AFTER,
                ASSOCIATION_DISASSOCIATED,
            ),
            (
                "well past it",
                given_up_at + PROXY_READY_AFTER + Duration::from_secs(3_600),
                ASSOCIATION_DISASSOCIATED,
            ),
        ];
        for (case, read_at, expected) in rows {
            let reported = record.to_wire(*read_at);
            assert_eq!(
                reported.status.code, *expected,
                "case {case:?}: expected status {expected}, got {reported:?}"
            );
            assert!(
                reported.status.reasons.is_empty(),
                "case {case:?}: expected no status reason, got {:?}",
                reported.status.reasons
            );
            assert_eq!(
                reported.created_at.map(|at| at.secs()),
                Some(as_timestamp(made_at).secs()),
                "case {case:?}: expected the instant the association was made, got {:?}",
                reported.created_at
            );
        }
    }

    /// RULE: a repeat of the `@idempotent` removal answers the removal the first call
    /// accepted rather than restarting it, and a certificate the proxy does not present has
    /// no removal to accept at all.
    #[test]
    fn re_disassociating_answers_the_removal_the_first_call_accepted() {
        let made_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut held = proxy(made_at);
        held.associate_certificate(certificate(1), made_at);
        let first = held
            .disassociate_certificate(&certificate(1), made_at)
            .cloned()
            .expect("the proxy presents the certificate it was just associated with");

        // The rows span what a repeat can differ in: the instant it arrives at, and whether
        // the removal's own move has fallen due in between.
        let rows: &[(&str, Duration)] = &[
            ("the same instant", Duration::ZERO),
            ("inside the span", PROXY_READY_AFTER / 2),
            ("past the span", PROXY_READY_AFTER + Duration::from_secs(60)),
        ];
        for (case, later) in rows {
            let repeated = held
                .disassociate_certificate(&certificate(1), made_at + *later)
                .cloned()
                .expect("the record the removal was accepted against");
            assert_eq!(
                (repeated.associated_at, repeated.disassociated_at),
                (first.associated_at, first.disassociated_at),
                "case {case:?}: expected the removal the first call accepted, got {repeated:?}"
            );
        }
        assert!(
            held.disassociate_certificate(&certificate(2), made_at)
                .is_none(),
            "case \"a certificate the proxy does not present\": expected no record to give up, \
             got {:?}",
            held.certificate_associations.keys().collect::<Vec<_>>()
        );
    }

    /// RULE: a certificate the proxy has been asked to give up is one it no longer presents,
    /// and once the removal has fallen due the record goes with it — while every other
    /// association of that proxy is untouched.
    #[test]
    fn a_removal_the_clock_has_made_due_takes_the_record_with_it() {
        let made_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut held = proxy(made_at);
        for index in [1, 2] {
            held.associate_certificate(certificate(index), made_at);
        }
        held.disassociate_certificate(&certificate(1), made_at);

        // The rows span the span the removal falls due over, each with what the proxy
        // presents and which records it still holds at that instant.
        let rows: &[(&str, SystemTime, Vec<String>, Vec<String>)] = &[
            (
                "the instant it was asked for",
                made_at,
                vec![certificate(2)],
                vec![certificate(1), certificate(2)],
            ),
            (
                "inside the span",
                made_at + PROXY_READY_AFTER / 2,
                vec![certificate(2)],
                vec![certificate(1), certificate(2)],
            ),
            (
                "the instant it falls due",
                made_at + PROXY_READY_AFTER,
                vec![certificate(2)],
                vec![certificate(2)],
            ),
            (
                "well past it",
                made_at + PROXY_READY_AFTER + Duration::from_secs(3_600),
                vec![certificate(2)],
                vec![certificate(2)],
            ),
        ];
        for (case, read_at, presented, recorded) in rows {
            let mut at_instant = held.clone();
            at_instant.prune_disassociated(*read_at);
            assert_eq!(
                at_instant.presented_certificate_arns(),
                *presented,
                "case {case:?}: expected the proxy to present {presented:?}, got {:?}",
                at_instant.presented_certificate_arns()
            );
            let keys: Vec<String> = at_instant.certificate_associations.keys().cloned().collect();
            assert_eq!(
                keys, *recorded,
                "case {case:?}: expected the records {recorded:?}, got {keys:?}"
            );
        }
    }

    /// RULE: associating a certificate the proxy has given up makes a FRESH association,
    /// dated at the call that made it and still being put in place — not the record the
    /// proxy gave up.
    #[test]
    fn associating_a_certificate_the_proxy_gave_up_makes_a_fresh_association() {
        let made_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut held = proxy(made_at);
        held.associate_certificate(certificate(1), made_at);
        held.disassociate_certificate(&certificate(1), made_at);

        // The rows span when the certificate is associated again: while the removal is still
        // running, the instant it falls due, and well past it.
        let rows: &[(&str, Duration)] = &[
            ("while the removal is running", PROXY_READY_AFTER / 2),
            ("the instant the removal falls due", PROXY_READY_AFTER),
            (
                "well past the removal",
                PROXY_READY_AFTER + Duration::from_secs(3_600),
            ),
        ];
        for (case, later) in rows {
            let mut again = held.clone();
            let associated_at = made_at + *later;
            again.prune_disassociated(associated_at);
            let fresh = again
                .associate_certificate(certificate(1), associated_at)
                .clone();
            assert_eq!(
                (fresh.associated_at, fresh.disassociated_at),
                (associated_at, None),
                "case {case:?}: expected a fresh association made at this call, got {fresh:?}"
            );
            assert_eq!(
                fresh.status(associated_at).code,
                ASSOCIATION_IN_PROGRESS,
                "case {case:?}: expected the fresh association to be put in place again, got \
                 {:?}",
                fresh.status(associated_at)
            );
            assert_eq!(
                again.presented_certificate_arns(),
                vec![certificate(1)],
                "case {case:?}: expected the proxy to present the certificate again, got {:?}",
                again.presented_certificate_arns()
            );
        }
    }
}
