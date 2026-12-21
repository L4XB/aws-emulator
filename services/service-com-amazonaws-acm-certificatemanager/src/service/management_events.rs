// SPDX-License-Identifier: CC0-1.0

//! This service's AUDIT leg: every control-plane call it serves — served and REFUSED alike
//! — is a management event of `acm.amazonaws.com`, recorded in the account's event history
//! where CloudTrail's `LookupEvents` reads it.
//!
//! Every control-plane API call of an account is a management event, read-only calls
//! included, which makes the recording a property of SERVING a call and not of any one
//! operation — so it is not written per handler: an operation that records its own call
//! records the same facts as its neighbour, and an operation nobody remembered to edit
//! records nothing at all. The shared wrapper ([`service_common::audited_operation`]) is
//! handed the deserialized input before the handler runs, the handler's own `Result` after,
//! and the rendered response last; this module is only what THIS service contributes to each
//! record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]);
//! * the Region the call was signed for and the account it was served for;
//! * the certificate the call acted on ([`AcmAudit::resources_answered`]), so a lookup by
//!   `ResourceName` over a certificate's ARN reports the calls made on it;
//! * the members whose values its records WITHHOLD ([`SENSITIVE_MEMBERS`]); and
//! * which operations REPORT state and which CHANGE it ([`records_read_only`]), stated here
//!   because this model declares the `@readonly` trait on only part of its surface.
//!
//! The table below is the one this service's definition ROUTES from
//! ([`service_common::audited_operation::AuditedDefinition`]), so every request that reaches
//! a modelled operation of this service is served by a path that records it — including the
//! operations served behind a refusal-wording layer of this service's own
//! ([`super::stated_refusals`], [`super::inventory_refusals`]), which wrap the AUDITED
//! operation rather than the bare one.
//!
//! Three classes of answer are deliberately NOT event history here:
//!
//! * a call this emulator has not implemented, which answers 501 and is dropped by the
//!   wrapper, because event history is the record of the calls an account's APIs actually
//!   served;
//! * a request refused before any handler ran — a body that does not deserialize, a member
//!   outside a modelled constraint — which reached no operation to be dispatched with its
//!   parameters;
//! * a request to the ACME wire an endpoint publishes ([`super::acme_http`]), which names no
//!   modelled operation and is no API call of the account at all: an ACME client holds no AWS
//!   credential and makes no control-plane call, so nothing is recorded in event history for
//!   one.
//!
//! # What bounds the recording
//!
//! Every served call appends ONE record to the account's log, so the log is a store a caller
//! can grow per request. It is not this module's to bound and it is bounded where it lives:
//! `service_common::management_events` caps it twice over on its WRITE path — by count and by
//! age (the 90-day window `LookupEvents` serves) — so a caller looping on any call of this
//! service cannot grow it without end. What one record itself holds is capped there too, and
//! the values a record must not carry at all are [`SENSITIVE_MEMBERS`] below.

use std::sync::Arc;

use service_common::audited_operation::{AuditedService, AuditedTable, CallKind};
use service_common::management_events::{
    recorded_member_name, AuditedResource, ManagementEventLog, RecordedSession, ServedApiCall,
};
use smithy_server_runtime::{OperationContext, OperationRoutingTable, PreDispatchProtocol};

/// The `eventSource` every record of this service carries: the value the model itself states
/// for it (`smithy_query(query="service_info")` reports
/// `awsService.cloudTrailEventSource: acm.amazonaws.com`, this service's endpoint prefix in
/// CloudTrail's `<prefix>.amazonaws.com` form).
pub const EVENT_SOURCE: &str = "acm.amazonaws.com";

/// The members this service's records carry CloudTrail's redaction literal for instead of the
/// value the call carried.
///
/// Each name is one this model marks `@sensitive`, read off the model rather than guessed
/// (`smithy_query(query="operation", operation="ImportCertificate,ExportCertificate")` and
/// `smithy_query(query="closure",
/// operation="DescribeAcmeAccount,GetAcmeExternalAccountBindingCredentials")`):
///
/// * `PrivateKey` — the private key an import carries (`PrivateKeyBlob`, `@sensitive`) and
///   the one an export of a private certificate hands back (`PrivateKey`, `@sensitive`);
/// * `Passphrase` — the passphrase an export encrypts that key under (`PassphraseBlob`,
///   `@sensitive`);
/// * `MacKey` — the MAC key of an external account binding (`MacKey`, `@sensitive`);
/// * `Contacts` — the contact addresses an ACME account registered (`ContactList`,
///   `@sensitive`).
///
/// The set is by member NAME, and every member of these names in this model is `@sensitive`,
/// so it holds for every operation carrying one: the key a caller IMPORTS and the key an
/// export ANSWERS are both withheld, at whatever depth the record's walk reaches it.
pub const SENSITIVE_MEMBERS: &[&str] = &["Contacts", "MacKey", "Passphrase", "PrivateKey"];

/// The envelope a pre-dispatch failure of one of this service's operations renders in: this
/// service speaks `awsJson1_1` (`smithy_query(query="service_info")` reports the one protocol
/// `awsJson1_1`), whose errors carry the fault shape in the body's `__type` rather than in a
/// header — the same values the generated per-operation shim passes, so a refusal raised
/// ahead of a handler reads exactly as it did before.
pub(super) const JSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/x-amz-json-1.1",
    // The awsJson families convey the error type in the body's `__type`, not in a header.
    errortype_header: false,
};

/// The type name an event's `Resources` names an ACM certificate by: the CloudFormation-style
/// `AWS::<cloudFormationName>::<resource>` form CloudTrail reports there, with this service's
/// own `awsService.cloudFormationName` (`smithy_query(query="service_info")` reports
/// `CertificateManager`).
const CERTIFICATE_RESOURCE_TYPE: &str = "AWS::CertificateManager::Certificate";

/// Whether the record of a call to `operation` reports it as having only REPORTED state —
/// the event's `readOnly`, which a lookup can filter on.
///
/// The operations that READ the account's certificates, their tags, its configuration and its
/// ACME and inventory resources, and nothing else. `ExportCertificate` is NOT one of them:
/// it takes a `Passphrase` and hands back the certificate's private key encrypted under it,
/// which is an action on the certificate's key material rather than a report of the account's
/// configuration, and AWS records an export as a change.
///
/// Part of this is the MODEL's own statement — the newer operations of this surface carry the
/// `@readonly` trait (`smithy_query(query="operation", operation=…)` reports
/// `readonly: true`) — and part of it the operations' documented semantics, because the
/// certificate operations of this model carry no such trait. The test below holds this
/// answer to the trait wherever the model states one.
pub(super) fn records_read_only(operation: &str) -> bool {
    matches!(
        operation,
        "DescribeAcmeAccount"
            | "DescribeAcmeDomainValidation"
            | "DescribeAcmeEndpoint"
            | "DescribeAcmeExternalAccountBinding"
            | "DescribeCertificate"
            | "GetAccountConfiguration"
            | "GetAcmeExternalAccountBindingCredentials"
            | "GetCertificate"
            | "GetInventoryConfiguration"
            | "GetInventoryInsights"
            | "ListAcmeAccounts"
            | "ListAcmeDomainValidations"
            | "ListAcmeEndpoints"
            | "ListAcmeExternalAccountBindings"
            | "ListCertificateDomainValidations"
            | "ListCertificates"
            | "ListInventoryFindings"
            | "ListInventoryRelatedResources"
            | "ListInventoryUsages"
            | "ListTagsForCertificate"
            | "ListTagsForResource"
            | "SearchCertificates"
            | "SearchInventory"
    )
}

/// The kind the shared table serves one operation as: what [`records_read_only`] makes of it.
pub(super) fn call_kind(operation: &str) -> CallKind {
    if records_read_only(operation) {
        CallKind::Reporting
    } else {
        CallKind::Mutating
    }
}

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
#[derive(Debug)]
pub struct AcmAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> AcmAudit<Eng> {
    /// Build the recorder from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The account's log in that engine, or `None` for an engine that carries none.
    ///
    /// The SHARED reading ([`service_common::on_behalf_of_calls::management_event_log`]), so a
    /// call recorded here lands in the very log CloudTrail's own reader holds.
    fn log(&self) -> Option<::engine::ServiceState<ManagementEventLog>> {
        ::service_common::on_behalf_of_calls::management_event_log(&*self.engine)
    }

    /// The certificate ARN `member` names in `document`, or `None` when the document carries
    /// no such member or carries one that names no ACM certificate.
    ///
    /// The membership test is this service's own reading of an ARN
    /// ([`crate::state::arn_names_a_certificate`]): one member of this surface (`ResourceArn`)
    /// addresses any ACM resource, and only a certificate has a type name an event's
    /// `Resources` can report it under.
    fn named_certificate<'a>(
        document: Option<&'a serde_json::Value>,
        member: &str,
    ) -> Option<&'a str> {
        document
            .and_then(|document| document.get(member))
            .and_then(serde_json::Value::as_str)
            .filter(|arn| crate::state::arn_names_a_certificate(arn))
    }
}

impl<Eng: Send + Sync + 'static> AuditedService for AcmAudit<Eng> {
    fn record(
        &self,
        call: ServedApiCall,
        answered_as: &str,
    ) -> Option<::service_common::api_call_events::DeliveredApiCall> {
        let Some(log) = self.log() else {
            // Not silent: an unrecorded call leaves no trace in event history by definition,
            // so it leaves one here instead.
            ::tracing::warn!(
                operation = call.event_name,
                "the engine carries no management-event log: the call was served unrecorded"
            );
            return None;
        };
        // The record, and the event the account's CloudTrail fans out for it while a trail of
        // the Region is logging calls of its kind; publishing it is the wrapper's. The guard
        // is BOUND rather than used as a temporary: a local is released before the handle it
        // borrows, which a temporary at the end of this block would not be.
        let mut recording = log.lock();
        recording.record_delivered(
            call,
            ::std::time::SystemTime::now(),
            answered_as.to_string(),
        )
    }

    fn event_source(&self) -> &'static str {
        EVENT_SOURCE
    }

    fn region(&self, ctx: &OperationContext<'_>) -> String {
        // The Region the call was served in, read off the request the way every handler of
        // this service reads it: a certificate lives in the Region its ARN names, so a record
        // belongs to the Region its call was signed for.
        crate::state::request_region(ctx.parts())
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

    fn resources_answered(
        &self,
        operation: &str,
        request_parameters: &serde_json::Value,
        response_elements: Option<&serde_json::Value>,
        region: &str,
    ) -> Vec<AuditedResource> {
        // The certificate the call acted on, which is what a client auditing certificate
        // handling looks a record up by. The MEMBER names it, so which operation served the
        // call does not enter into it: every operation of this service that addresses one
        // certificate carries its ARN in `CertificateArn`, and the tag operations shared with
        // the other ACM resource kinds carry an ARN of any of them in `ResourceArn` — of
        // which only a certificate has a type name to report.
        //
        // A call that MINTS a certificate carries no ARN in its request, because this service
        // hands the ARN out: for those the record names what the call ANSWERED, which is the
        // same certificate under the same ARN. Nothing else is read off the answer — a
        // reporting call's answer is the resource's own data, and a refused call answered
        // none.
        let _ = (operation, region);
        let member = recorded_member_name("CertificateArn");
        let addressed = Self::named_certificate(Some(request_parameters), &member)
            .or_else(|| {
                Self::named_certificate(
                    Some(request_parameters),
                    &recorded_member_name("ResourceArn"),
                )
            })
            .or_else(|| Self::named_certificate(response_elements, &member));
        addressed
            .map(|arn| vec![AuditedResource::new(CERTIFICATE_RESOURCE_TYPE, arn)])
            .unwrap_or_default()
    }

    fn sensitive_members(&self) -> &'static [&'static str] {
        SENSITIVE_MEMBERS
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is recorded
        // as that session — and as the role that issued it: the shared store the minting
        // service wrote it to.
        ::service_common::on_behalf_of_calls::session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }
}

/// Serve one `crate::ops::<module>::<Operation>` per line audited, as the call kind this
/// service's own semantics make it ([`call_kind`]).
macro_rules! audited {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident ),* $(,)?
    ) => {{
        $(
            $table.serve(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                call_kind(
                    <crate::ops::$module::$operation<Eng> as
                        ::smithy_server_runtime::Operation>::NAME,
                ),
            );
        )*
    }};
}

/// Every modelled operation of this service that is served with no refusal-wording layer of
/// its own: the certificate, tag, configuration and member-account operations.
/// The kind per row is the operation's own semantics, which is what an event's `readOnly`
/// reports: `reports` for the operations that READ the account's certificates, tags,
/// configuration and ACME resources — `Describe*`, `Get*`, `List*` and `Search*` — and
/// `mutates` for every operation that creates, imports, exports, renews, revokes, tags,
/// updates or deletes one ([`records_read_only`]).
fn audit_plain_operations<Eng: Send + Sync + 'static>(
    table: &mut AuditedTable<AcmAudit<Eng>>,
    engine: &Arc<Eng>,
) {
    audited!(
        table, engine,
        add_tags_to_certificate::AddTagsToCertificate,
        delete_certificate::DeleteCertificate,
        delete_member_certificate::DeleteMemberCertificate,
        delete_member_certificate_authority::DeleteMemberCertificateAuthority,
        describe_certificate::DescribeCertificate,
        export_certificate::ExportCertificate,
        get_account_configuration::GetAccountConfiguration,
        get_certificate::GetCertificate,
        import_certificate::ImportCertificate,
        list_certificate_domain_validations::ListCertificateDomainValidations,
        list_certificates::ListCertificates,
        list_tags_for_certificate::ListTagsForCertificate,
        list_tags_for_resource::ListTagsForResource,
        put_account_configuration::PutAccountConfiguration,
        remove_tags_from_certificate::RemoveTagsFromCertificate,
        renew_certificate::RenewCertificate,
        renew_member_certificate::RenewMemberCertificate,
        restore_member_certificate_authority::RestoreMemberCertificateAuthority,
        revoke_certificate::RevokeCertificate,
        revoke_member_certificate::RevokeMemberCertificate,
        revoke_member_issued_certificate::RevokeMemberIssuedCertificate,
        search_certificates::SearchCertificates,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_certificate_options::UpdateCertificateOptions,
        update_member_certificate_authority::UpdateMemberCertificateAuthority,
        update_member_certificate_options::UpdateMemberCertificateOptions,
    );
}

/// Every modelled operation of this service, each constructed from the shared engine and
/// served behind the audit recorder — the table this service's definition routes from.
///
/// EVERY one is here, the ones this emulator has not implemented included: a stub answers 501
/// and the wrapper records nothing for it, so an operation implemented later is auditable the
/// moment it serves a call rather than when someone remembers to add it. The table is what
/// the service's definition routes from, so a key missing from it would be a request this
/// service could no longer serve at all.
///
/// The operations whose refusals this service words in a layer of its own are added by the
/// modules that own that membership ([`super::acme_refusals`], [`super::inventory_refusals`],
/// [`super::stated_refusals`]), each wrapping the AUDITED operation so one request is served
/// once and recorded once.
pub(super) fn audited_table<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> OperationRoutingTable {
    let recorder = Arc::new(AcmAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, JSON_ENVELOPE);
    audit_plain_operations(&mut table, engine);
    super::acme_refusals::add_acme_operations(&mut table, engine);
    super::inventory_refusals::add_inventory_operations(&mut table, engine);
    super::stated_refusals::add_stated_certificate_operations(&mut table, engine);
    table.finish()
}

#[cfg(test)]
mod tests {
    //! The two things about the table above a wire test cannot see: that it holds EVERY
    //! modelled operation of this service, and that the read/write kind each row is served
    //! under agrees with the model wherever the model states one.

    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather
    /// than embedded: no non-test build needs it.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-acm-certificatemanager.json"
    );

    /// How the `@readonly` trait is spelled in the model as it ships: the Smithy AST's
    /// absolute trait id.
    const READONLY_TRAIT: &str = "smithy.api#readonly";

    /// The model as it ships beside this crate.
    fn model() -> serde_json::Value {
        let text = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        serde_json::from_str(&text).expect("the model that generated this crate is JSON")
    }

    /// Every operation shape name the model declares, paired with whether it carries
    /// `@readonly`.
    fn modelled_operations(model: &serde_json::Value) -> Vec<(String, bool)> {
        model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes")
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, shape)| {
                let read_only = shape["traits"]
                    .as_object()
                    .is_some_and(|traits| traits.contains_key(READONLY_TRAIT));
                id.split('#')
                    .nth(1)
                    .map(|name| (name.to_string(), read_only))
            })
            .collect()
    }

    /// RULE: every modelled operation of this service is served through the audited table, so
    /// no request this service can serve is served by a path that records nothing.
    ///
    /// The names come from the MODEL rather than from a second hand list, so an operation
    /// added to the model and not to the table above fails here instead of being served
    /// unrecorded — or, since this table is the one the definition routes from, not served at
    /// all.
    #[test]
    fn every_modelled_operation_is_served_audited() {
        let operations = modelled_operations(&model());
        assert!(
            !operations.is_empty(),
            "case setup: the model must declare operations, got none"
        );
        let table = audited_table(&Arc::new(::engine::InMemoryEngine::new()));
        for (operation, _) in operations {
            assert!(
                table.get(&operation).is_some(),
                "case {operation:?}: every modelled operation must be served through the \
                 audited table"
            );
        }
    }

    /// RULE: the read/write kind a record reports agrees with the model wherever the model
    /// states one — an operation marked `@readonly` is recorded as a call that only REPORTED
    /// state, and one the model does not mark is not forced either way by the trait.
    ///
    /// Read off the model, so an operation whose trait says one thing and whose row says
    /// another fails here rather than recording a read as a change in event history.
    #[test]
    fn a_modelled_readonly_operation_is_recorded_as_a_report() {
        let declared: Vec<String> = modelled_operations(&model())
            .into_iter()
            .filter_map(|(operation, read_only)| read_only.then_some(operation))
            .collect();
        assert!(
            !declared.is_empty(),
            "case setup: the model must declare @readonly operations, got none"
        );
        for operation in declared {
            assert!(
                records_read_only(&operation),
                "case {operation:?}: an operation the model marks @readonly must be recorded \
                 as a reporting call, got {:?}",
                call_kind(&operation)
            );
        }
    }
}
