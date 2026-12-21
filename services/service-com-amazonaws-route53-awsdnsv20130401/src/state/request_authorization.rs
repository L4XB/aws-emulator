// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request perform the action it asks for on a hosted zone's resource
//! record sets — the authorization step the record-set operations take BEFORE they read or
//! write anything.
//!
//! AWS decides authorization at the IAM layer, ahead of the service looking at the request's
//! own input, so a caller whose identity-based policies do not grant the action is told it is
//! not authorized rather than told anything about the zone it named, and the call changes
//! nothing — a batch that carries one entry the grant does not cover applies none of its
//! entries, because the decision is taken for the batch as a whole before any of it is
//! applied. Route 53 answers such a caller with the `AccessDenied` code
//! ([`crate::scaffolded::Scaffolded::access_denied`], HTTP 403), the code its model declares
//! for no operation.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for: the session STS minted
//!    that key for (the same place `sts:GetCallerIdentity` answers from, so the principal a
//!    refusal blames is the one the caller reads back for the credentials it signed with),
//!    else the IAM user that owns the long-term key, else the account's own published
//!    credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    principal and the permissions boundary that caps them, read through the IAM service's
//!    OWN accessors (`principal_policies`, `permissions_boundary_document`), where the
//!    collection rule itself lives — so a policy `iam:PutRolePolicy` wrote takes effect on the
//!    next request and deleting it lifts it again;
//! 3. **the decision** — [`::service_common::iam_authorization`], the tree's ONE evaluation of
//!    those documents against `(action, resource, condition context)`, so this service and
//!    every other one handed the same documents answer alike: an explicit `Deny` wins,
//!    otherwise an `Allow` about the request grants it, and with neither the request falls to
//!    IAM's default deny.
//!
//! Only the store LOOKUPS live here; neither the decision nor the refusal's wording does.
//!
//! ## What the decision is made about
//!
//! The ACTION is `route53:<OperationName>` — this service's `arnNamespace`
//! (`smithy_query(query="service_info")`) in front of the operation the request named.
//!
//! The RESOURCE is the HOSTED ZONE the request addresses, by the ARN that zone is identified
//! by ([`crate::state::hosted_zone_arn`]): a Route 53 resource record set is not a resource of
//! its own, so every action over the record sets of a zone is scoped to the zone's ARN. It is
//! built from the id the REQUEST carried rather than from a stored record, so the decision
//! does not depend on whether that zone exists — which is also what keeps a refused call from
//! telling an unauthorized caller whether it does.
//!
//! The CONDITION CONTEXT is what the request's batch materialises
//! ([`RecordSetScope`]): the normalized record names it names, the record types it names and
//! the change actions it asks for, which are the condition keys that scope an action over a
//! zone's record sets. Those are MULTI-VALUED keys — one request names as many records as its
//! batch carries entries — so each is passed as one `(key, value)` pair per value and is
//! decided under IAM's set qualifiers (`ForAllValues:` / `ForAnyValue:`), which is exactly the
//! grant shape that delegates part of a zone: every value the batch carries has to be covered
//! for a `ForAllValues:` clause to hold, so one entry outside the grant withholds it from the
//! whole batch.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither STS nor
//!   IAM holds a record for resolves to the account's own identity, which is not a principal
//!   the IAM store holds policies for — the position AWS account root credentials are in. Such
//!   a request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to this account, so the IAM store holds no document for it;
//!   refusing on a grant this emulator cannot see would deny access AWS permits. An explicit
//!   `Deny` in a document that CAN be read still refuses, and a permissions boundary the store
//!   DOES hold still caps the grant.
//! * **An engine carrying no STS or IAM store**, where no session and no role can exist.
//!
//! An expired session credential speaks for nobody: it carries no documents and no principal
//! spelling, so every action it asks for is refused. (A session the authenticating layer has
//! already refused never reaches a handler at all.)
//!
//! Resolving the caller goes through the token service's own resolution, which first
//! materialises the session expiries the clock has already made due; that write is owed at the
//! same instant whether or not anybody called, which is why a REPORTING operation of this
//! service may take this decision too.

use std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

/// The IAM service prefix this service's actions carry (`route53:ChangeResourceRecordSets`).
///
/// It is this service's ARN namespace — `smithy_query(query="service_info")` ->
/// `awsService.arnNamespace` — so the action a refusal names is the one a policy grants.
pub const ACTION_PREFIX: &str = "route53";

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// The condition key carrying the record names a request names, each in its NORMALIZED form
/// ([`normalized_record_name`]). Normalizing is what lets a grant written for one name cover
/// every spelling of that name a request may carry.
const NORMALIZED_RECORD_NAMES_KEY: &str = "route53:ChangeResourceRecordSetsNormalizedRecordNames";

/// The NORMALIZED form of the record name `name`, which is what the condition key carries.
///
/// It is the canonical spelling this service holds every DNS name in
/// ([`crate::state::canonical_dns_name`]) — lower-cased, with every octet outside the plain set
/// written as its octal escape — without the trailing root dot, so the value a grant is written
/// against is the domain name itself. Both halves are what make one grant cover every spelling
/// of one name: "Route 53 treats www.example.com (without a trailing dot) and www.example.com.
/// (with a trailing dot) as identical" (`ResourceRecordSet$Name`), and a name's letters name
/// the same record set in either case.
fn normalized_record_name(name: &str) -> String {
    let mut canonical = crate::state::canonical_dns_name(name);
    if canonical.ends_with('.') {
        canonical.pop();
    }
    canonical
}

/// The condition key carrying the DNS record types a request names.
const RECORD_TYPES_KEY: &str = "route53:ChangeResourceRecordSetsRecordTypes";

/// The condition key carrying the change actions a request asks for (`CREATE`, `DELETE`,
/// `UPSERT`).
const ACTIONS_KEY: &str = "route53:ChangeResourceRecordSetsActions";

/// The condition keys this gate can answer for, whether or not the request carries a value for
/// each: the keys that scope an action over a hosted zone's resource record sets. A key
/// outside this set leaves its statement UNDECIDED, which never grants and never weakens a
/// deny; a key inside it that the request carries no value for gets IAM's empty-set reading,
/// under which a `ForAllValues:` clause holds and a `ForAnyValue:` one does not.
const PUBLISHED_CONDITION_KEYS: &[&str] =
    &[NORMALIZED_RECORD_NAMES_KEY, RECORD_TYPES_KEY, ACTIONS_KEY];

/// The condition-key values one request's batch materialises.
///
/// Built by the handler from its OWN input — a change batch names an action, a record name and
/// a record type per change, a protection batch a name and a type per entry, and a listing
/// names none of them — and handed to [`authorize`] as the context the decision is made with.
/// The values are a SET: a key is multi-valued, and two entries naming one record name
/// contribute one value, so the context a long batch carries stays as small as the distinct
/// values in it. Reading a batch is O(batch), so a handler builds it only once that batch's
/// own LENGTH bound has been applied.
#[derive(Debug, Clone, Default)]
pub struct RecordSetScope {
    /// The `(key, value)` pairs, sorted and deduplicated — one per distinct value of each key.
    values: Vec<(String, String)>,
}

impl RecordSetScope {
    /// An empty scope: a request whose input names no record at all.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add the record set at `name` of type `rr_type`, as one entry of the batch names it.
    ///
    /// The name is normalized ([`normalized_record_name`]) because that is the form the key
    /// carries; the type is taken as the request spells it, which the modelled `RRType` enum
    /// already fixes to one spelling per type.
    pub fn record(&mut self, name: &str, rr_type: &str) {
        self.add(NORMALIZED_RECORD_NAMES_KEY, &normalized_record_name(name));
        self.add(RECORD_TYPES_KEY, rr_type);
    }

    /// Add the change action `action` one entry of the batch asks for.
    pub fn action(&mut self, action: &str) {
        self.add(ACTIONS_KEY, action);
    }

    /// Record one value of one key, keeping the set sorted and free of duplicates.
    fn add(&mut self, key: &str, value: &str) {
        let pair = (key.to_string(), value.to_string());
        if let Err(position) = self.values.binary_search(&pair) {
            self.values.insert(position, pair);
        }
    }
}

/// An authorization refusal: who was refused, which action, on which resource, and which of
/// IAM's rules withheld the grant.
#[derive(Debug, Clone)]
pub struct Denied {
    /// The principal the request speaks for, as `sts:GetCallerIdentity` reports it.
    principal: String,
    /// The IAM action the request asked for.
    action: String,
    /// The ARN the request addressed.
    resource: String,
    /// Why the grant was withheld, as the refusal's closing clause words it.
    reason: String,
}

impl Denied {
    /// The refusal in IAM's own wording: the principal the credential speaks for, the action
    /// the request asked for, the resource it addressed and which of IAM's rules refused.
    /// Every value in it comes from the request and from the stored policies, through the
    /// tree's one spelling of this sentence
    /// ([`iam::not_authorized_by_identity_policy`]).
    #[must_use]
    pub fn message(&self) -> String {
        iam::not_authorized_by_identity_policy(
            &self.principal,
            &self.action,
            &self.resource,
            &self.reason,
        )
    }
}

/// Whether IAM lets this request perform the action of `operation` on the resource record sets
/// of the hosted zone the request addressed.
///
/// `operation` is the operation's own name ([`smithy_server_runtime::Operation::NAME`]), which
/// is the action the request asked for; `hosted_zone_id` is the id the request carried, in
/// either spelling the API accepts; `scope` is what that request's batch materialises
/// ([`RecordSetScope`]).
///
/// `Ok(())` for a request IAM permits and for every caller this gate does not bound (see the
/// module docs); `Err` carries the refusal, which the handler answers as `AccessDenied`. Call
/// it BEFORE this service's store is locked: the caller is resolved against two other
/// services' stores, and no handler holds two services' locks at once.
pub fn authorize<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    hosted_zone_id: &str,
    scope: &RecordSetScope,
) -> Result<(), Denied> {
    let action = iam::iam_action(ACTION_PREFIX, operation);
    let resource = crate::state::hosted_zone_arn(hosted_zone_id);
    let caller = caller(engine, ctx);
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no such
    // element, and Route 53 publishes no resource-based policy over a hosted zone, so the
    // decision below rests on the action, the resource and the condition context.
    let request = iam::Request::new(&action, &resource, &caller.principals)
        .with_context(&scope.values)
        .with_published_keys(PUBLISHED_CONDITION_KEYS);
    let identity_said = iam::identity_decision(&caller.documents, &request);
    // The decision is taken FIRST, so an explicit `Deny` in a document that CAN be read
    // refuses the request whatever else the principal carries — including a grant this
    // emulator cannot read, which only lifts the DEFAULT deny of a request no readable
    // statement allows (see the module docs).
    if identity_said == Decision::Denied {
        return Err(caller.refused(&action, &resource, iam::IDENTITY_POLICY_EXPLICIT_DENY));
    }
    let granted =
        iam::is_allowed(identity_said, Decision::NotStated) || caller.identity_is_unbounded();
    if !granted {
        return Err(caller.refused(&action, &resource, &iam::no_identity_policy_allows(&action)));
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy can
    // grant" (IAM, permissions boundaries): a grant the boundary does not also allow is not a
    // permission the principal has. The account's own credential carries none.
    if let Some(boundary) = &caller.boundary {
        let reason = match iam::identity_decision(::std::slice::from_ref(boundary), &request) {
            Decision::Allowed => return Ok(()),
            // An explicit deny is a fact about the boundary document, so the refusal names
            // it; a boundary that merely states nothing withheld the grant the identity-based
            // policies gave.
            Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
            Decision::NotStated => iam::no_permissions_boundary_allows(&action),
        };
        return Err(caller.refused(&action, &resource, &reason));
    }
    Ok(())
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// Every spelling of the principal: the session ARN STS reports, and the ARN of the IAM
    /// role behind an assumed-role session.
    principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose document
    /// this emulator holds.
    boundary: Option<String>,
    /// Set when this request presents the account's own published credential, which holds no
    /// IAM policies (see the module docs).
    account_credential: bool,
    /// Set when the principal has a policy attached whose document the IAM store does not
    /// hold — an AWS-managed policy (see the module docs).
    unreadable_attachment: bool,
}

impl Caller {
    /// Whether nothing the identity-based decision found can refuse this caller once no
    /// readable document DENIES the action: the account's own credential, which holds no IAM
    /// policies, or a principal carrying a grant this emulator cannot read.
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// This caller's refusal of one action on one resource.
    fn refused(&self, action: &str, resource: &str, reason: &str) -> Denied {
        Denied {
            principal: self.arn.clone(),
            action: action.to_string(),
            resource: resource.to_string(),
            reason: reason.to_string(),
        }
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's own
    /// accessors: the documents in force on it, whether it carries an attachment whose document
    /// this emulator cannot read, and the permissions boundary that caps it.
    fn read_policies_of(
        &mut self,
        store: &::service_com_amazonaws_iam_awsidentitymanagementv20100508::ComAmazonawsIamAwsidentitymanagementv20100508State,
        identity_arn: &str,
    ) {
        if let Some(policies) = store.principal_policies(identity_arn) {
            self.documents = policies.documents;
            // An attachment the collection resolved no document for is an entry of AWS's own
            // catalog this emulator does not carry: a grant it cannot read.
            self.unreadable_attachment = !policies.uncarried.is_empty();
        }
        self.boundary = store.permissions_boundary_document(identity_arn);
    }
}

/// The principal this request speaks for, with the identity-based policies in force on it.
fn caller<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Caller {
    let access_key_id = ::engine::extract_akid(&ctx.parts().headers);
    let identity = match sts_store::service_state(engine) {
        Some(sts) => sts_store::resolve_caller(
            &mut sts.lock(),
            &access_key_id,
            SystemTime::now(),
            ctx.credential_store(),
        ),
        // No STS store on this engine: the only identity a request can present is the
        // account's own published credential.
        None => Ok(sts_store::ambient_identity()),
    };
    let identity = match identity {
        Ok(identity) => identity,
        // The session credential has expired, so it speaks for nobody: no documents, no
        // principal spelling, and every action it asks for falls to the default deny. The key
        // id it presented is NOT quoted back — this module echoes no value of the request —
        // and in the assembled emulator the layer that authenticates a request refuses an
        // expired credential before any handler runs.
        Err(_expired) => {
            return Caller {
                arn: EXPIRED_CREDENTIAL_PRINCIPAL.to_string(),
                principals: Vec::new(),
                documents: Vec::new(),
                boundary: None,
                account_credential: false,
                unreadable_attachment: false,
            };
        }
    };

    let mut caller = Caller {
        account_credential: sts_store::identity_is_account_credential(&identity.arn),
        principals: vec![identity.arn.clone()],
        arn: identity.arn,
        documents: Vec::new(),
        boundary: None,
        unreadable_attachment: false,
    };
    let Some(iam) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam.lock();
    // A LONG-TERM access key: STS's store holds SESSIONS, so its answer for a key it never
    // minted is the account's ambient identity — but IAM's store maps an access key id to the
    // user that owns it (`access_keys`, the map IAM's own `GetUser` resolves a caller
    // through), so a request signed with one speaks for THAT user and is judged on the user's
    // policies rather than served as the account. A key the IAM store does not hold either
    // really is the account's own published credential.
    if caller.account_credential {
        if let Some(user) = store
            .access_keys
            .get(&access_key_id)
            .and_then(|record| store.users.get(&record.user_key))
        {
            caller.account_credential = false;
            caller.arn = user.arn.clone();
            caller.principals = vec![user.arn.clone()];
        }
    }
    if let Some(role_name) = ::service_common::iam_role::assumed_role_session_role_name(&caller.arn)
    {
        // An assumed-role session's permissions are the ROLE's, and the role is addressed by
        // the ARN the account holds it under — which carries its PATH, where the session ARN
        // does not.
        if let Some(held) = store.roles.get(&iam_store::name_key(role_name)) {
            let role_arn = held.arn.clone();
            caller.principals.push(role_arn.clone());
            caller.read_policies_of(&store, &role_arn);
        }
    } else if ::service_common::iam_role::user_name(&caller.arn).is_some() {
        // An IAM user's permissions are its own, under the ARN it was resolved by.
        let user_arn = caller.arn.clone();
        caller.read_policies_of(&store, &user_arn);
    }
    caller
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The decision one stored document reaches about an action on a hosted zone, through the
    /// shared evaluator this gate consults — asked here only to pin which CONTEXT this gate
    /// hands it. The whole decision end to end, over the wire, is pinned by
    /// `tests/all/record_set_request_authorization.rs`.
    fn decision(document: &str, action: &str, scope: &RecordSetScope) -> Decision {
        let resource = crate::state::hosted_zone_arn("Z1D633PJN98FT9");
        iam::identity_decision(
            &[document.to_string()],
            &iam::Request::new(action, &resource, &[])
                .with_context(&scope.values)
                .with_published_keys(PUBLISHED_CONDITION_KEYS),
        )
    }

    /// A scope over one change: the action it asks for, the record it names and that record's
    /// type.
    fn scope_of(changes: &[(&str, &str, &str)]) -> RecordSetScope {
        let mut scope = RecordSetScope::new();
        for (action, name, rr_type) in changes {
            scope.action(action);
            scope.record(name, rr_type);
        }
        scope
    }

    /// RULE: the condition keys this gate carries are the ones that scope an action over a
    /// hosted zone's record sets, so a grant scoped by any of them is decided here as IAM
    /// decides it — and a `ForAllValues:` clause holds only while EVERY value the batch
    /// carries is covered.
    #[test]
    fn a_grant_scoped_by_a_published_condition_key_is_decided() {
        let action = iam::iam_action(ACTION_PREFIX, "ChangeResourceRecordSets");
        let one_record = scope_of(&[("CREATE", "Scoped.Example.Test", "TXT")]);
        let two_records = scope_of(&[
            ("CREATE", "scoped.example.test.", "TXT"),
            ("CREATE", "other.example.test.", "TXT"),
        ]);
        let upsert = scope_of(&[("UPSERT", "scoped.example.test.", "TXT")]);
        // (case, the scope the batch materialises, the clause the grant is scoped by, the
        // decision IAM reaches)
        let rows: &[(&str, &RecordSetScope, &str, Decision)] = &[
            (
                "the one name the grant names, however it is spelled",
                &one_record,
                r#"{"ForAllValues:StringEquals":{"route53:ChangeResourceRecordSetsNormalizedRecordNames":["scoped.example.test"]}}"#,
                Decision::Allowed,
            ),
            (
                "a batch that also names another record",
                &two_records,
                r#"{"ForAllValues:StringEquals":{"route53:ChangeResourceRecordSetsNormalizedRecordNames":["scoped.example.test"]}}"#,
                Decision::NotStated,
            ),
            (
                "a grant naming both records",
                &two_records,
                r#"{"ForAllValues:StringEquals":{"route53:ChangeResourceRecordSetsNormalizedRecordNames":["scoped.example.test","other.example.test"]}}"#,
                Decision::Allowed,
            ),
            (
                "the action the batch asks for",
                &one_record,
                r#"{"ForAllValues:StringEquals":{"route53:ChangeResourceRecordSetsActions":["CREATE"]}}"#,
                Decision::Allowed,
            ),
            (
                "an upsert under a grant limited to creating",
                &upsert,
                r#"{"ForAllValues:StringEquals":{"route53:ChangeResourceRecordSetsActions":["CREATE"]}}"#,
                Decision::NotStated,
            ),
            (
                "an upsert under a grant that adds it",
                &upsert,
                r#"{"ForAllValues:StringEquals":{"route53:ChangeResourceRecordSetsActions":["CREATE","UPSERT"]}}"#,
                Decision::Allowed,
            ),
            (
                "the type the batch names",
                &one_record,
                r#"{"ForAllValues:StringEquals":{"route53:ChangeResourceRecordSetsRecordTypes":["TXT"]}}"#,
                Decision::Allowed,
            ),
            (
                "another type",
                &one_record,
                r#"{"ForAllValues:StringEquals":{"route53:ChangeResourceRecordSetsRecordTypes":["MX"]}}"#,
                Decision::NotStated,
            ),
            (
                "a type-scoped grant over a request whose input names no record",
                &RecordSetScope::new(),
                r#"{"ForAllValues:StringEquals":{"route53:ChangeResourceRecordSetsRecordTypes":["TXT"]}}"#,
                Decision::Allowed,
            ),
        ];
        for (case, scope, clause, expected) in rows {
            let document = format!(
                r#"{{"Statement":[{{"Effect":"Allow","Action":"{action}","Resource":"{}","Condition":{clause}}}]}}"#,
                crate::state::hosted_zone_arn("Z1D633PJN98FT9")
            );
            let reached = decision(&document, &action, scope);
            assert_eq!(
                reached, *expected,
                "case {case:?}: expected {expected:?}, got {reached:?}"
            );
        }
    }

    /// RULE: the value the record-name key carries is the name NORMALIZED — lower-cased, every
    /// octet outside the plain set written as its octal escape, and no trailing root dot — so
    /// every spelling of one name is one value a grant can be written against.
    #[test]
    fn a_record_name_is_carried_in_its_normalized_form() {
        // (case, the name a request carries, the value the key carries for it)
        let rows: &[(&str, &str, &str)] = &[
            ("a name already normalized", "www.example.test", "www.example.test"),
            ("the same name fully qualified", "www.example.test.", "www.example.test"),
            ("the same name in mixed case", "WwW.Example.TEST", "www.example.test"),
            ("a zone apex", "Example.Test.", "example.test"),
            ("a deeper label", "api.eu.example.test", "api.eu.example.test"),
            // A wildcard label is written as the octal escape Route 53 presents it by
            // ([`crate::state::canonical_dns_name`]).
            ("a wildcard label", "*.example.test", "\\052.example.test"),
            ("an underscore label", "_dmarc.Example.Test", "_dmarc.example.test"),
        ];
        for (case, carried, expected) in rows {
            let mut scope = RecordSetScope::new();
            scope.record(carried, "TXT");
            let names: Vec<&str> = scope
                .values
                .iter()
                .filter(|(key, _)| key == NORMALIZED_RECORD_NAMES_KEY)
                .map(|(_, value)| value.as_str())
                .collect();
            assert_eq!(
                names,
                vec![*expected],
                "case {case:?}: expected the normalized name {expected:?}, got {names:?}"
            );
        }
    }

    /// RULE: the resource an action over a zone's record sets is judged against is the hosted
    /// ZONE's ARN, so a grant written for one zone covers that zone and no other.
    #[test]
    fn the_resource_judged_against_is_the_hosted_zones_arn() {
        let action = iam::iam_action(ACTION_PREFIX, "CreateResourceRecordSetProtections");
        let granted = crate::state::hosted_zone_arn("Z1D633PJN98FT9");
        let document = format!(
            r#"{{"Statement":[{{"Effect":"Allow","Action":"route53:*","Resource":"{granted}"}}]}}"#
        );
        let scope = scope_of(&[("CREATE", "one.example.test.", "TXT")]);
        let reached = decision(&document, &action, &scope);
        assert_eq!(
            reached,
            Decision::Allowed,
            "case \"the granted zone\": expected the grant to cover it, got {reached:?}"
        );
        let elsewhere = iam::identity_decision(
            ::std::slice::from_ref(&document),
            &iam::Request::new(&action, &crate::state::hosted_zone_arn("Z2ANOTHERZONE1"), &[])
                .with_context(&scope.values)
                .with_published_keys(PUBLISHED_CONDITION_KEYS),
        );
        assert_eq!(
            elsewhere,
            Decision::NotStated,
            "case \"another zone of the same account\": expected no grant, got {elsewhere:?}"
        );
    }

    /// RULE: the action this gate asks about is `route53:<OperationName>`, so a policy scoped
    /// to this service's actions covers every record-set operation of it and nothing outside
    /// it.
    #[test]
    fn the_action_asked_about_carries_this_services_prefix() {
        let document = format!(
            r#"{{"Statement":[{{"Effect":"Allow","Action":"route53:*","Resource":"{}"}}]}}"#,
            crate::state::hosted_zone_arn("Z1D633PJN98FT9")
        );
        let scope = RecordSetScope::new();
        for operation in [
            "ChangeResourceRecordSets",
            "CreateResourceRecordSetProtections",
            "DeleteResourceRecordSetProtections",
            "ListResourceRecordSetProtections",
        ] {
            let action = iam::iam_action(ACTION_PREFIX, operation);
            let reached = decision(&document, &action, &scope);
            assert_eq!(
                reached,
                Decision::Allowed,
                "case {operation:?}: expected route53:* to allow {action}, got {reached:?}"
            );
        }
        let outside = decision(&document, "ec2:DescribeVpcs", &scope);
        assert_eq!(
            outside,
            Decision::NotStated,
            "case \"another service\": expected route53:* to grant nothing outside this \
             service, got {outside:?}"
        );
    }

    /// RULE: the refusal names the principal, the action, the resource the request addressed
    /// and which of IAM's rules refused — every part taken from the request and the stored
    /// policies.
    #[test]
    fn the_refusal_names_the_principal_the_action_and_the_zone() {
        let principal = "arn:aws:sts::000000000000:assumed-role/zone-writer/session-1";
        let action = iam::iam_action(ACTION_PREFIX, "ChangeResourceRecordSets");
        let resource = crate::state::hosted_zone_arn("Z1D633PJN98FT9");
        // (case, the clause the decision closed with)
        let rows: &[(&str, String)] = &[
            (
                "no grant at all",
                iam::no_identity_policy_allows(&action),
            ),
            (
                "an explicit deny",
                iam::IDENTITY_POLICY_EXPLICIT_DENY.to_string(),
            ),
        ];
        for (case, reason) in rows {
            let denied = Denied {
                principal: principal.to_string(),
                action: action.clone(),
                resource: resource.clone(),
                reason: reason.clone(),
            };
            let message = denied.message();
            assert_eq!(
                message,
                format!(
                    "User: {principal} is not authorized to perform: {action} on resource: \
                     {resource} {reason}"
                ),
                "case {case:?}: expected IAM's wording, got {message:?}"
            );
        }
    }
}
