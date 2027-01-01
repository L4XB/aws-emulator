// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every call it serves is a management event of
//! `sts.amazonaws.com`, recorded in the account's event history where CloudTrail's
//! `LookupEvents` reads it.
//!
//! Every control-plane call of an account is a management event — read-only calls
//! included — which makes the recording a property of SERVING a call and not of any one
//! operation, so it is not written per handler. The shared wrapper
//! ([`service_common::audited_operation`]) is handed the deserialized input before the
//! handler runs, the handler's own `Result` after, and the rendered response last; this
//! module is only what THIS service contributes to each record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]);
//! * the Region and the account the call was served for;
//! * the members whose values its records LEAVE OUT ([`OMITTED_MEMBERS`]);
//! * the IAM identity each call ACTS ON, as the record's resource list
//!   ([`IDENTITY_ARN_MEMBERS`]);
//! * the transitive session tags a chained mint INHERITS, which no member of the request
//!   carries ([`CHAINING_OPERATIONS`]);
//! * the SESSION a call made with temporary credentials was made BY, read off the
//!   account's session directory (see [`SecurityTokenAudit::recorded_session`]); and
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot read
//!   off a request, so it is stated per operation in [`audited_table`].
//!
//! Every request this service serves reaches that table, because it is the table
//! [`crate::service::EmulatedService::override_operation`] serves every modelled action
//! from, so no request can be served by a path that records nothing.
//!
//! A call this emulator has not implemented answers 501 and is NOT recorded: the wrapper
//! drops it, because event history is the record of the calls an account's APIs actually
//! served.

use std::sync::Arc;

use service_common::audited_operation::{AuditedService, AuditedTable, CallKind};
use service_common::management_events::{
    AuditedResource, ManagementEventLog, RecordedSession, ServedApiCall,
};
use smithy_server_runtime::{OperationContext, OperationRoutingTable, PreDispatchProtocol};

/// The `eventSource` every record of this service carries: this service's endpoint prefix
/// (`smithy_query(query="service_info")` -> `endpointPrefix: sts`) in the
/// `<prefix>.amazonaws.com` form CloudTrail stamps on every event.
pub const EVENT_SOURCE: &str = "sts.amazonaws.com";

/// The Region a record reports for a call whose request carries no credential scope to
/// read one from — the Region a generated emulator defaults to, which is also the Region
/// a lookup made with a default-configured SDK reports its events from.
const DEFAULT_REGION: &str = "us-east-1";

/// The request and response members this service's records LEAVE OUT — no key for them in
/// `requestParameters` / `responseElements` at all, as against a key carrying CloudTrail's
/// redaction literal.
///
/// Every one of them is credential material: the secret half of a session this service
/// minted, the session token that authorises calls under it, and the three caller-supplied
/// bearer artefacts a federated assume is authenticated by. The model marks four of them
/// `@sensitive` (`smithy_query(query="shape", shape="Credentials")` reports
/// `SecretAccessKey` as `sensitive: true`, and the same holds for
/// `AssumeRoleWithWebIdentityRequest$WebIdentityToken`,
/// `AssumeRoleWithSAMLRequest$SAMLAssertion` and
/// `GetDelegatedAccessTokenRequest$TradeInToken`); `SessionToken` is here because a holder
/// of it can sign requests as the session, which is exactly what makes the secret one.
///
/// WHY omitted rather than redacted: the record of an STS call carries no trace of the
/// credential material the call minted or was given, not even a placeholder saying a value
/// was there — which is what lets a client prove the NEGATIVE, that a session's secrets
/// were never persisted into event history. The set is by member NAME, so it holds for
/// every operation that carries a member of that name.
pub const OMITTED_MEMBERS: &[&str] = &[
    "SecretAccessKey",
    "SessionToken",
    "WebIdentityToken",
    "SAMLAssertion",
    "TradeInToken",
];

/// The input members of this service's model that name the IAM identity a call ACTS ON,
/// each carrying that identity's ARN: the role a session is assumed of
/// (`AssumeRoleRequest$RoleArn`, and the member of the same name on
/// `AssumeRoleWithSAMLRequest` and `AssumeRoleWithWebIdentityRequest`) and the provider a
/// federated assume is authenticated by (`AssumeRoleWithSAMLRequest$PrincipalArn`, "the
/// Amazon Resource Name (ARN) of the SAML provider in IAM that describes the IdP").
///
/// Named in the spelling a record reports them in — CloudTrail's lower-first-letter form of
/// the modelled member — because that is the document
/// ([`AuditedService::resources`]) reads them out of. A member name rather than an
/// operation each: whichever operation carries one of these, the identity it names is the
/// one the call acts on, so an operation the model adds later names its identity the moment
/// it serves a call.
const IDENTITY_ARN_MEMBERS: &[&str] = &["roleArn", "principalArn"];

/// The service namespace of every ARN that names an IAM identity.
const IAM_VENDOR: &str = "iam";

/// The operations whose new session INHERITS the transitive session tags of the session
/// that MADE the call: "if you used temporary credentials to perform this operation, the
/// new session inherits any transitive session tags from the calling session"
/// (`AssumeRoleRequest$Tags`, this service's model).
///
/// One row, and the set is stated rather than the operation assumed: role chaining is an
/// assume made WITH a session, and the federated assumes are authenticated by an external
/// assertion rather than by a session, so there is no calling session for them to inherit
/// from.
const CHAINING_OPERATIONS: &[&str] = &["AssumeRole"];

/// The member a record of a chained mint reports the INHERITED transitive session tags
/// under, as a map of each tag's key to its value.
const INCOMING_TRANSITIVE_TAGS: &str = "incomingTransitiveTags";

/// The type CloudFormation names the IAM resource `arn` addresses, or `None` for an ARN
/// that names no IAM identity — which is what a record's resource list is keyed by, beside
/// the ARN itself.
///
/// Read off the ARN rather than off the member that carried it: the member says which
/// identity the call acts on, and the ARN says what KIND of identity that is, so a member
/// given a role ARN and one given a provider ARN are each typed for what they name.
fn iam_resource_type(arn: &str) -> Option<&'static str> {
    if ::service_common::arn::vendor(arn) != Some(IAM_VENDOR) {
        return None;
    }
    match ::service_common::arn::resource_type(arn)? {
        "role" => Some("AWS::IAM::Role"),
        "user" => Some("AWS::IAM::User"),
        "saml-provider" => Some("AWS::IAM::SAMLProvider"),
        "oidc-provider" => Some("AWS::IAM::OIDCProvider"),
        _ => None,
    }
}

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail reads, and the sessions it names come from the directory in that same engine
/// — so it is generic over the engine type exactly as the service is.
pub struct SecurityTokenAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> SecurityTokenAudit<Eng> {
    /// Build the recorder from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The account's log in that engine, or `None` for an engine that carries none.
    fn log(&self) -> Option<::engine::ServiceState<ManagementEventLog>> {
        management_event_log(&*self.engine)
    }
}

impl<Eng: Send + Sync + 'static> AuditedService for SecurityTokenAudit<Eng> {
    fn record(
        &self,
        call: ServedApiCall,
        answered_as: &str,
    ) -> Option<::service_common::api_call_events::DeliveredApiCall> {
        let Some(log) = self.log() else {
            // Not silent: an unrecorded call leaves no trace in the log by definition, so
            // it leaves one here instead.
            ::tracing::warn!(
                operation = call.event_name,
                "the engine carries no management-event log: the call was served unrecorded"
            );
            return None;
        };
        // The record, and the event the account's CloudTrail fans out for it while a trail
        // of the Region is logging calls of its kind; publishing it is the wrapper's.
        // The guard is BOUND rather than used as a temporary: a local is released before
        // the handle it borrows, which a temporary at the end of this block would not be.
        let mut recording = log.lock();
        recording.record_delivered(
            call,
            ::std::time::SystemTime::now(),
            answered_as.to_string(),
        )
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // A call to THIS service can be made with a session this service minted — a chained
        // assume, or a `GetCallerIdentity` under a role session — so its record names that
        // session exactly as another service's record of a session call does.
        crate::state::session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }

    fn event_source(&self) -> &'static str {
        EVENT_SOURCE
    }

    fn region(&self, ctx: &OperationContext<'_>) -> String {
        // The Region the request was signed for: a caller reaching a regional endpoint of
        // this service is answered — and recorded — in that Region, which is the Region a
        // lookup made by the same client reports its events from.
        ::emulator_server::sigv4_credential_scope(&ctx.parts().headers)
            .map(|scope| scope.region)
            .unwrap_or_else(|| DEFAULT_REGION.to_string())
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

    /// The IAM identity each call ACTS ON, which is what a lookup by `ResourceName` or
    /// `ResourceType` joins a record of this service to: the role a session is assumed of,
    /// and the provider a federated assume was vouched for by
    /// ([`IDENTITY_ARN_MEMBERS`]). A session this service MINTS is no resource of the
    /// account, so a record names what the call addressed and never what it handed out.
    fn resources(
        &self,
        operation: &str,
        request_parameters: &::serde_json::Value,
        region: &str,
    ) -> Vec<AuditedResource> {
        // The identity is named by the ARN the request carried, whichever operation carried
        // it, and the Region is no part of an IAM ARN — an IAM resource is global — so
        // neither of these decides anything here.
        let _ = (operation, region);
        let mut acted_on = Vec::new();
        for member in IDENTITY_ARN_MEMBERS {
            let Some(arn) = request_parameters.get(*member).and_then(|named| named.as_str())
            else {
                continue;
            };
            if let Some(resource_type) = iam_resource_type(arn) {
                acted_on.push(AuditedResource::new(resource_type, arn));
            }
        }
        acted_on
    }

    fn recorded_parameters(
        &self,
        operation: &str,
        rendered: ::serde_json::Value,
        ctx: &OperationContext<'_>,
    ) -> ::serde_json::Value {
        // Every member the caller submitted, and — for a mint that CONTINUES a role chain —
        // the transitive session tags it inherits from the session that made the call. That
        // set is a fact about the CALLING SESSION, so no rendering of the request can hold
        // it, and it is the only place a reader of event history learns which tags a chained
        // session carries that its own request did not ask for.
        if !CHAINING_OPERATIONS.contains(&operation) {
            return rendered;
        }
        let access_key_id = ::service_common::request_access_key_id(ctx.parts());
        let inherited = crate::state::session_transitive_tags(&*self.engine, &access_key_id);
        if inherited.is_empty() {
            return rendered;
        }
        let incoming: ::serde_json::Map<String, ::serde_json::Value> = inherited
            .into_iter()
            .map(|(key, value)| (key, ::serde_json::Value::String(value)))
            .collect();
        let mut reported = rendered;
        if let Some(members) = reported.as_object_mut() {
            members.insert(
                INCOMING_TRANSITIVE_TAGS.to_string(),
                ::serde_json::Value::Object(incoming),
            );
        }
        reported
    }

    fn sensitive_members(&self) -> &'static [&'static str] {
        // Nothing is redacted to the placeholder literal: what this service withholds, it
        // withholds by OMISSION (see [`OMITTED_MEMBERS`]).
        &[]
    }

    fn omitted_members(&self) -> &'static [&'static str] {
        OMITTED_MEMBERS
    }
}

/// The account's management-event log in the shared engine.
///
/// A SHARED type ([`service_common::management_events::ManagementEventLog`]) and not a
/// field of this service's own state: CloudTrail reports the management calls of every
/// service, and the service that served a call is the only one that knows it happened, so
/// recorder and reporter reach one log rather than two copies of it.
pub fn management_event_log<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ManagementEventLog>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ManagementEventLog>)
}

/// The envelope a pre-dispatch failure of one of this service's operations renders in:
/// this service speaks `awsQuery` (not the EC2 dialect), which is the same value the
/// generated per-operation shim passes.
const QUERY_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Query { ec2: false };

/// A call that only REPORTS state, as the table's rows name that kind.
const fn reports() -> CallKind {
    CallKind::Reporting
}

/// A call that CHANGES the account's resources.
const fn mutates() -> CallKind {
    CallKind::Mutating
}

/// Serve one operation of this service audited, as a call of the stated kind: `reports`
/// for an operation that only REPORTS state, `mutates` for one that CHANGES the account's
/// resources — which is the event's `readOnly`, and what a lookup can filter on.
///
/// Each operation is served behind one more wrapper, OUTSIDE the audited call: this
/// service states a refused request with the value as SUBMITTED and names the request in
/// its error envelope (see [`super::StatedPerOperation`]). That wrapper changes how a
/// response is RENDERED only, so the record the audited call writes still reports the
/// operation's own input and output.
macro_rules! audited {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident => $kind:ident ),* $(,)?
    ) => {{
        $(
            $table.serve_behind(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                $kind(),
                |audited, _pre_dispatch| super::StatedPerOperation::new(audited),
            );
        )*
    }};
}

/// Every modelled operation of this service, each constructed from the shared engine and
/// served behind the audit recorder.
///
/// EVERY one is here, the ones this emulator has not implemented included: a stub answers
/// 501 and the wrapper records nothing for it, so an operation implemented later is
/// auditable the moment it serves a call rather than when someone remembers to add it.
///
/// The kind per row is the operation's own semantics: `reports` for the ones that answer a
/// question about a credential, a message or a provider's published keys and change nothing
/// — `GetCallerIdentity`, `GetAccessKeyInfo`, `DecodeAuthorizationMessage` and
/// `GetTrustBundles` — and `mutates` for every operation that MINTS a credential the account
/// then holds, which is every assume, every token vend, every certificate and context issued
/// and the delegated-access trade.
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let recorder = Arc::new(SecurityTokenAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, QUERY_ENVELOPE);
    audited!(
        table, engine,
        assume_role::AssumeRole => mutates,
        assume_role_with_saml::AssumeRoleWithSAML => mutates,
        assume_role_with_web_identity::AssumeRoleWithWebIdentity => mutates,
        assume_root::AssumeRoot => mutates,
        decode_authorization_message::DecodeAuthorizationMessage => reports,
        get_access_key_info::GetAccessKeyInfo => reports,
        get_caller_identity::GetCallerIdentity => reports,
        get_certificate::GetCertificate => mutates,
        get_delegated_access_token::GetDelegatedAccessToken => mutates,
        get_federation_token::GetFederationToken => mutates,
        get_scoped_credentials::GetScopedCredentials => mutates,
        get_session_token::GetSessionToken => mutates,
        get_trust_bundles::GetTrustBundles => reports,
        get_web_identity_token::GetWebIdentityToken => mutates,
        issue_workload_identity_context::IssueWorkloadIdentityContext => mutates,
    );
    table.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The recorder over an engine that carries no store: every reading below is off the
    /// PARAMETERS, and an engine is needed only to construct it.
    fn recorder() -> SecurityTokenAudit<()> {
        SecurityTokenAudit::new(Arc::new(()))
    }

    /// The type each kind of IAM identity ARN is recorded as.
    ///
    /// The kinds are the resource prefixes IAM's own ARNs carry — `role/`, `user/`,
    /// `saml-provider/` and `oidc-provider/`, the forms this service's `RoleArn` and
    /// `PrincipalArn` members are documented with (`AssumeRoleRequest$RoleArn`,
    /// `AssumeRoleWithSAMLRequest$PrincipalArn`,
    /// `AssumeRoleWithWebIdentityRequest$RoleArn`) — and the rows include the kinds no
    /// recorded call of this issue named.
    #[test]
    fn an_iam_identity_is_typed_by_the_kind_its_arn_names() {
        let account = ::engine::emulator_account_id();
        // (case, the ARN, the type a record carries for it)
        let rows = [
            (
                "a role",
                format!("arn:aws:iam::{account}:role/analyst"),
                Some("AWS::IAM::Role"),
            ),
            (
                "a role at a path",
                format!("arn:aws:iam::{account}:role/team/analyst"),
                Some("AWS::IAM::Role"),
            ),
            (
                "a user",
                format!("arn:aws:iam::{account}:user/auditor"),
                Some("AWS::IAM::User"),
            ),
            (
                "a SAML provider",
                format!("arn:aws:iam::{account}:saml-provider/corporate"),
                Some("AWS::IAM::SAMLProvider"),
            ),
            (
                "an OIDC provider",
                format!("arn:aws:iam::{account}:oidc-provider/accounts.example.com"),
                Some("AWS::IAM::OIDCProvider"),
            ),
            (
                "a policy, which names no identity",
                format!("arn:aws:iam::{account}:policy/ReadOnly"),
                None,
            ),
            (
                "another vendor's resource",
                format!("arn:aws:s3:::{account}-bucket"),
                None,
            ),
            ("no ARN at all", "analyst".to_string(), None),
        ];
        for (case, arn, expected) in rows {
            assert_eq!(
                iam_resource_type(&arn),
                expected,
                "case {case:?}: expected {arn} typed {expected:?}, got {:?}",
                iam_resource_type(&arn)
            );
        }
    }

    /// The resource list a record carries: the identity the call's own parameters name, and
    /// none for a call whose parameters name no identity.
    #[test]
    fn a_record_names_the_identity_its_parameters_addressed() {
        let account = ::engine::emulator_account_id();
        let role = format!("arn:aws:iam::{account}:role/analyst");
        let provider = format!("arn:aws:iam::{account}:saml-provider/corporate");
        // (case, the operation, its recorded parameters, the resources the record names)
        let rows = [
            (
                "an assume of a role",
                "AssumeRole",
                ::serde_json::json!({ "roleArn": role, "roleSessionName": "analyst" }),
                vec![AuditedResource::new("AWS::IAM::Role", role.clone())],
            ),
            (
                "a federated assume, which names the role and the provider that vouched",
                "AssumeRoleWithSAML",
                ::serde_json::json!({ "roleArn": role, "principalArn": provider }),
                vec![
                    AuditedResource::new("AWS::IAM::Role", role.clone()),
                    AuditedResource::new("AWS::IAM::SAMLProvider", provider.clone()),
                ],
            ),
            (
                "a call that names no identity",
                "GetCallerIdentity",
                ::serde_json::json!({}),
                Vec::new(),
            ),
            (
                "a call whose identity member carries no ARN",
                "AssumeRole",
                ::serde_json::json!({ "roleArn": "analyst" }),
                Vec::new(),
            ),
        ];
        for (case, operation, parameters, expected) in rows {
            let named = recorder().resources(operation, &parameters, DEFAULT_REGION);
            assert_eq!(
                named, expected,
                "case {case:?}: expected the record to name {expected:?}, got {named:?}"
            );
        }
    }
}
