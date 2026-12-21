// SPDX-License-Identifier: CC0-1.0

//! Whether the principal that signed a DATA-PLANE request may perform that call's action
//! on the data stream it addressed.
//!
//! THE RULE: every read and every write this service's data endpoint serves is decided,
//! after the router has authenticated the request and BEFORE anything is read or stored,
//! against the identity-based policies in force on the signing principal. IAM's own order
//! decides it: an explicit `Deny` refuses whatever any grant says, an `Allow` about the
//! request grants it, and a request no readable statement allows falls to IAM's default
//! deny. A refused call performs nothing — no sample is stored and no value is served.
//!
//! The pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for, read from the SAME
//!    record `sts:GetCallerIdentity` answers from ([`sts_store::resolve_caller`]) for a
//!    session credential, else the IAM user that owns a long-term key, else the account's
//!    own published credential, so the principal a refusal blames is the one the caller
//!    reads back for the credentials it signed with;
//! 2. **what that principal may do** — the identity-based documents the IAM store holds
//!    for it and the permissions boundary that caps them, read through the IAM service's
//!    OWN accessors (`principal_policies`, `permissions_boundary_document`), so a document
//!    `iam:PutRolePolicy` wrote takes effect on the next request and deleting it lifts it
//!    again;
//! 3. **the decision and its wording** — [`::service_common::iam_authorization`], the
//!    tree's ONE evaluation of policy documents against `(action, resource)` and the one
//!    sentence a service refuses an unauthorized request with, so this gate and every
//!    other one handed the same documents answer alike.
//!
//! Only the store LOOKUPS live here; neither the decision nor the readings of a principal
//! ARN do. That is the split every other gate in this tree makes, and the lookups stay in
//! this crate because hoisting them into `service-common` would make every service
//! depending on that crate link the IAM and STS service crates.
//!
//! ## What a request is judged against
//!
//! The ACTION is `<arn namespace>:<OperationName>` — this service's `arnNamespace`, which
//! is also the name every request to it is signed under, so the prefix is read off the
//! request's own resolved identity rather than restated here ([`action`]).
//!
//! The RESOURCE is the one the request ADDRESSES, and a data-plane call addresses a data
//! stream by one of the two forms the endpoint takes ([`addressed_resource`]):
//!
//! * the `(assetId, propertyId)` pair names an asset property, so the resource is that
//!   ASSET's ARN (`asset/<assetId>`) and a statement scoped to one asset covers every
//!   property of it;
//! * a `propertyAlias` names the data stream itself, so the resource is that ALIAS, the
//!   name the stream is addressed and published under — which is what lets a policy scope
//!   ingestion and reads by data stream rather than by asset, over the alias namespace a
//!   client lays out.
//!
//! The asset's ARN is built by this crate's own ARN builder, so a statement a caller writes
//! against an ARN a response reported matches the one a decision is taken on, and an alias
//! travels exactly as the request spelled it.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither STS
//!   nor IAM holds a record for resolves to [`sts_store::ambient_identity`], which is not a
//!   principal the IAM store holds policies for — the position AWS account root
//!   credentials are in. Such a request is allowed, and an explicit `Deny` naming it still
//!   refuses.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed
//!   policy belongs to AWS rather than to the account, so the IAM store holds no document
//!   for it; refusing on a grant this emulator cannot see would deny access AWS permits. An
//!   explicit `Deny` in a document that CAN be read still refuses, and a permissions
//!   boundary the store DOES hold still caps the grant.
//!
//! An expired session credential speaks for nobody: it carries no document, so every
//! action it asks for falls to the default deny, and the refusal names that state rather
//! than the key it presented, which this module never quotes back.

use ::std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};
use ::smithy_server_runtime::OperationContext;

use crate::state::{
    ComAmazonawsIotsitewiseAwsiotsitewiseState as SiteWiseState, PropertyReference,
};

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// The IAM action `operation` is published under: this service's own action namespace,
/// which is the name the request was signed for, and then the operation's own name.
///
/// Read off the request's resolved identity rather than restated, so the ARNs this gate
/// decides over and the actions it asks about cannot name two different services.
fn action(ctx: &OperationContext<'_>, operation: &str) -> String {
    iam::iam_action(ctx.identity().signing_name(), operation)
}

/// The `iotsitewise:propertyAlias` condition key, which a policy scopes a data-plane
/// grant by the alias namespace with.
const PROPERTY_ALIAS_KEY: &str = "iotsitewise:propertyAlias";

/// The `iotsitewise:propertyId` condition key, which a policy scopes a data-plane grant
/// by the asset property with.
const PROPERTY_ID_KEY: &str = "iotsitewise:propertyId";

/// The condition keys a data-plane call of this service MODELS: the two above, which are
/// the keys IoT SiteWise publishes for a request that addresses one asset property or one
/// data stream. Declaring them is what makes a clause over either of them decidable
/// instead of leaving its statement undecided.
const PUBLISHED_CONTEXT_KEYS: &[&str] = &[PROPERTY_ALIAS_KEY, PROPERTY_ID_KEY];

/// The condition-key values the call addressing `reference` publishes: the alias it named,
/// or the property id it named, each exactly as the request spelled it.
///
/// Taken from the request alone, like the resource, so a `Condition` is decided over what
/// the caller ASKED for.
#[must_use]
pub fn request_context(reference: &PropertyReference<'_>) -> Vec<(String, String)> {
    match reference {
        PropertyReference::Pair { property, .. } => {
            vec![(PROPERTY_ID_KEY.to_string(), (*property).to_string())]
        }
        PropertyReference::Alias(alias) => {
            vec![(PROPERTY_ALIAS_KEY.to_string(), (*alias).to_string())]
        }
    }
}

/// What ONE data-plane call is decided over: the resource a policy statement is matched
/// against, and the resource a refusal NAMES.
///
/// The two coincide for a call that addresses an asset property by its id pair, and part
/// company for one that addresses a data stream by its alias: the statement is matched
/// against the stream's own `time-series` ARN, which is what lets a policy scope a grant to
/// one data stream, while the refusal reports the stream as the ALIAS the request supplied
/// — the only name a caller addressing a stream by alias holds for it (recorded behavior).
#[derive(Debug, Clone)]
pub struct AddressedResource {
    /// The ARN a statement's `Resource` element is matched against.
    judged: String,
    /// What the refusal names as the resource the action was not allowed on.
    reported: String,
}

/// The resource a data-plane call addressing `reference` is decided over.
///
/// The two identifying forms address two different things — see the module docs — so this
/// is the ONE place the mapping lives and the readers and the writer cannot disagree about
/// what a statement has to match.
///
/// A pure READ of this service's store: it materialises nothing and writes nothing, so
/// asking changes nothing a later caller sees. Nothing the call addresses has to EXIST to
/// be decided over — an asset the store does not hold is named by the canonical ARN of the
/// label the request supplied, and a stream the account holds none of yet is judged against
/// the ARN of a newly minted `TimeSeriesId`, which no statement naming a concrete time
/// series can match and every statement covering the account's time series does. So the
/// decision is taken before the resource is resolved, and a refusal tells an unauthorized
/// caller nothing about whether what it named exists.
#[must_use]
pub fn addressed_resource(
    store: &SiteWiseState,
    region: &str,
    reference: &PropertyReference<'_>,
) -> AddressedResource {
    match reference {
        // The pair names an asset property, and an asset property is a part of its ASSET:
        // the ARN the account holds that asset under, so one statement covers every
        // property of it.
        PropertyReference::Pair { asset, .. } => {
            let arn = store.resolve_asset_id(asset).map_or_else(
                || crate::state::asset_arn(region, asset),
                |asset_id| store.stored_asset_arn(region, &asset_id),
            );
            AddressedResource {
                judged: arn.clone(),
                reported: arn,
            }
        }
        // An alias names the data STREAM, a resource of its own carrying its own
        // `TimeSeriesId` — the id the stored stream holds, whether an asset property
        // carries the alias or not.
        PropertyReference::Alias(alias) => AddressedResource {
            judged: crate::state::time_series_arn(
                region,
                &store
                    .resolve_alias_series(alias)
                    .and_then(|stream| store.series_time_series_id(&stream))
                    .unwrap_or_else(crate::state::new_id),
            ),
            reported: (*alias).to_string(),
        },
    }
}

/// The authorization decision for ONE request: the caller read once, the action that
/// request's operation is published under, and the Region its ARNs are built in.
///
/// A batch authorizes each of its entries "individually" against its own resource, so the
/// principal and its documents are read ONCE per request and every entry is decided from
/// the same reading — one request cannot see two different sets of policies, and one
/// request cannot ask about two actions.
#[derive(Debug, Clone)]
pub struct Authorizer {
    /// The principal this request speaks for, and everything the decision is made from.
    caller: Caller,
    /// The IAM action this request's operation is published under ([`action`]).
    action: String,
    /// The Region this request was signed for, which the ARNs it is judged against carry.
    region: String,
}

impl Authorizer {
    /// Read the principal this request speaks for and the policies in force on it, for the
    /// operation `operation` ([`smithy_server_runtime::Operation::NAME`]).
    ///
    /// Call it with NO guard of this service's store held: the IAM and STS stores are read
    /// under their own locks.
    ///
    /// Resolving the caller goes through STS's own `resolve_caller`, which first
    /// materialises the session expiries the clock has already made due; that write was
    /// owed at the same instant whether or not anybody called, which is why a REPORTING
    /// operation of this plane may take this decision too.
    #[must_use]
    pub fn of<Eng: Send + Sync + 'static>(
        engine: &Eng,
        ctx: &OperationContext<'_>,
        operation: &str,
    ) -> Self {
        Self {
            caller: caller(engine, ctx),
            action: action(ctx, operation),
            region: crate::state::request_region(ctx.parts()),
        }
    }

    /// The principal a refusal of this request names, as `sts:GetCallerIdentity` reports
    /// it.
    #[must_use]
    pub fn principal(&self) -> &str {
        &self.caller.arn
    }

    /// Whether this request may perform its action on the resource `reference` addresses:
    /// `Ok(())` for a call the documents in force permit, and the sentence IAM refuses it
    /// with otherwise.
    ///
    /// A statement's `Condition` is decided over the keys IoT SiteWise publishes for a
    /// data-plane call ([`request_context`]), so a grant scoped by the alias a request
    /// names is decidable rather than withheld.
    pub fn decide_reference(
        &self,
        store: &SiteWiseState,
        reference: &PropertyReference<'_>,
    ) -> Result<(), String> {
        let addressed = addressed_resource(store, &self.region, reference);
        self.decide(&addressed, &request_context(reference))
    }

    /// Whether this request may perform its action on `addressed`: `Ok(())` for one the
    /// documents in force permit (and for every caller this gate does not bound, see the
    /// module docs), and the sentence IAM refuses it with otherwise.
    ///
    /// `context` is the request's own condition-key values ([`request_context`]).
    ///
    /// Takes no lock and reaches no store: the documents were read when this was built.
    pub fn decide(
        &self,
        addressed: &AddressedResource,
        context: &[(String, String)],
    ) -> Result<(), String> {
        let action = self.action.as_str();
        let resource = addressed.judged.as_str();
        // An identity-based document states no `Principal` element, so the decision rests
        // on the action, the resource and the condition keys the call publishes; the
        // principal spellings travel with the request because that is what a policy
        // variable naming the caller is expanded from.
        let request = iam::Request::new(action, resource, &self.caller.principals)
            .with_context(context)
            .with_published_keys(PUBLISHED_CONTEXT_KEYS);
        let refusal = |reason: &str| {
            Err(iam::not_authorized_by_identity_policy(
                &self.caller.arn,
                action,
                &addressed.reported,
                reason,
            ))
        };
        let identity_said = iam::identity_decision(&self.caller.documents, &request);
        // Taken FIRST, so an explicit `Deny` in a document that CAN be read refuses the
        // request whatever else the principal carries — including a grant this emulator
        // cannot read, which only lifts the DEFAULT deny of a request no readable
        // statement allows (see the module docs).
        if identity_said == Decision::Denied {
            return refusal(iam::IDENTITY_POLICY_EXPLICIT_DENY);
        }
        if !(iam::is_allowed(identity_said, Decision::NotStated)
            || self.caller.identity_is_unbounded())
        {
            return refusal(&iam::no_identity_policy_allows(action));
        }
        // "A permissions boundary sets the maximum permissions that an identity-based
        // policy can grant" (IAM, permissions boundaries): a grant the boundary does not
        // also allow is not a permission the principal has. The account's own credential
        // carries none.
        if let Some(boundary) = &self.caller.boundary {
            let reason = match iam::identity_decision(::std::slice::from_ref(boundary), &request) {
                Decision::Allowed => return Ok(()),
                // An explicit deny is a fact about the boundary document, so the refusal
                // names it; a boundary that merely states nothing withheld the grant the
                // identity-based policies gave.
                Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
                Decision::NotStated => iam::no_permissions_boundary_allows(action),
            };
            return refusal(&reason);
        }
        Ok(())
    }
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone, Default)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// Every spelling of the principal: the session ARN STS reports, and the ARN of the
    /// IAM role behind an assumed-role session.
    principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose
    /// document this emulator holds.
    boundary: Option<String>,
    /// Set when this request presents the account's own published credential, which holds
    /// no IAM policies (see the module docs).
    account_credential: bool,
    /// Set when the principal has a policy attached whose document the IAM store does not
    /// hold — an AWS-managed policy (see the module docs).
    unreadable_attachment: bool,
}

impl Caller {
    /// Whether nothing the identity-based decision found can refuse this caller once no
    /// readable document DENIES the action: the account's own credential, which holds no
    /// IAM policies, or a principal carrying a grant this emulator cannot read.
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's
    /// OWN accessors: the documents in force on it, whether it carries an attachment whose
    /// document this emulator cannot read, and the permissions boundary that caps it.
    fn read_policies_of(
        &mut self,
        store: &iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State,
        identity_arn: &str,
    ) {
        if let Some(policies) = store.principal_policies(identity_arn) {
            self.documents = policies.documents;
            // An attachment the collection resolved no document for is an entry of AWS's
            // own catalog this emulator does not carry: a grant it cannot read.
            self.unreadable_attachment = !policies.uncarried.is_empty();
        }
        self.boundary = store.permissions_boundary_document(identity_arn);
    }
}

/// The principal this request speaks for, with the identity-based policies in force on it.
fn caller<Eng: Send + Sync + 'static>(engine: &Eng, ctx: &OperationContext<'_>) -> Caller {
    let access_key_id = ::service_common::request_access_key_id(ctx.parts());
    let identity = match sts_store::service_state(engine) {
        Some(sts) => sts_store::resolve_caller(
            &mut sts.lock(),
            &access_key_id,
            SystemTime::now(),
            ctx.credential_store(),
        ),
        // No STS store on this engine: the only identity a request can present is the
        // account's own published credential, which holds no identity policy.
        None => Ok(sts_store::ambient_identity()),
    };
    // An expired session credential speaks for nobody: it carries no document and no
    // principal spelling, so every action it asks for falls to the default deny — and the
    // refusal names the credential's STATE rather than the key id that was presented,
    // which this module never quotes back.
    let identity = match identity {
        Ok(identity) => identity,
        Err(_expired) => {
            return Caller {
                arn: EXPIRED_CREDENTIAL_PRINCIPAL.to_string(),
                ..Caller::default()
            }
        }
    };
    let mut caller = Caller {
        account_credential: identity.arn == sts_store::ambient_identity().arn,
        principals: vec![identity.arn.clone()],
        arn: identity.arn,
        ..Caller::default()
    };
    let Some(iam) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam.lock();
    // A LONG-TERM access key: STS's store holds SESSIONS, so its answer for a key it never
    // minted is the account's ambient identity — but IAM's store maps an access key id to
    // the user that owns it (the map `iam:GetUser` resolves a caller through), so a request
    // signed with one speaks for THAT user and is judged on the user's policies.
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
    // Which IAM identity the principal's policies are held under is read through the tree's
    // shared readings of a principal ARN.
    if let Some(role_name) = ::service_common::iam_role::assumed_role_session_role_name(&caller.arn)
    {
        // An assumed-role session's permissions are the ROLE's, and the role is addressed
        // by the ARN the account holds it under — which carries its PATH, where the session
        // ARN does not.
        if let Some(role_arn) = store
            .roles
            .get(&iam_store::name_key(role_name))
            .map(|held| held.arn.clone())
        {
            caller.read_policies_of(&store, &role_arn);
            if !caller.principals.contains(&role_arn) {
                caller.principals.push(role_arn);
            }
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

    /// The region the rows build their ARNs in.
    const REGION: &str = "us-west-2";

    /// RULE: the pair form addresses the ASSET and the alias form addresses the data
    /// STREAM, so the two identifying forms are judged against two different resources of
    /// this service — and a refusal reports the stream as the ALIAS the request supplied.
    ///
    /// The rows span both forms over a store holding nothing, which is the case a refusal
    /// must not disclose: an asset the store does not hold is still named by its canonical
    /// ARN, and a stream the account holds none of is still judged against a time-series
    /// ARN of this account.
    #[test]
    fn the_two_identifying_forms_address_two_resources() {
        let store = SiteWiseState::default();
        let asset = "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee";
        let property = "11111111-2222-4333-8444-555555555555";

        let reference = PropertyReference::Pair { asset, property };
        let pair = addressed_resource(&store, REGION, &reference);
        let expected = crate::state::asset_arn(REGION, asset);
        assert_eq!(
            (pair.judged.as_str(), pair.reported.as_str()),
            (expected.as_str(), expected.as_str()),
            "case \"the pair form\": expected the asset's ARN judged and reported, got {pair:?}"
        );
        assert_eq!(
            request_context(&reference),
            vec![(PROPERTY_ID_KEY.to_string(), property.to_string())],
            "case \"the pair form\": expected the property id to be published"
        );

        // The alias shapes `AssetPropertyAlias` admits: a deep path, a dotted segment and
        // a bare word — the shape only forbids control characters.
        for alias in [
            "/company/windfarm/3/turbine/7/temperature",
            "/plant/1/boiler/status.v2",
            "flow",
        ] {
            let reference = PropertyReference::Alias(alias);
            let addressed = addressed_resource(&store, REGION, &reference);
            let prefix = crate::state::time_series_arn(REGION, "");
            assert!(
                addressed.judged.starts_with(&prefix),
                "case {alias:?}: expected a {prefix:?} ARN judged, got {addressed:?}"
            );
            assert_eq!(
                addressed.reported, alias,
                "case {alias:?}: expected the alias reported, got {addressed:?}"
            );
            assert_eq!(
                request_context(&reference),
                vec![(PROPERTY_ALIAS_KEY.to_string(), alias.to_string())],
                "case {alias:?}: expected the alias to be published"
            );
        }
    }
}
