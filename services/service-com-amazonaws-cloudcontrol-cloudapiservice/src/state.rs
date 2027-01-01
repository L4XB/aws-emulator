// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-cloudcontrol-cloudapiservice service.
//!
//! Cloud Control API is a uniform control plane over resources of a named type: a
//! request names a `TypeName` and the resource's primary identifier, and every answer
//! is rendered from one of two records this store holds.
//!
//! * A [`StoredResource`] is a provisioned resource — the properties a `GetResource` or
//!   `ListResources` reports, and the properties an `UpdateResource`'s patch is applied
//!   to. It is keyed by the pair that identifies it, `(TypeName, Identifier)`, so two
//!   types may hold the same identifier and one type's listing never sees another's.
//! * A [`RequestRecord`] is one resource operation request — the `ProgressEvent` the
//!   mutating operations answer with and `GetResourceRequestStatus` resolves a
//!   `RequestToken` to. A request is answered while the operation is still running, so
//!   the record also carries the work the operation still owes
//!   ([`ResourceEffect`]) and the instant that work falls due: it is applied by
//!   whichever call arrives at or after that instant, and nothing waits for it.
//!
//! Every read goes through [`ComAmazonawsCloudcontrolCloudapiserviceState::materialise_due`]
//! first, so no two operations can disagree about which requests have completed or which
//! resources exist.
//!
//! A [`StoredResource`] is NOT where every resource of every type lives. Cloud Control API
//! is a front end over the resource type's own provider, so a type whose resources live in
//! another service's store of this emulator is resolved and acted on THERE: that is
//! [`native`], and every resolution in this module goes through it. This store holds the
//! resources of the types no provider stands behind, which is the only place such a
//! resource can live.

pub mod caller_authorization;
mod list_handler_input;
pub mod native;
pub mod owning_api;
mod primary_identifiers;
mod registry_schema;
mod reported_instants;
/// The CloudFormation Hooks a resource operation request of this API invokes
/// ([`request_hooks`]).
pub mod request_hooks;
mod request_listing;
mod role_authorization;
/// The resources ANOTHER API of this emulator created, read back out of the service that owns
/// them ([`stack_provisioned`]).
pub mod stack_provisioned;

pub use list_handler_input::{
    list_handler_input_failure, list_handler_required_properties,
    missing_list_handler_input_message,
};
pub use primary_identifiers::{
    addressed_identifier, compound_identifier_properties, handler_rendered_identifier,
    identifier_properties, model_identifier, primary_identifier_property,
    COMPOUND_IDENTIFIER_DELIMITER,
};
pub use registry_schema::{
    model_validation_failure, property_left_to_the_service, required_key_clause,
    required_key_clause_at,
};
pub use reported_instants::reported_instant;
pub use request_listing::{
    decode_request_page_token, request_page_token, RequestFilter, RequestPosition,
    INVALID_NEXT_TOKEN,
};
pub use role_authorization::{
    failed_authorization, names_a_role, reads_as_a_single_line, reads_as_an_arn,
    resolved_by_the_authorization_step, unassumable_role, ROLE_ARN_PATTERN,
};

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::Bound;
use std::time::{Duration, SystemTime};

use serde_json::Value;
use sha2::{Digest, Sha256};

use native::{NativeRefusal, NativeResources};

/// The workspace's ONE rendering of the envelope an SDK layer states around a call it
/// relayed — what a handler that carries its client's rendering of the owning service's
/// exception reports the service, the status, the call's own id and the attempts in.
use ::service_common::relayed_refusal::{relayed_refusal_message, RelayedCall};

/// The secret this service's `NextToken`s are authenticated under — the shared one every
/// paginated read of this emulator uses, so no two services disagree about what makes a
/// continuation token one the service ISSUED.
pub use ::service_common::page_tokens::PageTokenKey;

// ---------------------------------------------------------------------------
// The wire vocabulary
// ---------------------------------------------------------------------------

/// The `Operation` a create request reports (`Operation` enum member).
pub const OPERATION_CREATE: &str = "CREATE";
/// The `Operation` an update request reports (`Operation` enum member).
pub const OPERATION_UPDATE: &str = "UPDATE";
/// The `Operation` a delete request reports (`Operation` enum member).
pub const OPERATION_DELETE: &str = "DELETE";

/// "`IN_PROGRESS`: The resource operation is currently in progress" — the status every
/// resource operation request is answered in, because the operation it starts is still
/// running when the call returns.
pub const STATUS_IN_PROGRESS: &str = "IN_PROGRESS";
/// "`SUCCESS`: The resource operation has successfully completed" — the status a request
/// reaches once the work it owes has been applied.
pub const STATUS_SUCCESS: &str = "SUCCESS";

/// "`FAILED`: The resource operation has failed. Refer to the error code and status
/// message for more information."
pub const STATUS_FAILED: &str = "FAILED";

/// "`CANCEL_IN_PROGRESS`: The resource operation is in the process of being canceled" —
/// the status a canceled request is answered in, because the cancellation it starts is
/// still running when the call returns.
pub const STATUS_CANCEL_IN_PROGRESS: &str = "CANCEL_IN_PROGRESS";

/// "`CANCEL_COMPLETE`: The resource operation has been canceled" — the status a canceled
/// request reaches once the cancellation has run.
pub const STATUS_CANCEL_COMPLETE: &str = "CANCEL_COMPLETE";

/// "`PENDING`: The resource operation hasn't yet started" — a status of the model's own
/// `OperationStatus` enum, and with [`STATUS_IN_PROGRESS`] one of the two a request can be
/// canceled in ([`CANCELABLE_STATUSES`]).
pub const STATUS_PENDING: &str = "PENDING";

/// The statuses a resource operation request can be CANCELED in.
///
/// "Only resource operations requests with a status of PENDING or IN_PROGRESS can be
/// canceled" (`CancelResourceRequest`): the cancelable set is those two and no other, which
/// is narrower than "not over".
pub const CANCELABLE_STATUSES: [&str; 2] = [STATUS_PENDING, STATUS_IN_PROGRESS];

/// Whether a request in `status` can be canceled — see [`CANCELABLE_STATUSES`].
pub fn is_cancelable_status(status: &str) -> bool {
    CANCELABLE_STATUSES.contains(&status)
}

/// The statuses a request is in BECAUSE it was canceled: the cancellation still running,
/// and the cancellation over.
///
/// A request reaches neither except through `CancelResourceRequest`, so a request in one of
/// them is one that operation already acted on — which is what makes a repeat of an
/// `@idempotent` cancel answer that same cancellation instead of starting a second one.
pub const CANCELLATION_STATUSES: [&str; 2] = [STATUS_CANCEL_IN_PROGRESS, STATUS_CANCEL_COMPLETE];

/// Whether a request in `status` is one a cancel already acted on — see
/// [`CANCELLATION_STATUSES`].
pub fn is_cancellation_status(status: &str) -> bool {
    CANCELLATION_STATUSES.contains(&status)
}

/// The `StatusMessage` a canceled request carries — "any message explaining the current
/// status" (`ProgressEvent$StatusMessage`).
///
/// A request moves into the cancellation statuses only because the CALLER asked it to, so
/// what explains those two statuses is that the cancellation was user-initiated. It is
/// fixed text: nothing about which request was canceled varies it, and the request itself
/// is already named by the event's own `RequestToken`.
pub const CANCELLATION_STATUS_MESSAGE: &str = "User Initialized the Cancellation";

/// How long after the call that starts it a resource operation completes.
///
/// A resource operation request is returned in a non-terminal status, so the clock owes
/// it the rest of the progression; the span is this emulator's and is deliberately not
/// zero, so a caller that polls straight away still observes the `IN_PROGRESS` status
/// and the states that go with it.
pub const RESOURCE_OPERATION_SPAN: Duration = Duration::from_secs(3);

/// How long a `ClientToken` keeps naming the request it first carried.
///
/// `CreateResource$ClientToken` states the rule: "A client token is valid for 36 hours
/// once used. After that, a resource request with the same client token is treated as a
/// new request."
pub const CLIENT_TOKEN_LIFETIME: Duration = Duration::from_secs(36 * 60 * 60);

/// The most characters an identifier may carry — the maximum length the model gives the
/// `Identifier` shape, so a value longer than this could not be reported back at all.
pub const MAX_IDENTIFIER_CHARACTERS: usize = 1024;

/// The most characters a rendered resource model may carry — the maximum length the
/// model gives the `Properties` shape, which both `ResourceDescription$Properties` and
/// `ProgressEvent$ResourceModel` target.
pub const MAX_PROPERTIES_CHARACTERS: usize = 262_144;

/// The largest page a paginated read answers — the maximum the model gives
/// `ListResources$MaxResults` (`@range(min: 1, max: 100)`), which is therefore also the
/// page a read that names no `MaxResults` answers.
pub const MAX_PAGE_SIZE: usize = 100;

/// How many resources this store holds before a create is refused.
///
/// A create is caller-driven growth, so the store is bounded; the bound is reported as
/// the service-side resource limit the model declares for exactly this.
pub const MAX_RESOURCES: usize = 10_000;

/// How many resource operation requests this store keeps.
///
/// At the bound the oldest COMPLETED record leaves to make room — a record still owing
/// work is never evicted, or the work it owes would never be applied.
pub const MAX_REQUESTS: usize = 1_000;

/// How many `ClientToken` records this store keeps, so a caller cannot grow the store by
/// inventing tokens. At the bound the oldest leaves, which only costs that token its
/// idempotent replay.
pub const MAX_CLIENT_TOKENS: usize = 1_000;

/// How many candidates [`ComAmazonawsCloudcontrolCloudapiserviceState::allocate_request_token`]
/// draws before giving up, so the allocation cannot spin.
const TOKEN_ALLOCATION_ATTEMPTS: usize = 8;

/// What a handler says when this service's store is not mounted on the engine it was
/// built from. Reported as the modelled server-side failure, never as a fresh store.
pub const STORE_NOT_MOUNTED: &str =
    "the Cloud Control API resource store is not mounted on this engine";

// ---------------------------------------------------------------------------
// Records
// ---------------------------------------------------------------------------

/// The pair that identifies a provisioned resource: its type, then its primary
/// identifier. Ordered type-first, so one type's resources are contiguous and a listing
/// of that type is a range scan in identifier order.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ResourceKey {
    /// The `TypeName` the resource was created under.
    pub type_name: String,
    /// The resource's primary identifier.
    pub identifier: String,
}

impl ResourceKey {
    /// The key of `identifier` under `type_name`.
    pub fn new(type_name: &str, identifier: &str) -> Self {
        Self {
            type_name: type_name.to_string(),
            identifier: identifier.to_string(),
        }
    }
}

/// One provisioned resource: the properties the reads report, and the property its
/// primary identifier is carried by.
#[derive(Debug, Clone)]
pub struct StoredResource {
    /// The `TypeName` this resource belongs to.
    pub type_name: String,
    /// The primary identifier, which is also the value of [`Self::identifier_property`]
    /// inside [`Self::properties`].
    pub identifier: String,
    /// The property of the resource model that carries the primary identifier.
    pub identifier_property: String,
    /// The current resource model: a JSON object of each property and its value.
    pub properties: Value,
    /// The `TypeVersionId` the create named, when it named one.
    pub type_version_id: Option<String>,
    /// When the create that provisioned this resource completed.
    pub created_at: SystemTime,
    /// When the last operation that changed this resource completed.
    pub updated_at: SystemTime,
}

/// One resource as it exists NOW, whichever store holds it: what a read reports and what a
/// patch is applied to.
///
/// A resource of a type [`native`] stands behind is rendered from the OWNING service's
/// record, and one of any other type from this store's [`StoredResource`] — so no caller
/// of this module has to know which of the two a resource lives in.
#[derive(Debug, Clone)]
pub struct ResolvedResource {
    /// The `TypeName` the resource belongs to.
    pub type_name: String,
    /// Its primary identifier.
    pub identifier: String,
    /// The property of the resource model that carries that identifier.
    pub identifier_property: String,
    /// The current resource model: a JSON object of each property and its value.
    pub properties: Value,
}

impl From<&StoredResource> for ResolvedResource {
    fn from(stored: &StoredResource) -> Self {
        Self {
            type_name: stored.type_name.clone(),
            identifier: stored.identifier.clone(),
            identifier_property: stored.identifier_property.clone(),
            properties: read_model(stored),
        }
    }
}

/// The resource model a read of `stored` reports: what was applied, with every property the
/// type's handler MATERIALISES filled in — the instants the owning service stamps
/// ([`stamped_instants`]) and the collections it holds for the resource whether or not
/// anything put an entry in one ([`materialised_collections`]).
fn read_model(stored: &StoredResource) -> Value {
    materialised_collections(&stored.type_name, &stamped_instants(stored))
}

/// The resource types whose schema declares the INSTANTS the service that owns the resource
/// stamps on it, with the property each one is reported under: when the resource was created,
/// and when it was last changed.
///
/// Catalog source: the `properties` of each type's resource provider schema that its
/// `readOnlyProperties` names as a timestamp. A property the OWNING service computes is part
/// of the model every read reports, and for a type whose resources live in THIS service's own
/// store the instants the store already records ([`StoredResource::created_at`],
/// [`StoredResource::updated_at`]) are those values — so the read reports them rather than
/// leaving a declared property the resource really has out of the model.
///
/// A type absent from here declares no such property, so its model is exactly what was
/// applied.
const STAMPED_INSTANTS: &[(&str, &str, &str)] =
    &[("AWS::SecurityAgent::AgentSpace", "CreatedAt", "UpdatedAt")];

/// The resource model `stored` reports, with the instants its type's schema declares filled
/// in from what the store recorded ([`STAMPED_INSTANTS`]).
///
/// Reported at the resolution this API states an instant to, never at the host clock's own
/// ([`reported_instant`]), the same way every other instant this service reports is.
fn stamped_instants(stored: &StoredResource) -> Value {
    let Some((_, created, updated)) = STAMPED_INSTANTS
        .iter()
        .find(|(type_name, _, _)| *type_name == stored.type_name)
    else {
        return stored.properties.clone();
    };
    let mut properties = stored.properties.clone();
    let Some(model) = properties.as_object_mut() else {
        return properties;
    };
    model.insert((*created).to_string(), rendered_instant(stored.created_at));
    model.insert((*updated).to_string(), rendered_instant(stored.updated_at));
    properties
}

/// An instant as a resource model carries one: the instant this API reports
/// ([`reported_instant`]), written as the date-time text a document holds.
fn rendered_instant(at: SystemTime) -> Value {
    Value::String(
        reported_instant(at)
            .fmt(::aws_smithy_types::date_time::Format::DateTime)
            .unwrap_or_default(),
    )
}

/// The resource types whose handler MATERIALISES a collection property of the type's schema,
/// with each property it materialises — the properties a read of the resource reports whether
/// or not the desired state that created it named one.
///
/// Catalog source: the resource model each type's read handler is RECORDED answering with. A
/// collection the owning service HOLDS for a resource — the resources an agent space
/// integrates, the domains it targets, the tags it carries — exists as the empty collection
/// from the moment the resource does, so the read reports it empty rather than leaving it out:
/// a caller cannot otherwise tell "this resource has no entries" from "this property is not
/// part of the model", and a drift comparison against a desired state reports a difference on
/// every collection the request left unset.
///
/// A type absent from here materialises none, so its model is exactly what was applied. A
/// property a request DID name keeps the value it was given, whatever that value is.
const MATERIALISED_COLLECTIONS: &[(&str, &[&str])] = &[(
    "AWS::SecurityAgent::AgentSpace",
    &["IntegratedResources", "Tags", "TargetDomainIds"],
)];

/// The resource model `properties` reports once the collections `type_name`'s handler
/// materialises are filled in ([`MATERIALISED_COLLECTIONS`]): each of them as the empty list
/// the type's schema declares it, wherever the model carries no value for it.
fn materialised_collections(type_name: &str, properties: &Value) -> Value {
    let Some((_, collections)) = MATERIALISED_COLLECTIONS
        .iter()
        .find(|(name, _)| *name == type_name)
    else {
        return properties.clone();
    };
    let mut properties = properties.clone();
    let Some(model) = properties.as_object_mut() else {
        return properties;
    };
    for collection in *collections {
        model
            .entry((*collection).to_string())
            .or_insert_with(|| Value::Array(Vec::new()));
    }
    properties
}

/// The work a resource operation request still owes the store.
#[derive(Debug, Clone)]
pub enum ResourceEffect {
    /// Provision the resource with these properties.
    Create {
        /// The resource model to store, identifier property included.
        properties: Value,
        /// The property that model carries the primary identifier in.
        identifier_property: String,
        /// The `TypeVersionId` the create named, when it named one.
        type_version_id: Option<String>,
        /// The Region the call that accepted the create was signed for, which is the
        /// Region a resource the OWNING service provisions is created in.
        region: String,
    },
    /// Replace the resource's properties with the patched model.
    Update {
        /// The resource model the patch produced.
        properties: Value,
        /// The Region the call that accepted the update was signed for, which is the
        /// Region the resource is patched in.
        region: String,
    },
    /// Remove the resource from the store.
    Delete {
        /// The Region the call that accepted the delete was signed for, which is the
        /// Region the resource is removed from.
        region: String,
    },
    /// Follow the lifecycle the OWNING service reports for the resource this request has
    /// already handed to it, through that service's own API ([`owning_api`]): the request
    /// stays `IN_PROGRESS` while that service reports the resource still changing, and
    /// reaches its terminal status when that service's own lifecycle does.
    Awaiting {
        /// The Region the resource is being created, patched or removed in.
        region: String,
    },
}

/// The work a request owes, and the instant it falls due.
#[derive(Debug, Clone)]
struct PendingWork {
    /// When the work becomes due. Stored, never waited for.
    due: SystemTime,
    /// What is applied then — `None` for a request a cancel abandoned the work of, which
    /// has nothing left to apply and only its status to reach.
    effect: Option<ResourceEffect>,
}

/// One resource operation request, as `ProgressEvent` reports it.
#[derive(Debug, Clone)]
pub struct RequestRecord {
    /// The token the client was handed, and resolves this record by.
    pub request_token: String,
    /// The `TypeName` the request named.
    pub type_name: String,
    /// The primary identifier the request acts on.
    pub identifier: Option<String>,
    /// `CREATE`, `UPDATE` or `DELETE`.
    pub operation: String,
    /// The `RoleArn` the call that started this request named, when it named one: the
    /// identity Cloud Control API carries the work out as, so the work it owes is judged
    /// against that role's permissions when it falls due
    /// ([`native::RolePermissions`]).
    pub role_arn: Option<String>,
    /// Where the request has got to.
    pub operation_status: String,
    /// "When the resource operation request was initiated" — set once, at the call that
    /// started it, and never moved.
    pub event_time: SystemTime,
    /// The rendered resource model this request REPORTS: the model it SUBMITS, from the
    /// event that accepted it, for an operation whose desired state this service computes
    /// from the resource as it is ([`RequestRecord::submitting`]), and the model the work
    /// left behind once it has been applied.
    pub resource_model: Option<String>,
    /// Any message explaining the current status.
    pub status_message: Option<String>,
    /// For a `FAILED` request, the handler error code.
    pub error_code: Option<String>,
    /// "When to next request the status of this resource operation request" — the
    /// instant the work below falls due, while there is work left.
    pub retry_after: Option<SystemTime>,
    /// `ProgressEvent$HooksRequestToken`: "the unique token representing the Hooks operation
    /// for the request" — the token the CloudFormation Hooks of the account and Region were
    /// consulted for this request under, and the `TargetId` their invocation results are
    /// recorded against ([`request_hooks`]).
    pub hooks_request_token: Option<String>,
    /// One entry per Hook this request's Hooks operation really invoked, which is what
    /// `GetResourceRequestStatus` reports as `HooksProgressEvent`.
    pub hook_invocations: Vec<request_hooks::HookProgress>,
    /// The work still owed, or `None` once it has been applied.
    pending: Option<PendingWork>,
}

impl RequestRecord {
    /// A request that has just been accepted: `IN_PROGRESS`, owing `effect` one
    /// [`RESOURCE_OPERATION_SPAN`] from `now` — or, where the work is a call on the OWNING
    /// service's own API, from `now` itself, because the call that ACCEPTS the request is
    /// what makes it ([`owning_api::settle`]).
    pub fn accepted(
        request_token: String,
        type_name: String,
        identifier: Option<String>,
        operation: &str,
        now: SystemTime,
        effect: ResourceEffect,
        role_arn: Option<String>,
    ) -> Self {
        // "When to next request the status of this resource operation request": one span
        // out, whichever kind of work the request owes — that is how long the operation
        // this service answered for takes to report somewhere.
        let retry_after = now + RESOURCE_OPERATION_SPAN;
        // Work this store applies ITSELF falls due one span later, and that span IS the
        // operation. Work owed to an owning service's own API is owed from the instant the
        // request is accepted instead: that service's own create, update or delete is what
        // acts on the resource and that service's own lifecycle is the span the resource
        // takes, so the resource is there — and that service's OWN reads report it, while
        // this request is still `IN_PROGRESS` — from the moment the accepting call answers.
        let due = match owning_api::backs(&type_name) {
            true => now,
            false => retry_after,
        };
        Self {
            request_token,
            type_name,
            identifier,
            operation: operation.to_string(),
            role_arn,
            operation_status: STATUS_IN_PROGRESS.to_string(),
            event_time: now,
            // The resource model the request leaves behind is what the store holds once
            // the work has been applied, so there is none to report yet — until the request
            // is one whose submitted model is known at the call ([`Self::submitting`]).
            resource_model: None,
            status_message: None,
            error_code: None,
            retry_after: Some(retry_after),
            // Filled by the Hooks operation of the call that accepted the request
            // ([`Self::with_hooks`]); a request whose registry held no Hook for it carries
            // the token of the Hooks operation that found none, and no invocation.
            hooks_request_token: None,
            hook_invocations: Vec::new(),
            pending: Some(PendingWork {
                due,
                effect: Some(effect),
            }),
        }
    }

    /// This request, reporting the Hooks operation the call that accepted it ran.
    ///
    /// "The unique token representing the Hooks operation for the request": every accepted
    /// request has one, so the token is recorded whether or not a Hook of the account and
    /// Region targeted this request — what it resolves to is the invocations that were really
    /// made.
    #[must_use]
    pub fn with_hooks(mut self, hooks: request_hooks::CloudControlHooks) -> Self {
        self.hooks_request_token = Some(hooks.request_token);
        self.hook_invocations = hooks.invocations;
        self
    }

    /// This request, FAILED before anything was provisioned because a `FAIL`-mode Hook refused
    /// the resource.
    ///
    /// "FAIL: this will fail the Hook invocation and the request associated with it"
    /// (`HookProgressEvent$FailureMode`): the request owes no work — a resource a Hook vetoed
    /// is never created anywhere — so it is recorded in its terminal status, reporting the
    /// reason the Hook gave and NOTHING a resource type's handler would have produced.
    ///
    /// A Hook refuses the request at `PRE_PROVISION`, "before resource provisioning"
    /// (`HookInvocationPoint`), so the handler contract is never entered and the request has no
    /// handler verdict to report:
    ///
    /// * `ErrorCode` stays unset. It targets `HandlerErrorCode` and reports "for requests with
    ///   a status of FAILED, the associated error code … see Handler error codes", which is the
    ///   code a RESOURCE TYPE HANDLER returned; a policy veto is not one, and the reason lives
    ///   in `StatusMessage` and in the invocation results instead.
    /// * A CREATE provisioned nothing, so the request names no resource: `Identifier` is "the
    ///   primary identifier for the resource", and there is no resource for one to identify.
    ///   A request acting on a resource that already EXISTS keeps the identifier it resolved —
    ///   that resource is still there, untouched.
    /// * No `ResourceModel` is reported. The model a request SUBMITTED was never applied, so
    ///   reporting it would claim a change nothing made, exactly as it would for a request
    ///   whose work a cancel abandoned ([`ServiceStore::materialise_due`]).
    #[must_use]
    pub fn vetoed(mut self, reason: String) -> Self {
        self.operation_status = STATUS_FAILED.to_string();
        self.status_message = Some(reason);
        self.error_code = None;
        if self.operation == OPERATION_CREATE {
            self.identifier = None;
        }
        self.resource_model = None;
        // Nothing is owed and nothing is coming: there is no later status to poll for.
        self.retry_after = None;
        self.pending = None;
        self
    }

    /// This request, reporting `resource_model` from the event that accepted it onward.
    ///
    /// For an operation whose desired state this service COMPUTES — an update, which applies
    /// the caller's patch document to the resource's current model — the model the request
    /// submits is known at the call, so the event the call answers with reports it rather
    /// than reporting nothing until the work falls due ([`submitted_model`]).
    #[must_use]
    pub fn submitting(mut self, resource_model: String) -> Self {
        self.resource_model = Some(resource_model);
        self
    }

    /// Whether this request still owes the store work.
    pub fn is_pending(&self) -> bool {
        self.pending.is_some()
    }
}

/// What one `ClientToken` has been used for.
#[derive(Debug, Clone)]
pub struct ClientTokenEntry {
    /// The request this token carried.
    pub request_token: String,
    /// A digest of that request's caller-owned members ([`request_fingerprint`]), so a
    /// reuse with different parameters is told from a retry.
    pub request_fingerprint: String,
    /// When the token was first used, which is what [`CLIENT_TOKEN_LIFETIME`] runs from.
    pub used_at: SystemTime,
}

/// What this store says about a `ClientToken` a mutating operation was handed.
#[derive(Debug, PartialEq, Eq)]
pub enum ClientTokenVerdict {
    /// This store has never served this token (or the request carries none), so the
    /// operation goes ahead.
    Fresh,
    /// This token already carried THIS request: the named request is replayed rather
    /// than a second one started.
    Replay(String),
    /// This token already carried a DIFFERENT request: the named request is the one it
    /// was first used for, which is what the conflict reports back.
    Conflict(String),
}

/// Why a request could not be recorded.
#[derive(Debug)]
pub struct RequestStoreFull;

/// What a cancel found when it resolved the `RequestToken` it was handed.
#[derive(Debug)]
pub enum CancelVerdict {
    /// This store holds no request under that token.
    NotFound,
    /// The request is in a status no cancel acts on — one outside
    /// [`CANCELABLE_STATUSES`] that no cancellation produced either: carries that status,
    /// so the refusal can state it.
    NotCancelable(String),
    /// This request's cancellation is what the answer reports — either because this call
    /// started it, or because an earlier one did and this `@idempotent` repeat answers the
    /// same cancellation. Carries the record as it stands, which is the `ProgressEvent` the
    /// cancel answers with — boxed, so the verdict stays the size of its smallest variant.
    Canceling(Box<RequestRecord>),
}

/// Why a request's owed work could not be applied when it fell due.
///
/// A request is accepted against the store as it was at the call and its work applied
/// when the clock makes it due; this is what a record reports when the store has moved in
/// a way that leaves that work nothing to do.
#[derive(Debug, PartialEq, Eq)]
enum EffectFailure {
    /// The resource the request was accepted against is no longer in the store.
    ResourceGone,
    /// The resource a create was to provision is already in the store.
    ResourceExists,
    /// The service that OWNS the resource type refused the work, in its own terms: the
    /// `HandlerErrorCode` it failed with and its own diagnostic.
    Owning {
        /// The handler error code the owning service's refusal is reported under.
        code: &'static str,
        /// That service's own diagnostic.
        detail: String,
    },
}

impl From<NativeRefusal> for EffectFailure {
    /// The owning service's refusal, as this store reports it: the two verdicts every type
    /// shares are reported in Cloud Control API's own generic terms, and anything the
    /// owning service states in its own terms carries that statement.
    ///
    /// A refusal raised by a type's PROVIDER is read through [`EffectFailure::of`] instead,
    /// which is what states a downstream error in the handler's own sentence about the call
    /// it was making.
    fn from(refusal: NativeRefusal) -> Self {
        match &refusal {
            NativeRefusal::NotFound => Self::ResourceGone,
            NativeRefusal::AlreadyExists => Self::ResourceExists,
            NativeRefusal::AtCapacity(detail)
            | NativeRefusal::Invalid(detail)
            | NativeRefusal::Rejected(detail) => Self::Owning {
                code: refusal.handler_error_code(),
                detail: detail.clone(),
            },
        }
    }
}

impl EffectFailure {
    /// A provider's refusal of work this record owed, as the record reports it.
    ///
    /// A refusal the OWNING service raised that the type's handler maps to no verdict of its
    /// own is reported the way THAT type's handler reports one, which is what the two kinds
    /// of handler differ in: one carries its client's rendering of the exception, so the
    /// owning service's own diagnostic of the refused call is what the request's terminal
    /// event states ([`native::NativeResourceProvider::relayed_client`] names the client);
    /// one states only its own sentence about the CALL it was making
    /// ([`native::downstream_failure`]), relaying nothing that service said. Every other
    /// refusal is the handler's own verdict and keeps its own wording ([`Self::from`]).
    fn of(
        refusal: NativeRefusal,
        provider: &dyn native::NativeResourceProvider,
        operation: &str,
    ) -> Self {
        match (&refusal, provider.relayed_client()) {
            (NativeRefusal::Rejected(detail), Some(client)) => Self::Owning {
                code: refusal.handler_error_code(),
                detail: relayed_refusal_message(
                    detail,
                    RelayedCall::once(client, HANDLER_REFUSED_CALL_STATUS),
                ),
            },
            _ => Self::of_named_call(refusal, provider, operation),
        }
    }

    /// A call the ROLE a request named may not make, as the record reports it.
    ///
    /// A handler reads an authorization refusal on a branch of its own, and what that branch
    /// reports is the HANDLER PATH's rather than the type's: the path that provisions a
    /// resource CLASSIFIES the refusal — it is the owning service's authorization answer, so
    /// the request fails under the `HandlerErrorCode` for exactly that
    /// ([`native::HANDLER_ERROR_ACCESS_DENIED`]) and propagates that service's own account of
    /// the refused call, which for a type whose handler carries its client's rendering of an
    /// exception ([`native::NativeResourceProvider::relayed_client`]) is that rendering. Every
    /// other path maps the refusal to no verdict of its own and reports the catch-all
    /// ([`native::HANDLER_ERROR_GENERAL_SERVICE_EXCEPTION`]) with the handler's own sentence
    /// about the call it was making ([`native::downstream_failure`]), relaying nothing that
    /// service said.
    ///
    /// So the same denial reads one way out of a create and another out of an update or a
    /// delete. The PATH is what decides rather than the type, because one type's own two
    /// paths are recorded answering differently: the handler that classifies a downstream
    /// authorization refusal on its create reports the catch-all for the very same refusal on
    /// its delete, so no property of the type could tell the two answers apart. Every type's
    /// create path therefore classifies it, and no other path of any type does — the position
    /// every catalogue of this crate takes about what it does not state, since a path no
    /// recording shows classifying such a refusal is a path with no mapping for it, which is
    /// exactly what the catch-all is for.
    fn of_withheld_call(
        withheld: native::WithheldCall,
        provider: &dyn native::NativeResourceProvider,
        operation: &str,
    ) -> Self {
        if operation == OPERATION_CREATE {
            return Self::Owning {
                code: native::HANDLER_ERROR_ACCESS_DENIED,
                detail: match provider.relayed_client() {
                    Some(client) => relayed_refusal_message(
                        withheld.refusal(),
                        RelayedCall::once(client, HANDLER_DENIED_CALL_STATUS),
                    ),
                    None => native::downstream_failure(withheld.call()),
                },
            };
        }
        Self::Owning {
            code: native::HANDLER_ERROR_GENERAL_SERVICE_EXCEPTION,
            detail: native::downstream_failure(withheld.call()),
        }
    }

    /// The refusal as a handler that states its own sentence about the call reports it.
    fn of_named_call(
        refusal: NativeRefusal,
        provider: &dyn native::NativeResourceProvider,
        operation: &str,
    ) -> Self {
        match (&refusal, native::downstream_call(provider, operation)) {
            (NativeRefusal::Rejected(_), Some(call)) => Self::Owning {
                code: refusal.handler_error_code(),
                detail: native::downstream_failure(call),
            },
            _ => Self::from(refusal),
        }
    }

    /// The `HandlerErrorCode` the record reports (`ProgressEvent$ErrorCode`), which is
    /// the owning resource type's handler verdict: a resource the handler could not find
    /// is `NotFound`, and one that is already there is `AlreadyExists`.
    fn error_code(&self) -> &'static str {
        match self {
            Self::ResourceGone => HANDLER_ERROR_NOT_FOUND,
            Self::ResourceExists => HANDLER_ERROR_ALREADY_EXISTS,
            Self::Owning { code, .. } => code,
        }
    }

    /// The `StatusMessage` the record reports: the owning handler's own diagnostic for
    /// the resource the work was owed on. The handler error code is reported beside it in
    /// `ProgressEvent$ErrorCode`, so the message carries the detail alone.
    fn status_message(&self, record: &RequestRecord) -> String {
        let identifier = record.identifier.as_deref().unwrap_or_default();
        match self {
            Self::ResourceGone => handler_not_found_detail(&record.type_name, identifier),
            Self::ResourceExists => handler_already_exists_detail(&record.type_name, identifier),
            Self::Owning { detail, .. } => detail.clone(),
        }
    }
}

// ---------------------------------------------------------------------------
// The store
// ---------------------------------------------------------------------------

/// Whether the identifier `record` was accepted for is one that NAMES A RESOURCE whatever the
/// work it owes then does — which is what decides whether a request that failed still reports
/// an `Identifier`.
///
/// "In some cases, the resource identifier may be available before the resource operation has
/// reached a status of SUCCESS" (`ProgressEvent$Identifier`), and WHICH cases those are follows
/// from where the identifier comes from. A create of a type whose primary identifier the
/// DESIRED STATE names — the queue's name, the parameter's name — names that resource whether
/// or not the create succeeds, and so does every update and delete, which address a resource
/// that already exists. A create of a type whose identifier the OWNING service ASSIGNS carries
/// no such value: the handle this store holds for it is drawn from that service's own minting
/// ([`native::NativeResourceProvider::assigned_identifier`]) and only becomes the name of
/// something when that service really makes the resource — so a create it refused names
/// nothing at all.
///
/// Read off the desired state the request carried, against the properties the type's schema
/// points `primaryIdentifier` at ([`model_identifier`]), and — where the desired state named
/// none of them — off the type's own provider, which is what states whether the identifier it
/// assigns is one the owning service ALLOCATES
/// ([`native::NativeResourceProvider::identifier_is_allocated`]). So the answer follows the
/// type's own schema and its own provider rather than a list of types kept beside them.
fn caller_named(
    record: &RequestRecord,
    effect: &ResourceEffect,
    native: &NativeResources,
) -> bool {
    let ResourceEffect::Create {
        properties,
        identifier_property,
        ..
    } = effect
    else {
        return true;
    };
    if model_identifier(&record.type_name, properties, identifier_property).is_some() {
        return true;
    }
    !native
        .provider(&record.type_name)
        .is_some_and(native::NativeResourceProvider::identifier_is_allocated)
}

/// Per-service state for com-amazonaws-cloudcontrol-cloudapiservice. A handler reaches it through [`service_state`].
#[derive(Debug)]
pub struct ComAmazonawsCloudcontrolCloudapiserviceState {
    /// Provisioned resources, by type then primary identifier.
    resources: BTreeMap<ResourceKey, StoredResource>,
    /// Every resource operation request, by the token handed to the client.
    requests: BTreeMap<String, RequestRecord>,
    /// Those tokens in the order the requests were accepted, so the oldest completed
    /// record is the one that leaves at [`MAX_REQUESTS`].
    request_order: VecDeque<String>,
    /// `ClientToken` -> what it has been used for.
    client_tokens: BTreeMap<String, ClientTokenEntry>,
    /// Those client tokens in first-use order, so the oldest leaves at
    /// [`MAX_CLIENT_TOKENS`].
    client_token_order: VecDeque<String>,
    /// The secret this store's `NextToken`s are authenticated under. PRIVATE, and
    /// reached only through [`Self::page_token_key`]: a key a caller could read or
    /// replace would no longer tell a token this service minted from one it did not.
    page_token_key: PageTokenKey,
}

impl Default for ComAmazonawsCloudcontrolCloudapiserviceState {
    fn default() -> Self {
        Self {
            // Nothing exists until a create provisions it.
            resources: BTreeMap::new(),
            requests: BTreeMap::new(),
            request_order: VecDeque::new(),
            client_tokens: BTreeMap::new(),
            client_token_order: VecDeque::new(),
            // One key per store, from the system's randomness: see `PageTokenKey`.
            page_token_key: PageTokenKey::new(),
        }
    }
}

impl ComAmazonawsCloudcontrolCloudapiserviceState {
    /// Apply everything the CLOCK already owes this store at `now`.
    ///
    /// Two clock-driven changes, neither of which depends on which call arrives first:
    /// every request whose work has fallen due settles — the work is applied and the
    /// status moves to `SUCCESS`, or the owning handler would not do it and the status
    /// moves to `FAILED` carrying that verdict, or a cancel had abandoned the work and the
    /// status moves to `CANCEL_COMPLETE` — and every `ClientToken` past
    /// [`CLIENT_TOKEN_LIFETIME`] is forgotten. Both were owed at `now` whether or not
    /// anybody called, which is why a reporting operation may make them.
    ///
    /// Every operation of this service calls this before it reads anything, so no two of
    /// them can disagree about which requests have completed or which resources exist.
    ///
    /// A request whose owed work is a CALL on an owning service's own API is not settled
    /// here: that work is asynchronous, so it is carried out before this store is locked
    /// ([`owning_api::settle`]), which every operation of this service calls just as it
    /// calls this.
    pub fn materialise_due(&mut self, now: SystemTime, native: &NativeResources) {
        let due: Vec<String> = self
            .requests
            .iter()
            .filter(|(_, record)| {
                record.pending.as_ref().is_some_and(|pending| {
                    pending.due <= now
                        && !owning_api::owed_elsewhere(&record.type_name, pending.effect.as_ref())
                })
            })
            .map(|(token, _)| token.clone())
            .collect();
        for token in due {
            // Taken out of the map so the effect below can write the resource store
            // while the record is being settled, and put back once it is.
            let Some(mut record) = self.requests.remove(&token) else {
                continue;
            };
            if let Some(pending) = record.pending.take() {
                match pending.effect {
                    Some(effect) => {
                        // Whether the identifier this request was accepted for is one that
                        // names a resource whatever the work then did ([`caller_named`]):
                        // read BEFORE the work is applied, because the effect carries the
                        // desired state the answer is read off.
                        let named = caller_named(&record, &effect, native);
                        match self.apply(&record, effect, now, native) {
                            Ok(resource_model) => {
                                record.resource_model = resource_model;
                                record.operation_status = STATUS_SUCCESS.to_string();
                            }
                            Err(failure) => {
                                // The work could not be applied, so the record reports what
                                // actually happened rather than a success nothing performed.
                                record.operation_status = STATUS_FAILED.to_string();
                                record.error_code = Some(failure.error_code().to_string());
                                record.status_message = Some(failure.status_message(&record));
                                // ...and a create that was refused created nothing, so where
                                // the identifier was the OWNING service's to assign the
                                // request names no resource at all: the handle this store held
                                // for it was provisional, and nothing answers to it.
                                if !named {
                                    record.identifier = None;
                                }
                            }
                        }
                    }
                    // A cancel abandoned the work this request owed, so there is nothing
                    // to apply and nothing to report a resource model of: what falls due
                    // is the cancellation itself, which is now complete.
                    None => {
                        record.operation_status = STATUS_CANCEL_COMPLETE.to_string();
                        // The model such a request SUBMITTED was never applied, so the
                        // request leaves no resource model behind: reporting the submitted
                        // one as the resource's would claim a change that was discarded.
                        record.resource_model = None;
                    }
                }
            }
            // Nothing is left to poll for.
            record.retry_after = None;
            self.requests.insert(token, record);
        }
        self.forget_expired_client_tokens(now);
    }

    /// Apply one request's owed work, answering the resource model the request leaves
    /// behind (none, for a delete: there is no resource left to report) — or why the work
    /// could not be applied.
    fn apply(
        &mut self,
        record: &RequestRecord,
        effect: ResourceEffect,
        now: SystemTime,
        native: &NativeResources,
    ) -> Result<Option<String>, EffectFailure> {
        let identifier = record.identifier.clone().unwrap_or_default();
        // A type another service owns the resources of is acted on THERE, so the work this
        // record owes is applied to that service's store and the model it leaves behind is
        // the one that service then holds.
        if let Some(provider) = native.provider(&record.type_name) {
            // The work is carried out with the permissions of the role the request named, so
            // a call that role may not make is refused HERE — before the provider writes
            // anything, which is what leaves the owning service's resource as it was. It is
            // the OWNING service's refusal of a call the handler made, which the handler PATH
            // that made it classifies ([`EffectFailure::of_withheld_call`]).
            if let Some(withheld) = native.roles().refusal(
                record.role_arn.as_deref(),
                provider,
                &record.operation,
                &owning_api::region_of(&effect),
                &identifier,
            ) {
                return Err(EffectFailure::of_withheld_call(
                    withheld,
                    provider,
                    &record.operation,
                ));
            }
            return match effect {
                ResourceEffect::Create {
                    properties, region, ..
                } => provider
                    .create(&region, &identifier, &properties, now)
                    .map(|model| Some(rendered_properties(&record.type_name, &model)))
                    .map_err(|refusal| {
                        EffectFailure::of(refusal, provider, &record.operation)
                    }),
                ResourceEffect::Update { properties, region } => provider
                    .update(&region, &identifier, &properties, now)
                    .map(|model| Some(rendered_properties(&record.type_name, &model)))
                    .map_err(|refusal| {
                        EffectFailure::of(refusal, provider, &record.operation)
                    }),
                ResourceEffect::Delete { region } => provider
                    .delete(&region, &identifier, now)
                    .map(|()| None)
                    .map_err(|refusal| {
                        EffectFailure::of(refusal, provider, &record.operation)
                    }),
                ResourceEffect::Awaiting { .. } => Ok(record.resource_model.clone()),
            };
        }
        let key = ResourceKey::new(&record.type_name, &identifier);
        match effect {
            ResourceEffect::Create {
                properties,
                identifier_property,
                type_version_id,
                region: _,
            } => {
                // The create was accepted against a store that held no such resource;
                // if one is there now, the owning handler is the one that finds it, so
                // the request FAILS with that handler's verdict rather than overwriting
                // a resource this request never named.
                if self.resources.contains_key(&key) {
                    return Err(EffectFailure::ResourceExists);
                }
                let model = rendered_properties(&record.type_name, &properties);
                self.resources.insert(
                    key,
                    StoredResource {
                        type_name: record.type_name.clone(),
                        identifier,
                        identifier_property,
                        properties,
                        type_version_id,
                        created_at: now,
                        updated_at: now,
                    },
                );
                Ok(Some(model))
            }
            ResourceEffect::Update { properties, .. } => {
                // The resource this update was accepted against is gone, so there is
                // nothing to patch: the request FAILED, and reporting it as anything else
                // would claim a write that was discarded.
                let stored = self
                    .resources
                    .get_mut(&key)
                    .ok_or(EffectFailure::ResourceGone)?;
                stored.properties = properties;
                stored.updated_at = now;
                Ok(Some(rendered_properties(&record.type_name, &stored.properties)))
            }
            ResourceEffect::Delete { .. } => {
                // A delete is accepted before the resource is looked for — the existence
                // of the resource is the owning HANDLER's verdict, which is reported when
                // the work falls due — so a delete that finds nothing to remove FAILS
                // with that handler's not-found rather than reporting a removal nothing
                // performed.
                self.resources
                    .remove(&key)
                    .ok_or(EffectFailure::ResourceGone)?;
                Ok(None)
            }
            // The work of a request that is following an OWNING service's own lifecycle is
            // that service's, and is never applied to a store: such a request is settled
            // before this store is locked ([`owning_api::settle`]), and this pass skips it
            // ([`Self::materialise_due`]). Reached only if a type stopped being one that
            // service answers for while a request of it was in flight, where the honest
            // answer is the model the record already carries: nothing was written anywhere.
            ResourceEffect::Awaiting { .. } => Ok(record.resource_model.clone()),
        }
    }

    /// Forget every `ClientToken` whose [`CLIENT_TOKEN_LIFETIME`] has elapsed, so a
    /// request carrying it again is treated as a new request.
    fn forget_expired_client_tokens(&mut self, now: SystemTime) {
        self.client_tokens
            .retain(|_, entry| entry.used_at + CLIENT_TOKEN_LIFETIME > now);
        self.client_token_order
            .retain(|token| self.client_tokens.contains_key(token));
    }

    /// The resource `identifier` of `type_name` as it exists NOW, or `None` when no store
    /// holds it — a resource of ANOTHER type never answers here, which is what makes the
    /// same identifier under two types two resources.
    ///
    /// Where a provider stands behind the type, the OWNING service's state is what
    /// answers: a resource that service holds is resolved whichever API created it, and
    /// one it no longer holds resolves to nothing even if this service created it. Such a
    /// resource is resolved in `region` — the Region the call was signed for — because that
    /// is the account and Region this service reports a resource of.
    pub fn resolve(
        &self,
        native: &NativeResources,
        region: &str,
        type_name: &str,
        identifier: &str,
    ) -> Option<ResolvedResource> {
        if let Some(provider) = native.provider(type_name) {
            let identifier_property = provider.identifier_property();
            return provider.read(region, identifier).map(|properties| {
                // A resource is reported under the primary identifier it HOLDS, read off
                // the model's own identifier property, rather than under the reference the
                // request addressed it by: a type whose owning service ASSIGNS the
                // identifier resolves more than one reference to one resource, and every
                // answer about it names the one value it answers to.
                let own = model_identifier(type_name, &properties, identifier_property)
                    .unwrap_or_else(|| identifier.to_string());
                ResolvedResource {
                    type_name: type_name.to_string(),
                    identifier: own,
                    identifier_property: identifier_property.to_string(),
                    properties,
                }
            });
        }
        self.resources
            .get(&ResourceKey::new(type_name, identifier))
            .map(ResolvedResource::from)
    }

    /// The resources of `type_name` that exist NOW, in identifier order: at most `limit`
    /// of them, and only those whose identifier sorts AFTER `after`.
    ///
    /// Bounded at the inventory rather than after it, so the work one listing drives is
    /// the window it is about to report and not the size of the inventory behind it: the
    /// owning service's own ordered read where a provider stands behind the type, and
    /// otherwise a range scan of this store bounded by the type, whose keys are
    /// contiguous, so it reads exactly that type's entries and stops at the first key
    /// belonging to another.
    pub fn resolve_type(
        &self,
        native: &NativeResources,
        region: &str,
        type_name: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Vec<ResolvedResource> {
        if let Some(provider) = native.provider(type_name) {
            return provider
                .list(region, after, limit)
                .into_iter()
                .map(|(identifier, properties)| ResolvedResource {
                    type_name: type_name.to_string(),
                    identifier,
                    identifier_property: provider.identifier_property().to_string(),
                    properties,
                })
                .collect();
        }
        // `Identifier` is at least one character long, so the empty identifier sorts
        // before every real one and excluding it excludes nothing.
        let start = ResourceKey::new(type_name, after.unwrap_or_default());
        self.resources
            .range((Bound::Excluded(start), Bound::Unbounded))
            .take_while(move |(key, _)| key.type_name == type_name)
            .take(limit)
            .map(|(_, stored)| ResolvedResource::from(stored))
            .collect()
    }

    /// How many resources this store holds — what [`MAX_RESOURCES`] bounds.
    pub fn resource_count(&self) -> usize {
        self.resources.len()
    }

    /// The request still running against `identifier` of `type_name`, which is what
    /// makes a second operation on the same resource the modelled concurrent-operation
    /// refusal — and whose `RequestToken` is what that refusal names, so the caller can
    /// poll the operation that holds the resource.
    ///
    /// A request is recorded under the identifier the resource ANSWERS TO
    /// ([`Self::resolve`]), which for a type whose owning service assigns that identifier
    /// is not the only reference a caller can address the resource by — so a caller that
    /// addressed it by another of its references asks this under both
    /// ([`Self::in_flight_request_on_either`]).
    pub fn in_flight_request(&self, type_name: &str, identifier: &str) -> Option<&str> {
        self.requests
            .values()
            .find(|record| {
                record.is_pending()
                    && record.type_name == type_name
                    && record.identifier.as_deref() == Some(identifier)
            })
            .map(|record| record.request_token.as_str())
    }

    /// The request still running against the resource a caller addressed as `reference`
    /// and which itself answers to `identifier`, with the identifier the guard matched it
    /// under.
    ///
    /// The guard that admits ONE operation at a time has to be asked under both: a type
    /// whose owning service ASSIGNS the primary identifier resolves more than one
    /// reference to one resource, the running operation was recorded under the one
    /// identifier that resource answers to, and a second operation naming another of its
    /// references would otherwise not see it at all.
    pub fn in_flight_request_on_either<'a>(
        &'a self,
        type_name: &str,
        reference: &'a str,
        identifier: &'a str,
    ) -> Option<(&'a str, &'a str)> {
        if let Some(holding) = self.in_flight_request(type_name, reference) {
            return Some((reference, holding));
        }
        self.in_flight_request(type_name, identifier)
            .map(|holding| (identifier, holding))
    }

    /// The request `request_token` names, or `None` when this store holds none.
    pub fn request(&self, request_token: &str) -> Option<&RequestRecord> {
        self.requests.get(request_token)
    }

    /// Cancel the request `request_token` names, as of `now`.
    ///
    /// "Only resource operations requests with a status of PENDING or IN_PROGRESS can be
    /// canceled" (`CancelResourceRequest`), so a request whose status is outside
    /// [`CANCELABLE_STATUSES`] is reported back in that status rather than moved, and a
    /// token this store holds no request under is reported as holding none.
    ///
    /// The exception is a request a cancel ALREADY acted on — one in a
    /// [`CANCELLATION_STATUSES`] status, which nothing but this operation puts a request
    /// in. `CancelResourceRequest` is `@idempotent`, so repeating it answers that same
    /// cancellation, exactly as the first call did, and moves nothing: not the work it
    /// abandoned, and not the instant the cancellation completes.
    ///
    /// A canceled request ABANDONS the work it owed — the resource it was to provision,
    /// patch or remove is left exactly as it is — and is answered while the cancellation
    /// is still running, so it reaches [`STATUS_CANCEL_COMPLETE`] one
    /// [`RESOURCE_OPERATION_SPAN`] later, the way every other resource operation reaches
    /// its own terminal status. From here on it carries
    /// [`CANCELLATION_STATUS_MESSAGE`] as the message explaining that status.
    ///
    /// Call [`Self::materialise_due`] first: a request whose work has fallen due is over,
    /// and a cancel must see the status it has actually reached.
    pub fn cancel_request(&mut self, request_token: &str, now: SystemTime) -> CancelVerdict {
        let Some(record) = self.requests.get_mut(request_token) else {
            return CancelVerdict::NotFound;
        };
        if is_cancellation_status(&record.operation_status) {
            return CancelVerdict::Canceling(Box::new(record.clone()));
        }
        if !is_cancelable_status(&record.operation_status) {
            return CancelVerdict::NotCancelable(record.operation_status.clone());
        }
        let due = now + RESOURCE_OPERATION_SPAN;
        record.operation_status = STATUS_CANCEL_IN_PROGRESS.to_string();
        // What explains the status the request is now in, which it keeps as the
        // cancellation runs on to its own terminal status: the caller initiated it.
        record.status_message = Some(CANCELLATION_STATUS_MESSAGE.to_string());
        // The work is dropped rather than applied: nothing the request was accepted for
        // happens, which is what cancelling it means. What is still owed is the
        // cancellation reaching its own terminal status.
        record.pending = Some(PendingWork { due, effect: None });
        record.retry_after = Some(due);
        CancelVerdict::Canceling(Box::new(record.clone()))
    }

    /// A `RequestToken` this store holds no request under.
    ///
    /// Answers `None` when [`TOKEN_ALLOCATION_ATTEMPTS`] candidates were all taken, so
    /// the allocation cannot spin.
    pub fn allocate_request_token(&self) -> Option<String> {
        (0..TOKEN_ALLOCATION_ATTEMPTS)
            .map(|_| mint_token())
            .find(|candidate| !self.requests.contains_key(candidate))
    }

    /// Record `record`, evicting the oldest COMPLETED request when the store is at
    /// [`MAX_REQUESTS`].
    ///
    /// A record that still owes work is never evicted, or that work would never be
    /// applied; a store whose every record is still running therefore has no room, which
    /// is the throttling answer rather than a silently dropped operation.
    pub fn record_request(&mut self, record: RequestRecord) -> Result<(), RequestStoreFull> {
        while self.request_order.len() >= MAX_REQUESTS {
            let evictable = self.request_order.iter().position(|token| {
                self.requests
                    .get(token)
                    .is_none_or(|held| !held.is_pending())
            });
            let Some(position) = evictable else {
                return Err(RequestStoreFull);
            };
            if let Some(evicted) = self.request_order.remove(position) {
                self.requests.remove(&evicted);
            }
        }
        self.request_order.push_back(record.request_token.clone());
        self.requests.insert(record.request_token.clone(), record);
        Ok(())
    }

    /// What this store says about `client_token` for a request whose caller-owned
    /// members digest to `fingerprint`.
    ///
    /// The one rule all three mutating operations apply: a token that already carried
    /// the same request replays THAT request instead of starting a second one, and a
    /// token reused for a different request is refused rather than answered with an
    /// unrelated record. A token whose request record has since been evicted names
    /// nothing to replay, so it is treated as a new request.
    pub fn judge_client_token(
        &self,
        client_token: Option<&str>,
        fingerprint: &str,
    ) -> ClientTokenVerdict {
        let Some(token) = client_token else {
            return ClientTokenVerdict::Fresh;
        };
        let Some(entry) = self.client_tokens.get(token) else {
            return ClientTokenVerdict::Fresh;
        };
        if entry.request_fingerprint != fingerprint {
            return ClientTokenVerdict::Conflict(entry.request_token.clone());
        }
        if self.requests.contains_key(&entry.request_token) {
            return ClientTokenVerdict::Replay(entry.request_token.clone());
        }
        ClientTokenVerdict::Fresh
    }

    /// Record that `client_token` carried the request `request_token`, so a retry
    /// carrying it again replays that request.
    pub fn remember_client_token(
        &mut self,
        client_token: Option<&str>,
        fingerprint: String,
        request_token: &str,
        now: SystemTime,
    ) {
        let Some(token) = client_token else {
            return;
        };
        while self.client_token_order.len() >= MAX_CLIENT_TOKENS {
            let Some(oldest) = self.client_token_order.pop_front() else {
                break;
            };
            self.client_tokens.remove(&oldest);
        }
        if self
            .client_tokens
            .insert(
                token.to_string(),
                ClientTokenEntry {
                    request_token: request_token.to_string(),
                    request_fingerprint: fingerprint,
                    used_at: now,
                },
            )
            .is_none()
        {
            self.client_token_order.push_back(token.to_string());
        }
    }

    /// The key this store's paginated read mints and recognises its `NextToken`s under.
    /// Copied out rather than borrowed, so a read can check the token it was handed and
    /// go on to borrow the resources it is about to report in the same call.
    pub(crate) fn page_token_key(&self) -> PageTokenKey {
        self.page_token_key
    }
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsCloudcontrolCloudapiserviceState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsCloudcontrolCloudapiserviceState>)
}

// ---------------------------------------------------------------------------
// The audit record a state-changing call leaves
// ---------------------------------------------------------------------------

/// The region a request is signed for, read from its SigV4 credential scope.
///
/// Falls back to [`DEFAULT_REGION`] for an unsigned request, which carries no scope. The
/// scope is caller-controlled text, so anything that is not an AWS region token is
/// refused here and the default used instead: a record never carries arbitrary text a
/// caller chose.
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .filter(|region| {
            !region.is_empty()
                && region.len() <= MAX_REGION_CHARACTERS
                && region
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// The most characters a credential scope's region may carry to be read as one:
/// comfortably above every published AWS region name.
pub const MAX_REGION_CHARACTERS: usize = 64;

/// The region an unsigned request is taken to have addressed — the region the emulator's
/// generated client configuration uses.
pub const DEFAULT_REGION: &str = "us-east-1";

/// The tracing target every audit record this service emits carries.
pub const AUDIT_TARGET: &str = "emulator::audit";

/// How a record names the resource a call acted on: the pair that identifies it.
pub fn resource_label(type_name: &str, identifier: &str) -> String {
    format!("{type_name}/{identifier}")
}

/// Emit the structured audit record a state-changing call owes: the operation, the
/// resource it acts on, the request it started, how the call ended, and which credential
/// was presented for it.
///
/// Only IDENTIFIERS are recorded. The resource model and the patch document a request
/// carries are values the caller may hold secrets in — the model marks both members
/// sensitive — so neither appears here; nor does any header beyond the access key id
/// that names the caller. The subscriber stamps the time.
pub fn audit(
    parts: &::http::request::Parts,
    operation: &str,
    resource: &str,
    request_token: &str,
    outcome: &str,
) {
    ::tracing::info!(
        target: AUDIT_TARGET,
        operation,
        resource,
        request_token,
        outcome,
        region = %request_region(parts),
        access_key_id = %::engine::extract_akid(&parts.headers),
        "Cloud Control API resource operation"
    );
}

/// The outcome a record carries for a call that started a resource operation.
pub const OUTCOME_ACCEPTED: &str = "accepted";

/// The outcome a record carries for a call whose `ClientToken` replayed a request this
/// service had already started, so the call changed nothing.
pub const OUTCOME_REPLAYED: &str = "replayed";

/// The outcome a record carries for a call that canceled a resource operation request,
/// abandoning the work that request owed.
pub const OUTCOME_CANCELED: &str = "canceled";

// ---------------------------------------------------------------------------
// Identity
// ---------------------------------------------------------------------------

/// A fresh token, in the form Cloud Control API hands one out: a random UUID written in
/// the canonical hyphenated form, which satisfies the `RequestToken` pattern
/// (`^[-A-Za-z0-9+/=]+$`, 1..128) and the `Identifier` pattern (`^.+$`, 1..1024) alike.
///
/// Every `RequestToken` the service hands out, and every primary identifier it assigns
/// itself, comes from here.
pub fn mint_token() -> String {
    ::uuid::Uuid::new_v4().hyphenated().to_string()
}

/// The resource's own name inside a `TypeName` — the third `::` segment of
/// `<Organization>::<Service>::<Resource>`.
pub fn resource_segment(type_name: &str) -> &str {
    type_name.split("::").nth(2).unwrap_or(type_name)
}

/// The properties a resource type's primary identifier can be carried by, most specific
/// first.
///
/// A resource type's schema names its own primary identifier, and across the registry
/// that property is named after the resource the type describes — `BucketName` for
/// `AWS::S3::Bucket`, `LogGroupName` for `AWS::Logs::LogGroup`, `VpcId` for
/// `AWS::EC2::VPC` — falling back to the bare `Name`/`Id`/`Arn` a type uses when the
/// resource's name would only repeat itself. The order is most specific first, so a
/// model carrying both `RoleName` and `Arn` is identified by the first.
///
/// A candidate is matched against the model's property names IGNORING ASCII case
/// ([`derive_identifier`]): a type name spells an acronym in full where the property
/// spells it as a word (`AWS::EC2::VPC` carries `VpcId`), and that is a difference in
/// spelling rather than a different property.
///
/// Where the type's schema is RECORDED as pointing `primaryIdentifier` at a property the
/// convention would not look at ([`primary_identifier_property`]), that property is the only
/// candidate: the schema's own answer is not a guess to be ranked against one.
pub fn identifier_property_candidates(type_name: &str) -> Vec<String> {
    if let Some(recorded) = primary_identifier_property(type_name) {
        return vec![recorded.to_string()];
    }
    let resource = resource_segment(type_name);
    vec![
        format!("{resource}Name"),
        format!("{resource}Id"),
        format!("{resource}Arn"),
        "Name".to_string(),
        "Id".to_string(),
        "Arn".to_string(),
    ]
}

/// The property a SERVER-ASSIGNED primary identifier is recorded under, for a type whose
/// desired state names none: the type's own id property, which is how the registry names
/// an identifier the service allocates rather than the caller.
pub fn assigned_identifier_property(type_name: &str) -> String {
    format!("{}Id", resource_segment(type_name))
}

/// Where a resource's primary identifier came from.
#[derive(Debug, PartialEq, Eq)]
pub enum DerivedIdentifier {
    /// The desired state names it, under `property`.
    Carried {
        /// The property that carries it.
        property: String,
        /// The identifier itself.
        identifier: String,
    },
    /// The desired state names none, so the service assigned one under `property`.
    Assigned {
        /// The property it is recorded under.
        property: String,
        /// The identifier itself.
        identifier: String,
    },
    /// The desired state names SOME of the properties a compound identifier is made of, and
    /// the type's schema leaves the rest for the service to name — so the service generated a
    /// name for each of those, the way CloudFormation names an unnamed resource.
    Generated {
        /// The property the identifier is recorded under: the first of the combination.
        property: String,
        /// The identifier itself, the combination of carried and generated values.
        identifier: String,
        /// The properties the service named, each with the name it generated for it — written
        /// into the resource model, so a read reports the resource under the name it answers
        /// to.
        named: Vec<(String, String)>,
    },
    /// `property` is the type's primary identifier but holds something that cannot be
    /// one: not a scalar, empty, or longer than [`MAX_IDENTIFIER_CHARACTERS`].
    Unusable {
        /// The offending property.
        property: String,
    },
}

/// The identifier text a property's value carries, or `None` when its value cannot be
/// an identifier: not a scalar, empty, or longer than [`MAX_IDENTIFIER_CHARACTERS`].
///
/// An identifier travels on the wire as text, so a numeric or boolean property still
/// names the resource — and this is the ONE rule that says so, applied both where a
/// create derives the identifier and where an update checks the patch left it alone.
pub fn identifier_text(value: &Value) -> Option<String> {
    let text = match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        _ => return None,
    };
    (!text.is_empty() && text.chars().count() <= MAX_IDENTIFIER_CHARACTERS).then_some(text)
}

/// The primary identifier of the resource `properties` describes, by the one rule every
/// create applies ([`identifier_property_candidates`]).
pub fn derive_identifier(properties: &Value, type_name: &str) -> DerivedIdentifier {
    // A type whose schema points `primaryIdentifier` at several properties is identified by
    // all of them together, so the identifier is read from those properties rather than from
    // the one a name convention would pick ([`primary_identifiers`]).
    if let Some(pointers) = compound_identifier_properties(type_name) {
        return primary_identifiers::derive_compound_identifier(properties, type_name, pointers);
    }
    for candidate in identifier_property_candidates(type_name) {
        let Some((property, value)) = property_named(properties, &candidate) else {
            continue;
        };
        return match identifier_text(value) {
            Some(identifier) => DerivedIdentifier::Carried {
                property,
                identifier,
            },
            None => DerivedIdentifier::Unusable { property },
        };
    }
    DerivedIdentifier::Assigned {
        property: assigned_identifier_property(type_name),
        // The form the OWNING service mints an identifier of this type in: the kind of
        // resource it stamps into one, where it stamps one
        // ([`primary_identifiers::minted_identifier_prefix`]), around the drawn value.
        identifier: format!(
            "{}{}",
            primary_identifiers::minted_identifier_prefix(type_name),
            mint_token()
        ),
    }
}

/// The property of `properties` named `candidate` ignoring ASCII case, with the name as
/// the model actually spells it — so a refusal and the record both name the property the
/// caller sent rather than the candidate that matched it.
fn property_named<'a>(properties: &'a Value, candidate: &str) -> Option<(String, &'a Value)> {
    properties
        .as_object()?
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(candidate))
        .map(|(name, value)| (name.clone(), value))
}

/// A digest over the caller-owned members of one request, length-prefixed so no two
/// different member sets can digest alike and absence is distinguished from the empty
/// string.
///
/// This is what a `ClientToken`'s record holds, so a reuse with different parameters is
/// told from a retry without the store keeping the request bodies themselves.
pub fn request_fingerprint(members: &[Option<&str>]) -> String {
    let mut digest = Sha256::new();
    for member in members {
        match member {
            Some(text) => {
                digest.update([1_u8]);
                digest.update((text.len() as u64).to_be_bytes());
                digest.update(text.as_bytes());
            }
            None => digest.update([0_u8]),
        }
    }
    ::hex::encode(digest.finalize())
}

// ---------------------------------------------------------------------------
// The resource model
// ---------------------------------------------------------------------------

/// The resource model `desired_state` describes, or the detail of why it is not one.
///
/// `DesiredState` is "structured data format representing the desired state of the
/// resource, consisting of that resource's properties and their desired values. Cloud
/// Control API currently supports JSON as a structured data format", so it is read by
/// the JSON reader and has to be an object of properties. The reader's own recursion
/// limit is what bounds how deeply nested a caller's document may be.
pub fn parse_properties(member: &str, desired_state: &str) -> Result<Value, String> {
    let parsed: Value = ::serde_json::from_str(desired_state)
        .map_err(|_| format!("{member} is not valid JSON"))?;
    if !parsed.is_object() {
        return Err(format!("{member} must be a JSON object of resource properties"));
    }
    Ok(parsed)
}

/// The fewest characters a structured-data document member may carry: the minimum length
/// the model declares on `Properties` and `PatchDocument` (`@length(min: 1)`).
///
/// A member that carries no document at all describes nothing, so there is nothing for a
/// resource type's schema or the patch reader to judge.
pub const MIN_DOCUMENT_CHARACTERS: usize = 1;

/// The most characters a `PatchDocument` may carry: the maximum length the model declares on
/// that shape (`@length(max: 262144)`).
///
/// This bound IS applied to the document on the wire — RECORDED behaviour: a patch document
/// past it is refused for its length alone, before anything the request names is resolved.
/// The structured-data MODEL members do not share that: a `DesiredState` or a `ResourceModel`
/// past the maximum their own shape declares is SERVED ([`document_refusal`]), so the two are
/// stated apart rather than from one number.
pub const MAX_PATCH_DOCUMENT_CHARACTERS: usize = 262_144;

/// The refusal the FRONT DOOR states for the structured-data MODEL member `member`
/// (`CreateResource$DesiredState`, `ListResources$ResourceModel` — both targeting
/// `Properties`) carrying no document at all ([`MIN_DOCUMENT_CHARACTERS`]), or `None` for one
/// carrying any document whatever its length.
///
/// Only the MINIMUM of the length those members declare is applied to the document on the
/// wire: recorded behaviour shows a model document PAST the declared maximum SERVED rather
/// than refused, so the SIZE of such a document is not judged at the door at all. What a
/// document DESCRIBES is held to [`MAX_PROPERTIES_CHARACTERS`] instead, wherever this service
/// has to REPORT the model back ([`properties_within_bound`], [`apply_patch`]) — the length
/// the `Properties` shape carries on the way out — so padding a document (with whitespace, or
/// with values of properties the call does not turn on) never decides the call, however far
/// the padding reaches. A `PatchDocument`, whose declared maximum the door DOES apply, is
/// stated by [`patch_document_refusal`].
///
/// Worded by the framework's own constraint machinery over the bound the model declares:
/// the clause, the spelling of the member's path and the envelope are all the boundary
/// walk's, so the bound is stated exactly as that walk would have stated it, and a member
/// whose shape is `@sensitive` quotes no document.
pub fn document_refusal(member: &str, document: &str) -> Option<String> {
    if document.chars().count() >= MIN_DOCUMENT_CHARACTERS {
        return None;
    }
    Some(stated_bound(
        member,
        ::smithy_server_runtime::ViolationKind::MinLength(MIN_DOCUMENT_CHARACTERS as i64),
    ))
}

/// The refusal that same door states for a `PatchDocument` outside the length the model
/// declares for it ([`MIN_DOCUMENT_CHARACTERS`] to [`MAX_PATCH_DOCUMENT_CHARACTERS`]), or
/// `None` for one inside it.
///
/// BOTH bounds of that length are applied to the document on the wire, which is what sets a
/// patch apart from the model documents [`document_refusal`] states: a patch carrying nothing
/// describes no patch, and one past the declared maximum is refused for that length alone,
/// before anything the request names is resolved. A patch INSIDE it is read by the RFC 6902
/// reader whatever its size and judged by what it describes.
pub fn patch_document_refusal(document: &str) -> Option<String> {
    let characters = document.chars().count();
    let kind = if characters < MIN_DOCUMENT_CHARACTERS {
        ::smithy_server_runtime::ViolationKind::MinLength(MIN_DOCUMENT_CHARACTERS as i64)
    } else if characters > MAX_PATCH_DOCUMENT_CHARACTERS {
        ::smithy_server_runtime::ViolationKind::MaxLength(MAX_PATCH_DOCUMENT_CHARACTERS as i64)
    } else {
        return None;
    };
    Some(stated_bound("PatchDocument", kind))
}

/// One broken bound of a document member's declared length, stated as the boundary walk would
/// have stated it: the framework's own clause and envelope, with the member's path spelled the
/// way that walk spells one.
fn stated_bound(member: &str, kind: ::smithy_server_runtime::ViolationKind) -> String {
    let violation = ::smithy_server_runtime::Violation {
        path: ::aws_smithy_schema_server::constraints::path::member(member),
        kind,
        value: None,
        // `Properties` and `PatchDocument` are both `@sensitive`, so no clause about either
        // echoes the document the request sent.
        sensitive: true,
    };
    let stated = violation.message();
    ::service_common::validation_message::envelope_over(::std::slice::from_ref(&stated))
        .unwrap_or(stated)
}

/// How an operation words a document describing a resource model longer than one this
/// service can report ([`MAX_PROPERTIES_CHARACTERS`]).
///
/// The bound is on the MODEL, not on the document: a document of any length is read, and
/// what it has to stay inside is the length the `Properties` shape carries on the way back
/// out — a model past it is one no answer about the resource could report.
pub fn unreportable_model_detail(member: &str) -> String {
    format!(
        "{member} describes a resource model longer than {MAX_PROPERTIES_CHARACTERS} characters"
    )
}

/// One resource model of `type_name` as the wire carries it: a JSON string of each property
/// this service REPORTS for the resource and its current value — the model projected as the
/// type's schema serialises it ([`reported_model`]).
pub fn rendered_properties(type_name: &str, properties: &Value) -> String {
    // `Value`'s own rendering is infallible, so a resource model is never unreportable.
    reported_model(type_name, properties).to_string()
}

/// The most operations one `PatchDocument` may carry.
///
/// A patch document is bounded by the model at 262144 characters, but what RFC 6902's
/// `copy` and `move` operations can DUPLICATE is not bounded by that: each one can clone
/// a whole subtree, so a short document can describe a document that grows
/// multiplicatively. The work one request can drive is therefore bounded here by the
/// operation count as well as by the size of the document between every pair of them
/// ([`apply_patch`]).
///
/// This limit is the EMULATOR's, not the service's: nothing AWS publishes caps a patch
/// document's operation count, so a document past this is refused as an invalid request
/// rather than with a code or wording the service has for it.
pub const MAX_PATCH_OPERATIONS: usize = 100;

/// The deepest a resource model may nest.
///
/// This is the depth the JSON reader itself admits in a document, so a model deeper than
/// this is one no `DesiredState` or `ResourceModel` could have been read from the wire in
/// the first place ([`parse_properties`]) and one no reader could report back. A PATCH can
/// reach past it even though a document cannot: `copy` and `move` duplicate a whole
/// subtree, so an operation that copies the model into one of its own children DOUBLES its
/// depth while adding only a few bytes — which is why depth is bounded beside size
/// ([`MAX_PROPERTIES_CHARACTERS`]) rather than left to it.
pub const MAX_PROPERTIES_DEPTH: usize = 128;

/// Why a patch document was refused.
#[derive(Debug, PartialEq, Eq)]
pub enum PatchRefusal {
    /// The document carries more operations than a patch may.
    TooManyOperations,
    /// One of its operations named a pointer the model it is applied to does not carry:
    /// the operation, as the document spells it, and the pointer the request provided.
    NoSuchPath {
        /// The operation RFC 6902 name of the step whose pointer resolved to nothing.
        operation: &'static str,
        /// The pointer that step read its source value through — the `from` of a `move`
        /// or a `copy`, the operation's own path everywhere else.
        path: String,
    },
    /// One of its operations ASSERTED a value the model it is applied to does not hold:
    /// the operation, as the document spells it.
    ///
    /// The reader states this verdict as a value mismatch and nothing else, so the path
    /// and the two values are not carried here — there is nowhere in the verdict to put
    /// them ([`value_mismatch_message`]).
    ValueMismatch {
        /// The operation RFC 6902 name of the step whose assertion did not hold.
        operation: &'static str,
    },
    /// One of its operations could not be applied to the model for a reason other than an
    /// absent pointer or an assertion that did not hold — a `move` into its own subtree:
    /// the operation, as the document spells it, and the path it names.
    NotApplicable {
        /// The operation RFC 6902 name of the step that failed.
        operation: &'static str,
        /// The pointer that step named.
        path: String,
    },
    /// The model it produced is not an object of properties.
    NotAnObject,
    /// The model it produced is longer than one this service can report.
    TooLarge,
    /// The model it produced nests deeper than one this service can read or report.
    TooDeep,
}

impl PatchRefusal {
    /// What the refusal states, behind the prefix the refusal is carried under.
    pub fn detail(&self) -> String {
        match self {
            Self::TooManyOperations => format!(
                "PatchDocument must carry at most {MAX_PATCH_OPERATIONS} patch operations"
            ),
            // A pointer that resolves to nothing is stated in the terms the patch reader
            // itself states it in: WHICH operation of the document found nothing, and the
            // path the request provided ([`no_such_path_message`]).
            Self::NoSuchPath { operation, path } => no_such_path_message(operation, path),
            // An assertion that did not hold is likewise stated in the patch reader's own
            // terms — WHICH operation of the document did not hold, and nothing else
            // ([`value_mismatch_message`]).
            Self::ValueMismatch { operation } => value_mismatch_message(operation),
            // The reader reaches no verdict of its own for the remaining reasons a step
            // would not apply, so this one is worded here: naming the operation and the
            // path it failed on is what tells this refusal from every other reason a
            // document may be rejected, since the caller has to know WHICH step of its
            // document the resource model would not take.
            Self::NotApplicable { operation, path } => format!(
                "the {operation} operation at path '{path}' could not be applied to the \
                 resource model"
            ),
            Self::NotAnObject => {
                "the patch document would leave a resource model that is not a JSON object"
                    .to_string()
            }
            Self::TooLarge => format!(
                "the patch document would leave a resource model longer than \
                 {MAX_PROPERTIES_CHARACTERS} characters"
            ),
            Self::TooDeep => format!(
                "the patch document would leave a resource model nested deeper than \
                 {MAX_PROPERTIES_DEPTH} levels"
            ),
        }
    }

    /// The whole `Message` the FRONT DOOR states this refusal with, or `None` for a refusal
    /// that is a verdict on the model the document would leave behind rather than a fault in
    /// the document itself.
    ///
    /// A patch operation that could not be applied to the model it was computed against
    /// cannot be applied to any model, so it is the front door's refusal. WHICH sentence it
    /// is stated with follows from the rule it broke: a verdict the patch READER itself
    /// reached — a pointer the model does not carry, an assertion that did not hold — is
    /// that reader's own sentence and is the whole message
    /// ([`patch_operation_message`]), while every other reason a document would not apply
    /// is stated behind the prefix Cloud Control API carries an unusable `PatchDocument`
    /// under. The remaining refusals are about what applying the document
    /// WOULD leave behind — a value that is not a resource model, one past the length the
    /// model can report — or about this emulator's own cap on the work one document may
    /// drive ([`MAX_PATCH_OPERATIONS`]), none of which the front door decides.
    pub fn document_message(&self) -> Option<String> {
        match self {
            Self::NoSuchPath { .. } | Self::ValueMismatch { .. } => Some(self.detail()),
            Self::NotApplicable { .. } => Some(invalid_patch_document_message(&self.detail())),
            Self::TooManyOperations | Self::NotAnObject | Self::TooLarge | Self::TooDeep => None,
        }
    }
}

/// The RFC 6902 name of one patch operation, as a patch document spells it, and the
/// pointer it names.
fn operation_description(operation: &::json_patch::PatchOperation) -> (&'static str, String) {
    use ::json_patch::PatchOperation;

    match operation {
        PatchOperation::Add(operation) => ("add", operation.path.to_string()),
        PatchOperation::Remove(operation) => ("remove", operation.path.to_string()),
        PatchOperation::Replace(operation) => ("replace", operation.path.to_string()),
        PatchOperation::Move(operation) => ("move", operation.path.to_string()),
        PatchOperation::Copy(operation) => ("copy", operation.path.to_string()),
        PatchOperation::Test(operation) => ("test", operation.path.to_string()),
    }
}

/// The pointer one patch operation READS its source value through: the `from` of a `move`
/// or a `copy`, which is where the value it writes comes from, and the operation's own path
/// everywhere else.
fn operation_source(operation: &::json_patch::PatchOperation) -> String {
    use ::json_patch::PatchOperation;

    match operation {
        PatchOperation::Move(operation) => operation.from.to_string(),
        PatchOperation::Copy(operation) => operation.from.to_string(),
        other => operation_description(other).1,
    }
}

/// The top-level properties of the resource model a patch document would CHANGE.
///
/// A patch operation names its target as a JSON pointer into the model, so the property
/// it changes is that pointer's first token: `/Tags/0/Key` changes `Tags`. An operation
/// that MOVES a value changes the property it writes to and the one it takes the value
/// from, since a move removes the source; a `copy` only reads its source, and a `test`
/// changes nothing at all. The empty pointer names the whole model rather than any one
/// property, so it names none here and the invariants on the model the patch leaves
/// behind are what judge it.
///
/// This is what lets a refusal be decided from the DOCUMENT: a property a patch may not
/// change is refused because the document names it, whether or not the operation could
/// have been applied.
pub fn patched_properties(patch: &::json_patch::Patch) -> BTreeSet<String> {
    properties_changed_by(patch, |_| true)
}

/// The pointers into the resource model a patch document would change with an operation that
/// is NOT an `add` — the only operation a write-only property may be named by
/// ([`write_only_properties`]).
///
/// A pointer is the operation's own tokens joined the way a schema's pointer into the model
/// writes them (`Code/ZipFile`), so a write-only pointer and the pointer a patch names are
/// read in ONE vocabulary ([`names_write_only`]) — which a schema that declares a MEMBER of a
/// structured property write-only needs. The empty pointer names the whole model rather than
/// anything in it, so it names nothing here, exactly as it names no property.
pub fn pointers_patched_without_add(patch: &::json_patch::Patch) -> BTreeSet<String> {
    pointers_changed_by(patch, |operation| {
        !matches!(operation, ::json_patch::PatchOperation::Add(_))
    })
}

/// Whether `pointer` names `write_only` or something inside it — which is what makes the
/// operation that named it one that would update that write-only property.
pub fn names_write_only(pointer: &str, write_only: &str) -> bool {
    pointer == write_only || pointer.starts_with(&format!("{write_only}/"))
}

/// The top-level properties the operations of `patch` that `selected` admits would change.
fn properties_changed_by(
    patch: &::json_patch::Patch,
    selected: impl Fn(&::json_patch::PatchOperation) -> bool,
) -> BTreeSet<String> {
    changed_by(patch, selected, |target| {
        target.first().map(|token| token.decoded().into_owned())
    })
}

/// The pointers the operations of `patch` that `selected` admits would change.
fn pointers_changed_by(
    patch: &::json_patch::Patch,
    selected: impl Fn(&::json_patch::PatchOperation) -> bool,
) -> BTreeSet<String> {
    changed_by(patch, selected, |target| {
        let tokens: Vec<String> = target
            .tokens()
            .map(|token| token.decoded().into_owned())
            .collect();
        (!tokens.is_empty()).then(|| tokens.join("/"))
    })
}

/// What `named` reads off every pointer the operations of `patch` that `selected` admits
/// would change.
fn changed_by(
    patch: &::json_patch::Patch,
    selected: impl Fn(&::json_patch::PatchOperation) -> bool,
    named: impl Fn(&::json_patch::jsonptr::Pointer) -> Option<String>,
) -> BTreeSet<String> {
    use ::json_patch::PatchOperation;

    let mut targets_named = BTreeSet::new();
    for operation in patch.0.iter().filter(|operation| selected(operation)) {
        let targets: Vec<&::json_patch::jsonptr::Pointer> = match operation {
            PatchOperation::Add(operation) => vec![&operation.path],
            PatchOperation::Remove(operation) => vec![&operation.path],
            PatchOperation::Replace(operation) => vec![&operation.path],
            PatchOperation::Move(operation) => vec![&operation.path, &operation.from],
            PatchOperation::Copy(operation) => vec![&operation.path],
            PatchOperation::Test(_) => Vec::new(),
        };
        for target in targets {
            if let Some(name) = named(target) {
                targets_named.insert(name);
            }
        }
    }
    targets_named
}

/// Apply `patch` to `properties`, ONE operation at a time, holding the document to the
/// `Properties` bounds after every one of them.
///
/// The bounds are checked BETWEEN operations rather than only at the end, because that is
/// the only place they bound the work: `copy` and `move` duplicate a whole subtree, so a
/// document measured only once could have grown by a factor per operation on the way
/// there — in SIZE, and in nesting DEPTH, which a few bytes of document can double. With
/// the checks between each pair, the largest and deepest document that can exist is one
/// operation's growth past the bound, and the operation count caps how many such steps a
/// request can ask for ([`MAX_PATCH_OPERATIONS`]).
///
/// Depth is checked FIRST, and iteratively ([`properties_within_depth`]): every other walk
/// of a `Value` — rendering it to measure its size, and dropping it — recurses once per
/// level, so the depth bound is what keeps those walks inside the thread's stack.
///
/// On a refusal `properties` may hold the operations applied before it, so a caller
/// applies this to a COPY of the stored model and discards it unless the whole patch
/// succeeded.
pub fn apply_patch(properties: &mut Value, patch: &::json_patch::Patch) -> Result<(), PatchRefusal> {
    if patch.0.len() > MAX_PATCH_OPERATIONS {
        return Err(PatchRefusal::TooManyOperations);
    }
    for operation in &patch.0 {
        // What this step actually does to the model: the operation as the document spells it,
        // or — for a `move` or a `copy` whose source the model does not carry
        // ([`absent_source_read`]), and for a `remove` of a member an object the model does
        // carry does not hold ([`absent_member_removal`]) — the one thing such an operation can
        // do.
        let step = absent_source_read(properties, operation)
            .or_else(|| absent_member_removal(properties, operation))
            .unwrap_or_else(|| ::json_patch::Patch(vec![operation.clone()]));
        ::json_patch::patch(properties, &step).map_err(|error| {
            let (named, path) = operation_description(operation);
            match error.kind {
                // The pointer the operation writes through, or the one it reads its value
                // from, resolves to nothing in the model it was applied to: the one
                // refusal the reader states in its own `noSuchPath` terms, naming the
                // pointer the request provided rather than the one the reader stopped at.
                ::json_patch::PatchErrorKind::InvalidPointer => PatchRefusal::NoSuchPath {
                    operation: named,
                    path,
                },
                ::json_patch::PatchErrorKind::InvalidFromPointer => PatchRefusal::NoSuchPath {
                    operation: named,
                    path: operation_source(operation),
                },
                // The step asserted a value the model does not hold: the reader's other
                // own verdict, which it states as a value mismatch and nothing more.
                ::json_patch::PatchErrorKind::TestFailed => {
                    PatchRefusal::ValueMismatch { operation: named }
                }
                _ => PatchRefusal::NotApplicable {
                    operation: named,
                    path,
                },
            }
        })?;
        if !properties_within_depth(properties) {
            return Err(PatchRefusal::TooDeep);
        }
        if !properties_within_bound(properties) {
            return Err(PatchRefusal::TooLarge);
        }
    }
    // Only the WHOLE patch has to leave a resource model: an intermediate value of any
    // shape is RFC 6902's business, and a later operation may put an object back.
    if !properties.is_object() {
        return Err(PatchRefusal::NotAnObject);
    }
    Ok(())
}

/// The step a `move` or a `copy` whose SOURCE the model does not carry actually performs, or
/// `None` for every other operation and for one whose source is there.
///
/// Both operations READ the value at `from` and write it at `path` — RFC 6902 states a `move`
/// as the removal of that value followed by an `add` of it, and a `copy` as the `add` alone. A
/// `from` the model does not carry resolves to NO VALUE, so what the `add` writes at `path` is a
/// null, and the member the operation names is left holding one whether or not the model carried
/// a value there before. The document is not refused for it: what the member then holds is judged
/// by the resource's own validation, which is where a refusal about a VALUE belongs, and the
/// document's later operations apply exactly as they were written. A resource type whose schema
/// types that member therefore refuses the model for the null, naming the member, rather than
/// for the operation.
///
/// What is NOT read this way is the pointer an operation WRITES through: a `path` the model
/// cannot take is the reader's own verdict about the document and is refused as one
/// ([`PatchRefusal::NoSuchPath`]), which is what `replace`, `test` and an `add` under an absent
/// parent are refused by.
fn absent_source_read(
    properties: &Value,
    operation: &::json_patch::PatchOperation,
) -> Option<::json_patch::Patch> {
    let (from, path) = match operation {
        ::json_patch::PatchOperation::Move(moved) => (&moved.from, &moved.path),
        ::json_patch::PatchOperation::Copy(copied) => (&copied.from, &copied.path),
        _ => return None,
    };
    if properties.pointer(from.as_str()).is_some() {
        return None;
    }
    Some(::json_patch::Patch(vec![
        ::json_patch::PatchOperation::Add(::json_patch::AddOperation {
            path: path.clone(),
            value: Value::Null,
        }),
    ]))
}

/// The step a `remove` of a member an OBJECT the model carries does not hold performs —
/// nothing — or `None` for every other operation and for a removal the model can carry out.
///
/// A `remove` names the member to take out of the object that holds it, and an object that
/// does not hold it is already in the state the operation asks for: the member is gone, so the
/// document is not refused and the model is left as it was. What a `remove` IS refused for is a
/// pointer whose containing object the model does not carry at all — the parent resolved to
/// nothing, so there is no object the operation could be about — and an index past the end of a
/// list, which names a position rather than a member.
///
/// RECORDED behaviour: a document removing a property no read of the resource reports is
/// answered as an accepted resource operation request, where one REPLACING it is refused for
/// the pointer: the two operations differ in exactly this, because a replacement needs the
/// value it replaces and a removal needs only the absence it leaves.
fn absent_member_removal(
    properties: &Value,
    operation: &::json_patch::PatchOperation,
) -> Option<::json_patch::Patch> {
    let ::json_patch::PatchOperation::Remove(removed) = operation else {
        return None;
    };
    let member = removed.path.tokens().last()?.decoded().into_owned();
    let (parent, _) = removed.path.as_str().rsplit_once('/')?;
    if properties.pointer(parent)?.as_object()?.contains_key(&member) {
        return None;
    }
    Some(::json_patch::Patch(Vec::new()))
}

/// Whether `properties` nests no deeper than [`MAX_PROPERTIES_DEPTH`].
///
/// Walked ITERATIVELY, with an explicit stack of the values still to look at, so measuring
/// a document deeper than this service will take cannot itself exhaust the thread's stack
/// — which a recursive walk of exactly such a document is how it would.
fn properties_within_depth(properties: &Value) -> bool {
    let mut pending = vec![(properties, 1_usize)];
    while let Some((value, depth)) = pending.pop() {
        if depth > MAX_PROPERTIES_DEPTH {
            return false;
        }
        match value {
            Value::Array(items) => pending.extend(items.iter().map(|item| (item, depth + 1))),
            Value::Object(members) => {
                pending.extend(members.values().map(|member| (member, depth + 1)));
            }
            _ => {}
        }
    }
    true
}

/// Whether `properties` renders inside [`MAX_PROPERTIES_CHARACTERS`] — the length of the
/// model this service can REPORT, which every answer about the resource has to carry.
///
/// Measured through a counting sink that refuses the first byte past the bound, so a
/// document far past it is abandoned where it is crossed instead of rendered whole, and
/// measuring one allocates nothing.
pub fn properties_within_bound(properties: &Value) -> bool {
    let mut sink = BoundedSink {
        written: 0,
        limit: MAX_PROPERTIES_CHARACTERS,
    };
    ::serde_json::to_writer(&mut sink, properties).is_ok()
}

/// A sink that counts what is written to it and stops accepting at `limit`.
struct BoundedSink {
    /// How many bytes have been offered so far.
    written: usize,
    /// The most it accepts.
    limit: usize,
}

impl ::std::io::Write for BoundedSink {
    fn write(&mut self, buf: &[u8]) -> ::std::io::Result<usize> {
        self.written = self.written.saturating_add(buf.len());
        if self.written > self.limit {
            return Err(::std::io::Error::other("past the size bound"));
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> ::std::io::Result<()> {
        Ok(())
    }
}

/// Whether `properties` carries every member of `selector` with the same value — the
/// rule `ListResources$ResourceModel` ("the resource model to use to select the
/// resources to return") selects by, so a listing narrowed by a partial model reports
/// the resources that match it and no others.
pub fn properties_match_selector(properties: &Value, selector: &Value) -> bool {
    let Some(selector) = selector.as_object() else {
        return true;
    };
    selector
        .iter()
        .all(|(property, wanted)| properties.get(property) == Some(wanted))
}

// ---------------------------------------------------------------------------
// The registry of resource types
// ---------------------------------------------------------------------------

/// The `<Organization>::<Service>` namespaces this emulator's CloudFormation registry holds
/// resource types under whose own catalogue of TYPE NAMES it does not hold.
///
/// The registry keys a resource type's record by the WHOLE `TypeName`, and which names it
/// holds a record for is answered from the catalogue of published resource types this
/// emulator already carries ([`type_is_registered`]) — the types Amazon Web Services
/// publishes, that one publisher's namespaces. A PUBLIC EXTENSION another publisher
/// registered has a record of the same registry, and no catalogue of those type names is
/// published here, so for such a publisher the namespace is as far as the registry can be
/// asked: a namespace listed here holds whichever type a request spells under it, and a
/// namespace that is not listed holds none.
///
/// Catalog source: the namespaces the CloudFormation resource and property type reference
/// lists outside Amazon Web Services' own `AWS::<Service>::…` sections — Alexa's own
/// `Alexa::ASK`.
const REGISTERED_NAMESPACES_OF_ANOTHER_PUBLISHER: &[&str] = &["Alexa::ASK"];

/// The `<Organization>::<Service>` namespace of `type_name`, or `None` for a value that
/// is not a three-segment type name at all.
///
/// The `TypeName` pattern already holds a request to three non-empty alphanumeric
/// segments, so this reads the segments rather than re-checking them.
fn type_namespace(type_name: &str) -> Option<String> {
    let mut segments = type_name.split("::");
    let organization = segments.next()?;
    let service = segments.next()?;
    let resource = segments.next()?;
    (!resource.is_empty() && segments.next().is_none())
        .then(|| format!("{organization}::{service}"))
}

/// Whether this emulator's CloudFormation registry holds a record for `type_name` — what
/// every operation that names a `TypeName` asks before it resolves anything that type name
/// names.
///
/// The question is about the WHOLE three-segment name, because that is what a registry record
/// is keyed by: a name of the right shape under a namespace the registry DOES publish types
/// under is no type of its own unless the registry publishes that very name, so a resource
/// segment nothing publishes names nothing.
///
/// Which names those are is the question THE REGISTRY ITSELF answers, asked here rather than
/// re-derived, so the registry that REPORTS a type and the APIs that act on one cannot
/// disagree about which types exist: every resource type that registry holds an
/// Amazon-Web-Services-published record for
/// ([`::service_com_amazonaws_cloudformation_cloudformation::state::registry::holds_aws_published_resource_type`])
/// is a type this API acts on — whether or not a template of this emulator may DECLARE one,
/// because a registry read creates nothing and a type with no provisioner here is still in
/// every account's registry. Beside that set: the types a template may declare
/// ([`::service_com_amazonaws_cloudformation_cloudformation::state::resource_types`]) and the
/// types a handler block is recorded for
/// ([`::service_common::cfn_provisioning::handler_catalogued_resource_types`]) — a record
/// ABOUT a type is a record OF it. The generic custom resource is a record of that registry
/// too, and so is every type of a publisher whose own catalogue is not held here
/// ([`REGISTERED_NAMESPACES_OF_ANOTHER_PUBLISHER`]). A private type a particular account
/// registered is in none of them, because this emulator's registry holds none.
///
/// Compared byte for byte, as the catalogues themselves are: a `TypeName` is case SENSITIVE,
/// so `AWS::Logs::Loggroup` is not `AWS::Logs::LogGroup`.
pub fn type_is_registered(type_name: &str) -> bool {
    use ::service_com_amazonaws_cloudformation_cloudformation::state::{registry, resource_types};

    let Some(namespace) = type_namespace(type_name) else {
        return false;
    };
    registry::holds_aws_published_resource_type(type_name)
        || resource_types::is_published(type_name)
        || resource_types::is_custom_resource(type_name)
        || ::service_common::cfn_provisioning::declared_handlers(type_name).is_some()
        || REGISTERED_NAMESPACES_OF_ANOTHER_PUBLISHER.contains(&namespace.as_str())
}

/// Whether a resource type's provider publishes the handler the ACTION `action` would call.
///
/// Cloud Control API acts on a resource ONLY through the handlers the resource type's
/// provider publishes — "the necessary permissions for each event handler are defined in
/// the handlers section of the resource type definition schema"
/// (`CreateResource$RoleArn`) — so every action is gated on the ONE handler it would call:
/// a type whose provider declares no `list` handler has nothing for `ListResources` to run,
/// one that declares no `update` handler has nothing for `UpdateResource` to run, and a type
/// whose provider declares none of them at all — the provisioning class the CloudFormation
/// registry reports as `NON_PROVISIONABLE` — has nothing for any action of this service.
///
/// WHICH handlers a type declares is [`::service_common::cfn_provisioning`]'s to answer, so
/// the registry that REPORTS the type's `handlers` block and this service, which REFUSES the
/// action, cannot disagree about one type. A type whose block that catalogue does not record
/// supports every action, which is how every type of this emulator was served before any
/// block was recorded.
pub fn type_supports_action(type_name: &str, action: &str) -> bool {
    let Some(handler) = action_handler(action) else {
        return true;
    };
    ::service_common::cfn_provisioning::declares_handler(type_name, handler)
}

/// The handler an action of this service calls: the `handlers` entry a type's resource
/// provider declares it under.
///
/// `None` for anything that is not one of this service's five resource actions, which names
/// no handler to look for.
fn action_handler(action: &str) -> Option<&'static str> {
    use ::service_common::cfn_provisioning::handler;

    match action {
        OPERATION_CREATE => Some(handler::CREATE),
        ACTION_READ => Some(handler::READ),
        OPERATION_UPDATE => Some(handler::UPDATE),
        OPERATION_DELETE => Some(handler::DELETE),
        ACTION_LIST => Some(handler::LIST),
        _ => None,
    }
}

/// The `READ` action, which `GetResource` performs: the action names this service refuses
/// by are its resource actions, which the three a `ProgressEvent` reports as its
/// `Operation` ([`OPERATION_CREATE`], [`OPERATION_UPDATE`], [`OPERATION_DELETE`]) are the
/// mutating half of — a read and a listing start no resource operation request, so neither
/// is an `Operation` the model carries.
pub const ACTION_READ: &str = "READ";

/// The `LIST` action, which `ListResources` performs; see [`ACTION_READ`].
pub const ACTION_LIST: &str = "LIST";

// ---------------------------------------------------------------------------
// Refusal wording
// ---------------------------------------------------------------------------

/// The `HandlerErrorCode` for a resource the owning handler could not find.
pub const HANDLER_ERROR_NOT_FOUND: &str = "NotFound";

/// The `HandlerErrorCode` for a resource the owning handler found already there.
pub const HANDLER_ERROR_ALREADY_EXISTS: &str = "AlreadyExists";

/// What the owning resource type's handler states for a create whose resource is already
/// there, keyed by `TypeName`.
///
/// Same rule as the not-found diagnostics every API acting through a type's handler reports
/// ([`service_common::cfn_resource_handlers`]): the sentence belongs to the service that owns
/// the type. A type absent from here is reported in Cloud Control's own generic sentence
/// ([`already_exists_message`]).
const HANDLER_ALREADY_EXISTS_DIAGNOSTICS: &[(&str, &str)] = &[(
    "AWS::SQS::Queue",
    "Queue creation failed because the queue already exists",
)];

/// The status code an owning service reports for a resource that is not there.
const HANDLER_NOT_FOUND_STATUS: u16 = 404;

/// The status an owning service answers a call it REFUSED with: what the call carried, or
/// the state of the resource it named, is not something that service will act on, which is
/// the caller's to fix rather than anything that clears on its own — the class of answer a
/// service states a client-error status for.
const HANDLER_REFUSED_CALL_STATUS: u16 = 400;

/// The status an owning service answers a call its caller is NOT ALLOWED to make with: the
/// credentials it was made with carry no grant for it, which is the class of answer a service
/// states `403 Forbidden` for — a different fact about the call from one it will not act on
/// ([`HANDLER_REFUSED_CALL_STATUS`]), and the status a client rendering of such an exception
/// reports.
const HANDLER_DENIED_CALL_STATUS: u16 = 403;

/// How every operation of this service words "a resource with the specified identifier
/// can't be found", with the type the request named and the resource as the owning
/// handler names it ([`handler_rendered_identifier`]).
pub fn resource_not_found_message(type_name: &str, identifier: &str) -> String {
    // The UNIFORM sentence a handler built on the generic resource-provider base class
    // states, worded once for every API that reports one
    // ([`service_common::cfn_resource_handlers`]).
    ::service_common::cfn_resource_handlers::uniform_not_found(
        type_name,
        &handler_rendered_identifier(type_name, identifier),
    )
}

/// The diagnostic the handler that owns `type_name` states for a resource it cannot
/// find.
pub fn handler_not_found_detail(type_name: &str, identifier: &str) -> String {
    owning_not_found_detail(type_name, identifier)
        .unwrap_or_else(|| resource_not_found_message(type_name, identifier))
}

/// The diagnostic the HANDLER that owns `type_name` states for a resource it cannot find,
/// or `None` for a type whose handler reports a not-found in Cloud Control API's own terms
/// ([`resource_not_found_message`]) — which is what a handler built on the generic
/// resource-provider base class states, because the not-found exception that base class
/// throws names nothing but the type and the identifier.
///
/// The diagnostic is the HANDLER's, so it is held once for every API that acts through a
/// type's handlers ([`service_common::cfn_resource_handlers`]); the envelope below is this
/// API's, which reports a whole handler invocation.
///
/// A handler that carries its client's rendering reports the WHOLE diagnostic that client
/// states around the call it relayed ([`relayed_refusal_message`], the workspace's one
/// rendering of it), the call having been made once: a resource that is not there is not an
/// answer a second attempt could change.
fn owning_not_found_detail(type_name: &str, identifier: &str) -> Option<String> {
    let diagnostic =
        ::service_common::cfn_resource_handlers::not_found_diagnostic(type_name, identifier)?;
    let sentence = diagnostic.sentence;
    Some(match diagnostic.sdk_service {
        // The handler carries its client's rendering of the owning service's own
        // exception: the service it called, the status that service answered, the id of the
        // call it made and the attempts its SDK made at it.
        Some(service) => relayed_refusal_message(
            &sentence,
            RelayedCall::once(service, HANDLER_NOT_FOUND_STATUS),
        ),
        None => sentence,
    })
}

/// How a create words "the resource with the name requested already exists", naming the
/// resource by the identifier the request carried.
///
/// The recorded refusals this sentence is held to name the resource that way for every
/// type, so no type renders a schema map here ([`handler_rendered_identifier`] is about the
/// not-found diagnostic the recordings DO cover).
pub fn already_exists_message(type_name: &str, identifier: &str) -> String {
    format!("Resource of type '{type_name}' with identifier '{identifier}' already exists.")
}

/// The diagnostic the handler that owns `type_name` states for a create whose resource is
/// already there.
pub fn handler_already_exists_detail(type_name: &str, identifier: &str) -> String {
    HANDLER_ALREADY_EXISTS_DIAGNOSTICS
        .iter()
        .find(|(name, _)| *name == type_name)
        .map(|(_, sentence)| (*sentence).to_string())
        .unwrap_or_else(|| already_exists_message(type_name, identifier))
}

/// How a SYNCHRONOUS refusal carries a handler verdict: the owning handler's own
/// diagnostic, the `HandlerErrorCode` it failed with and the token of the handler
/// invocation that failed.
///
/// A `ProgressEvent` reports the handler error code in `ErrorCode` and the diagnostic in
/// `StatusMessage`, each in its own member. An exception has only its `Message`, so a
/// refusal a resource-level operation answers inline is where the whole verdict has to
/// go — which is why clients recover the handler error code from this text.
pub fn handler_failure_message(
    type_name: &str,
    detail: &str,
    handler_error_code: &str,
    request_token: &str,
) -> String {
    format!(
        "{type_name} Handler returned status {STATUS_FAILED}: {detail} \
         (HandlerErrorCode: {handler_error_code}, RequestToken: {request_token})"
    )
}

/// The `Message` a resource-level operation refuses an absent resource with.
///
/// Which of the two forms a refusal takes follows from WHOSE diagnostic it carries:
///
/// * a handler that states the not-found in Cloud Control API's own terms — the not-found
///   exception the generic resource-provider base class throws, whose sentence names
///   nothing but the type and the identifier — is reported as THAT sentence, which is the
///   modelled "a resource with the specified identifier can't be found" itself;
/// * a handler that failed with the OWNING SERVICE's own exception reports that exception,
///   and the handler envelope around it is what carries the rest of the verdict
///   ([`handler_failure_message`]): the `HandlerErrorCode` it failed with and the
///   `RequestToken` of the invocation that failed, neither of which an exception's single
///   `Message` member would otherwise leave a client able to recover.
///
/// The token is minted here because the handler invocation this refusal reports IS this
/// call: nothing was accepted, so there is no resource operation request to poll and no
/// record for the token to name.
///
/// The caller that has the type's own provider to hand asks it FIRST why its read found no
/// resource ([`absent_resource_refusal`]), which is the same envelope around the owning
/// service's answer where that read resolved something else before the resource itself.
fn resource_not_found_refusal(type_name: &str, identifier: &str) -> String {
    handler_failure_message(
        type_name,
        &handler_not_found_detail(type_name, identifier),
        HANDLER_ERROR_NOT_FOUND,
        &mint_token(),
    )
}

/// Why the resource type's READ handler could not carry the reference a request addressed a
/// resource by to the owning service's own read at all.
///
/// Asked by every operation that resolves a reference through that read, BEFORE it reports
/// anything about the resource: a reference the owning service will not accept at the member
/// the handler submits it on is refused by that service before it answers any existence
/// question ([`native::UnreadableReference`]), so what the operation reports is the verdict
/// the handler failed with and not a resource that cannot be found.
///
/// `None` for a reference that read would take, for a type whose provider states no such rule
/// and for a type whose resources live in this service's OWN store — whose read is this store,
/// which takes any identifier the model admits.
pub fn unreadable_identifier(
    native: &NativeResources,
    type_name: &str,
    identifier: &str,
) -> Option<native::UnreadableReference> {
    native.provider(type_name)?.unreadable_reference(identifier)
}

/// The same question for the operation that PATCHES a resource, which resolves the reference
/// through the type's UPDATE handler: that handler makes the owning service's calls the read
/// makes and may name the resource on a member of its own
/// ([`native::NativeResourceProvider::unreadable_update_reference`]), so a reference it cannot
/// carry is refused in the words of the member that carried it.
pub fn unreadable_update_identifier(
    native: &NativeResources,
    type_name: &str,
    identifier: &str,
) -> Option<native::UnreadableReference> {
    native
        .provider(type_name)?
        .unreadable_update_reference(identifier)
}

/// The `Message` a resource-level operation refuses such a reference with: the handler
/// envelope ([`handler_failure_message`]) around the owning service's own answer to the
/// refused call, under the `HandlerErrorCode` that handler failed with.
///
/// The token is minted here for the same reason the absent-resource refusal's is
/// ([`resource_not_found_refusal`]): the handler invocation this refusal reports IS this call,
/// so nothing was accepted, there is no resource operation request to poll and no record for
/// the token to name.
pub fn unreadable_identifier_refusal(
    type_name: &str,
    refusal: &native::UnreadableReference,
) -> String {
    handler_failure_message(
        type_name,
        refusal.detail(),
        refusal.handler_error_code(),
        &mint_token(),
    )
}

/// The `Message` a resource-level operation refuses an absent resource with, asking the type's
/// own provider FIRST why its read found none.
///
/// A read is the type's handler calling the owning service, and that call may resolve another
/// resource before the one the request named: a parent the owning service does not hold is the
/// answer the call comes back with, so what the refusal reports is THAT — the owning service's
/// own sentence about the resource the call could not resolve
/// ([`native::NativeResourceProvider::unresolvable_reference_detail`]) — rather than the
/// not-found of a resource nothing ever looked for. Reported under the same handler envelope
/// and the same verdict either way: both answers are the read handler failing to find a
/// resource.
pub fn absent_resource_refusal(
    native: &NativeResources,
    region: &str,
    type_name: &str,
    identifier: &str,
) -> String {
    let detail = native
        .provider(type_name)
        .and_then(|provider| provider.unresolvable_reference_detail(region, identifier));
    match detail {
        Some(detail) => {
            handler_failure_message(type_name, &detail, HANDLER_ERROR_NOT_FOUND, &mint_token())
        }
        None => resource_not_found_refusal(type_name, identifier),
    }
}

/// The `Message` a READ refuses a call the role the request handed this service may not make
/// with.
///
/// The read path CLASSIFIES such a refusal as the authorization failure it is
/// ([`native::HANDLER_ERROR_ACCESS_DENIED`]) and states the handler's own sentence about the
/// call that did not happen ([`native::denied_call`]), inside the envelope every synchronous
/// handler verdict is reported in ([`handler_failure_message`]). Nothing of the policy
/// evaluation travels out, so a refused read tells the caller which grant the role is missing
/// and nothing about the account.
pub fn withheld_read_refusal(type_name: &str, withheld: &native::WithheldCall) -> String {
    handler_failure_message(
        type_name,
        &native::denied_call(withheld.call()),
        native::HANDLER_ERROR_ACCESS_DENIED,
        &mint_token(),
    )
}

/// The `Message` a LISTING refuses such a call with.
///
/// The enumeration path maps the refusal to no verdict of its own — it is the owning service's
/// answer about a call, which is "invalid input from the user" to the handler that made it
/// ([`native::HANDLER_ERROR_INVALID_REQUEST`]) — and PROPAGATES that service's own account of
/// the refused call where the type's handler states one
/// ([`native::NativeResourceProvider::withheld_call_account`]): the sentence naming the
/// principal, the action and the resource, with the client's rendering of the call around it.
/// So a caller learns which downstream action was denied, which is the only actionable part of
/// it.
pub fn withheld_listing_refusal(
    type_name: &str,
    provider: &dyn native::NativeResourceProvider,
    withheld: &native::WithheldCall,
) -> String {
    let detail = provider
        .withheld_call_account(withheld.refusal())
        .unwrap_or_else(|| native::downstream_failure(withheld.call()));
    handler_failure_message(
        type_name,
        &detail,
        native::HANDLER_ERROR_INVALID_REQUEST,
        &mint_token(),
    )
}

/// The `Message` a LISTING refuses a continuation token no earlier call of it issued with, or
/// `None` for a type whose owning service publishes no such sentence.
///
/// A listing of a type another service holds the resources of IS that service's own
/// enumeration call, so a token this service cannot resume from reaches the type's LIST handler
/// and is refused there, in the owning service's own words
/// ([`native::NativeResourceProvider::unresumable_page_token_detail`]) inside the handler
/// envelope — which is what tells a caller the request reached the resource type at all, and
/// gives it the request id and the token to correlate the failure by.
pub fn unresumable_page_token_refusal(
    native: &NativeResources,
    type_name: &str,
) -> Option<String> {
    let detail = native
        .provider(type_name)?
        .unresumable_page_token_detail()?;
    Some(handler_failure_message(
        type_name,
        &detail,
        native::HANDLER_ERROR_INVALID_REQUEST,
        &mint_token(),
    ))
}

/// How a mutating operation words a refusal caused by the request itself, with the
/// prefix Cloud Control API states an invalid request behind.
pub fn invalid_request_message(detail: &str) -> String {
    format!("Invalid request provided: {detail}")
}

/// The prefix a resource type's registry schema names one of its properties with: every
/// pointer in its `createOnlyProperties`, `readOnlyProperties` and `primaryIdentifier`
/// lists points into the schema's `properties` object.
const PROPERTY_POINTER_PREFIX: &str = "/properties/";

/// The properties a resource type's registry schema declares `createOnlyProperties`,
/// keyed by `TypeName`.
///
/// Catalog source: the `createOnlyProperties` list of each type's resource provider
/// schema, as CloudFormation publishes it (`DescribeType`), with the
/// `/properties/` prefix of each pointer dropped — it is put back wherever a pointer is
/// rendered ([`not_updatable_message`]).
///
/// A type absent from here still has ONE create-only property: its own primary
/// identifier, which is what every operation addresses the resource by and therefore
/// cannot change while the resource stays the same resource. That is what
/// [`create_only_properties`] adds for every type, catalogued or not.
const CREATE_ONLY_PROPERTIES: &[(&str, &[&str])] = &[
    // An api's name and every member of an import are settled when API Gateway makes it:
    // `apigateway:PATCH` carries no operation for them, so a patch that would change one asks
    // for a different api.
    (
        "AWS::ApiGateway::RestApi",
        &["Body", "BodyS3Location", "CloneFrom", "Parameters"],
    ),
    // An api's PROTOCOL is settled when API Gateway v2 makes it: `UpdateApi` carries no
    // member for it, so a patch that would change it asks for a different api.
    ("AWS::ApiGatewayV2::Api", &["ProtocolType"]),
    // A deployment strategy's NAME and where it is REPLICATED are settled when AWS AppConfig
    // makes it: `UpdateDeploymentStrategy` carries a member for neither, so a patch that would
    // change one asks for a different strategy.
    (
        "AWS::AppConfig::DeploymentStrategy",
        &["Name", "ReplicateTo"],
    ),
    ("AWS::CloudFormation::Stack", &["StackName"]),
    // A stack set's NAME is its identity in its Region and its PERMISSION MODEL decides which
    // roles its operations run under: `cloudformation:UpdateStackSet` carries a member for
    // neither, so a patch that would change one asks for a different stack set.
    (
        "AWS::CloudFormation::StackSet",
        &["StackSetName", "PermissionModel"],
    ),
    ("AWS::CloudWatch::Alarm", &["AlarmName"]),
    ("AWS::DynamoDB::Table", &["TableName", "KeySchema"]),
    // A key pair's material is settled when Amazon EC2 makes it: the name the pair answers to,
    // the type of key it is of, the encoding its private half was handed back in and the
    // public key an imported pair was made from are each a property of that one act.
    (
        "AWS::EC2::KeyPair",
        &["KeyName", "KeyType", "KeyFormat", "PublicKeyMaterial"],
    ),
    ("AWS::EC2::VPC", &["CidrBlock", "Ipv4IpamPoolId"]),
    // The Data Catalog a database belongs to is part of where the database IS: every AWS Glue
    // call on one addresses it by catalog and name together, so a patch that would move a
    // database to another catalog asks for a different database.
    ("AWS::Glue::Database", &["CatalogId"]),
    // A thing's NAME is its identity: "You can't change a thing's name after you create it"
    // (`iot:CreateThing$thingName`), so a patch that would change it asks for a different
    // thing.
    ("AWS::IoT::Thing", &["ThingName"]),
    // Everything a job template deploys and the configuration it deploys it under are settled
    // when AWS IoT makes the template: that service publishes no call that changes one, so a
    // patch that would change any of them asks for a different template.
    (
        "AWS::IoT::JobTemplate",
        &[
            "JobTemplateId",
            "JobArn",
            "Description",
            "Document",
            "DocumentSource",
            "TimeoutConfig",
            "JobExecutionsRolloutConfig",
            "AbortConfig",
            "PresignedUrlConfig",
            "JobExecutionsRetryConfig",
            "MaintenanceWindows",
            "DestinationPackageVersions",
        ],
    ),
    ("AWS::Kinesis::Stream", &["Name"]),
    ("AWS::Logs::LogGroup", &["LogGroupName"]),
    ("AWS::S3::Bucket", &["BucketName", "ObjectLockEnabled"]),
    ("AWS::SecretsManager::Secret", &["Name"]),
    ("AWS::SNS::Topic", &["TopicName", "FifoTopic"]),
    ("AWS::SQS::Queue", &["QueueName", "FifoQueue"]),
    ("AWS::SSM::Parameter", &["Name"]),
];

/// The properties a patch may not change for `type_name`, whose primary identifier the
/// resource carries under `identifier_property`: the type's declared
/// `createOnlyProperties`, and every property that identifier is made of
/// ([`identifier_properties`]) wherever the schema's list does not already name it.
///
/// Kept in the schema's own order, with the identifier's properties first where they are
/// added, so a refusal lists the offending properties the way the schema declares them.
pub fn create_only_properties(type_name: &str, identifier_property: &str) -> Vec<String> {
    let declared = CREATE_ONLY_PROPERTIES
        .iter()
        .find(|(name, _)| *name == type_name)
        .map(|(_, properties)| *properties)
        .unwrap_or(&[]);
    let mut properties: Vec<String> = declared.iter().map(|name| (*name).to_string()).collect();
    // Every property the type's primary identifier is made of, which for a type whose schema
    // points `primaryIdentifier` at several of them is all of them: each one addresses the
    // resource, so none can change while the resource stays the same resource.
    for identifier in identifier_properties(type_name, identifier_property)
        .into_iter()
        .rev()
    {
        if !properties.contains(&identifier) {
            properties.insert(0, identifier);
        }
    }
    properties
}

/// How a mutating operation words a patch that would change a create-only property: the
/// patch diagnostic, naming the offending properties as the pointers into the type's
/// registry schema that its `createOnlyProperties` list spells them with.
///
/// Takes the whole set, because one patch document can touch several create-only
/// properties and the diagnostic lists them together.
pub fn not_updatable_message(properties: &[&str]) -> String {
    invalid_patch_update_message("createOnlyProperties", properties)
}

/// The properties a resource type's registry schema declares `readOnlyProperties`, keyed by
/// `TypeName`.
///
/// Catalog source: the `readOnlyProperties` list of each type's resource provider schema, as
/// CloudFormation publishes it (`DescribeType`), with the `/properties/` prefix of each
/// pointer dropped — it is put back wherever a pointer is rendered
/// ([`read_only_message`]).
///
/// A read-only property is one the OWNING service computes: it is part of the model every
/// read reports, and no desired state or patch may set it ([`read_only_properties`]).
const READ_ONLY_PROPERTIES: &[(&str, &[&str])] = &[
    ("AWS::ApiGateway::RestApi", &["RestApiId", "RootResourceId"]),
    ("AWS::ApiGatewayV2::Api", &["ApiEndpoint", "ApiId", "ExecuteApiArn"]),
    ("AWS::AppConfig::Application", &["ApplicationId"]),
    (
        "AWS::AppConfig::ConfigurationProfile",
        &["ConfigurationProfileId", "KmsKeyArn"],
    ),
    // `AWS::AppConfig::Deployment`: the number AWS AppConfig ALLOCATES for one rollout, which
    // `StartDeployment` answers and no caller supplies, and the lifecycle `State` that service
    // reports the rollout in, which it computes as the rollout progresses.
    ("AWS::AppConfig::Deployment", &["DeploymentNumber", "State"]),
    // `AWS::AppConfig::DeploymentStrategy`: the id AWS AppConfig mints for a rollout schedule,
    // which `CreateDeploymentStrategy` answers and every `DeploymentStrategyId` takes back.
    ("AWS::AppConfig::DeploymentStrategy", &["Id"]),
    ("AWS::AppConfig::Environment", &["EnvironmentId"]),
    ("AWS::AppConfig::HostedConfigurationVersion", &["VersionNumber"]),
    ("AWS::Scheduler::ScheduleGroup", &["Arn", "CreationDate", "LastModificationDate", "State"]),
    ("AWS::CloudFormation::Stack", &["StackId", "ChangeSetId", "CreationTime", "Description", "LastUpdateTime", "Outputs", "ParentId", "RootId", "StackStatus", "StackStatusReason"]),
    // The two CloudFormation HOOK resource types: the ARN of the ACTIVATED Hook, which
    // CloudFormation mints from the type-name alias the model states and no desired state
    // supplies ([`native::cloudformation_hooks`]).
    ("AWS::CloudFormation::GuardHook", &["HookArn"]),
    ("AWS::CloudFormation::LambdaHook", &["HookArn"]),
    ("AWS::CloudWatch::Alarm", &["Arn"]),
    ("AWS::DynamoDB::Table", &["Arn", "StreamArn"]),
    ("AWS::EC2::KeyPair", &["KeyPairId", "KeyFingerprint"]),
    ("AWS::IAM::ManagedPolicy", &["PolicyArn", "PolicyId", "AttachmentCount", "CreateDate", "DefaultVersionId", "IsAttachable", "PermissionsBoundaryUsageCount", "UpdateDate"]),
    // A thing's own ARN and the id AWS IoT minted for it, neither of which a caller supplies
    // ([`native::things`]).
    ("AWS::IoT::Thing", &["Arn", "Id"]),
    // A job template's own ARN, which AWS IoT builds from the Region and the id
    // ([`native::job_templates`]).
    ("AWS::IoT::JobTemplate", &["Arn"]),
    ("AWS::Lambda::Function", &["Arn", "SnapStartResponse"]),
    // `AWS::Logs::LogGroup`: BOTH spellings of the group's ARN Amazon CloudWatch Logs
    // publishes for it — the one with the trailing `:*` that scopes the group's events and the
    // one without it that the `logGroupIdentifier` and `resourceArn` members of that service's
    // own API take — each built by that service from the Region and the name
    // ([`native::log_groups`]).
    ("AWS::Logs::LogGroup", &["Arn", "LogGroupArn"]),
    ("AWS::S3::Bucket", &["Arn", "DomainName", "DualStackDomainName", "RegionalDomainName", "WebsiteURL"]),
    ("AWS::SecretsManager::Secret", &["Id"]),
    ("AWS::SNS::Topic", &["TopicArn"]),
    ("AWS::SecurityAgent::AgentSpace", &["AgentSpaceId", "CreatedAt", "UpdatedAt"]),
    ("AWS::SQS::Queue", &["Arn", "QueueUrl"]),
    // A parameter's own ARN, which Systems Manager builds from the Region and the name and
    // no caller supplies ([`native::parameters`]).
    ("AWS::SSM::Parameter", &["Arn"]),
    ("AWS::StepFunctions::StateMachine", &["Arn", "Name", "StateMachineRevisionId"]),
];

/// The properties of `type_name` a patch may not name at all: the type's declared
/// `readOnlyProperties`, EXCEPT any the resource is addressed by.
///
/// A read-only property is the owning service's to compute, so "a property included in this
/// resource operation is read-only" is a fault in the patch itself rather than a verdict a
/// handler reaches about the resource. A property that is ALSO the type's primary identifier
/// is left out here: a patch that would change it is refused as the create-only property it
/// is ([`create_only_properties`]), under the one refusal that states the identifier cannot
/// move, rather than under two.
pub fn read_only_properties(type_name: &str, identifier_property: &str) -> Vec<String> {
    let addressed = identifier_properties(type_name, identifier_property);
    READ_ONLY_PROPERTIES
        .iter()
        .find(|(name, _)| *name == type_name)
        .map(|(_, properties)| *properties)
        .unwrap_or(&[])
        .iter()
        .map(|property| (*property).to_string())
        .filter(|property| !addressed.contains(property))
        .collect()
}

/// How a mutating operation words a patch that names a read-only property: the same patch
/// diagnostic as [`not_updatable_message`], naming the offending properties as the pointers
/// the type's `readOnlyProperties` list spells them with.
pub fn read_only_message(properties: &[&str]) -> String {
    invalid_patch_update_message("readOnlyProperties", properties)
}

/// How a mutating operation words a patch refused because of WHICH properties it names:
/// the schema list that classifies them, and those properties as the pointers into the
/// type's registry schema that list spells them with.
///
/// One wording for both classifications, because Cloud Control API states them alike and
/// only the list's own name differs.
fn invalid_patch_update_message(classification: &str, properties: &[&str]) -> String {
    let pointers: Vec<String> = properties
        .iter()
        .map(|property| format!("{PROPERTY_POINTER_PREFIX}{property}"))
        .collect();
    format!(
        "Invalid patch update: {classification} [{}] cannot be updated",
        pointers.join(", ")
    )
}

/// The properties a resource type's registry schema declares `writeOnlyProperties`, keyed
/// by `TypeName`.
///
/// Catalog source: the `writeOnlyProperties` list of each type's resource provider schema,
/// as CloudFormation publishes it (`DescribeType`), with the `/properties/` prefix of each
/// pointer dropped. A write-only property is one a caller SETS and the type's READ handler
/// does not report, so there is nothing in the model a patch is applied to for an operation
/// to update in place: such a property can only be `add`ed
/// ([`write_only_properties`]). A type whose schema declares none is absent from here.
///
/// A pointer may name a MEMBER of a structured property (`Code/ZipFile`) rather than a
/// property of the type, which is what such a pointer says: the MEMBER is what a caller sets
/// and no read reports, while the structure that holds it is part of the model either way.
/// That is the form an entry keeps here, and [`reported_model`] is what applies it.
const WRITE_ONLY_PROPERTIES: &[(&str, &[&str])] = &[
    // `AWS::ApiGateway::RestApi`: the OpenAPI definition an api is imported from, where that
    // document lives, how warnings and extension parameters are handled, the mode an import is
    // applied in and the api a create clones — none of which `apigateway:GetRestApi`, the call
    // the type's read handler reads an api with, reports. The set is the provider's own
    // (`native::rest_apis`), which is the module that reads a model of the type property by
    // property, so the two cannot name different properties.
    (
        "AWS::ApiGateway::RestApi",
        native::REST_API_IMPORT_PROPERTIES,
    ),
    // `AWS::ApiGatewayV2::Api`: the OpenAPI definition an api is imported from and how that
    // document is read, and the `RouteKey`, `Target` and `CredentialsArn` of a quick-create
    // api — none of which `apigatewayv2:GetApi`, the call the type's read handler reads an
    // api with, reports.
    (
        "AWS::ApiGatewayV2::Api",
        &[
            "Body",
            "BodyS3Location",
            "BasePath",
            "FailOnWarnings",
            "CredentialsArn",
            "RouteKey",
            "Target",
        ],
    ),
    // `AWS::AppConfig::HostedConfigurationVersion`: the version a declaration states it was
    // created AGAINST, which `appconfig:GetHostedConfigurationVersion` — the call the type's
    // read handler reads a version with — does not report: that call answers the version the
    // profile actually gave it.
    (
        "AWS::AppConfig::HostedConfigurationVersion",
        &["LatestVersionNumber"],
    ),
    // `AWS::AppConfig::Deployment`: the parameter map a declaration passes to the extensions
    // invoked at the start of the rollout, which `appconfig:GetDeployment` — the call the
    // type's read handler reads a deployment with — does not report.
    ("AWS::AppConfig::Deployment", &["DynamicExtensionParameters"]),
    // `AWS::CloudFormation::Stack`: the template and the policy document a deployment is made
    // from BY REFERENCE, and the policy document by value — none of which a stack's own read
    // reports, so none is in the model a patch is applied to. The template BY VALUE is not one
    // of them: `cloudformation:GetTemplate` answers the template the stack was deployed from,
    // which is what this type's read handler reports it with, so a patch may change it in place
    // and the update that follows deploys it.
    (
        "AWS::CloudFormation::Stack",
        &["TemplateURL", "StackPolicyBody", "StackPolicyURL"],
    ),
    // `AWS::Lambda::Function`: the MEMBERS of the deployment package a create deploys — the
    // inline source, the Amazon S3 object holding the package, the image and the key the
    // package is encrypted under — none of which `lambda:GetFunction`, the call the type's
    // read handler reads a function with, reports as a member of that property; and the
    // SnapStart setting a request STATES, which that service reports back under the type's
    // own `SnapStartResponse` instead. The package itself is part of the model either way,
    // which is why the pointers name its members rather than the property that holds them.
    (
        "AWS::Lambda::Function",
        &[
            "Code/ImageUri",
            "Code/S3Bucket",
            "Code/S3Key",
            "Code/S3ObjectVersion",
            "Code/SourceKMSKeyArn",
            "Code/ZipFile",
            "SnapStart",
        ],
    ),
    // `AWS::SSM::Parameter`: the properties the type's read handler, which reads a
    // parameter through `ssm:GetParameter`, does not report — that call answers with the
    // parameter's name, type, value and data type and with none of these.
    (
        "AWS::SSM::Parameter",
        &["AllowedPattern", "Description", "Policies", "Tier"],
    ),
    // `AWS::SecretsManager::Secret`: the two forms a declaration STATES the secret's value in
    // — the value itself and the generation parameters the owning service draws one from —
    // neither of which `secretsmanager:DescribeSecret`, the call the type's read handler reads
    // a secret with, reports: a secret's value is answered only by that service's own
    // `GetSecretValue`.
    (
        "AWS::SecretsManager::Secret",
        &["SecretString", "GenerateSecretString"],
    ),
    // `AWS::StepFunctions::StateMachine`: the three forms a request STATES the Amazon States
    // Language definition in beside `DefinitionString` — the definition as the JSON object a
    // template writes inline, the S3 object holding one, and the placeholder values filled
    // into it — none of which `states:DescribeStateMachine`, the call the type's read handler
    // reads a state machine with, reports: it answers the definition as `DefinitionString`.
    (
        "AWS::StepFunctions::StateMachine",
        &[
            "Definition",
            "DefinitionS3Location",
            "DefinitionSubstitutions",
        ],
    ),
];

/// The properties of `type_name` a patch may only `add`: the type's declared
/// `writeOnlyProperties`, in the order the schema declares them, so a refusal lists them
/// the way the schema does.
pub fn write_only_properties(type_name: &str) -> &'static [&'static str] {
    WRITE_ONLY_PROPERTIES
        .iter()
        .find(|(name, _)| *name == type_name)
        .map_or(&[], |(_, properties)| *properties)
}

/// How a mutating operation words a patch that updates a write-only property with an
/// operation other than `add`: the schema list that classifies them, the properties as the
/// pointers into the RESOURCE MODEL the patch names them by — the model is where the
/// operation found nothing to update — and the one operation that may set them.
pub fn write_only_message(properties: &[&str]) -> String {
    let pointers: Vec<String> = properties
        .iter()
        .map(|property| format!("/{property}"))
        .collect();
    format!(
        "Invalid patch update: writeOnlyProperties [{}] can only be updated using 'add' \
         operation",
        pointers.join(", ")
    )
}

/// One resource model of `type_name` as this service REPORTS it: the properties the
/// resource carries, WITHOUT anything the type's registry schema declares
/// `writeOnlyProperties` ([`write_only_properties`]).
///
/// A resource model is serialised from the resource type's schema, and a write-only
/// property is one a caller SETS that the type's READ handler does not report — so it is
/// part of no model this service reports, neither the `Properties` of a
/// `ResourceDescription` nor the `ResourceModel` of a `ProgressEvent`. A client that
/// round-trips a reported model into a later request, or diffs one against a desired state,
/// therefore never sees a property no read of the resource would answer with, and a value
/// the schema keeps out of the model is reported by nothing here.
///
/// A pointer that names a MEMBER of a structured property drops that MEMBER and keeps the
/// structure, which is what the pointer says: a property whose every member a caller sets is
/// still part of the model, reported as the empty structure its members were dropped from.
///
/// The value itself is untouched where the resource LIVES: it was applied, and the owning
/// service's own API is what reports it. A property is matched by the name the schema
/// spells it with, which is the name a model carries it under, and a type whose schema
/// declares no write-only property is reported exactly as it is.
pub fn reported_model(type_name: &str, properties: &Value) -> Value {
    let write_only = write_only_properties(type_name);
    let Some(model) = properties.as_object().filter(|_| !write_only.is_empty()) else {
        return properties.clone();
    };
    Value::Object(
        model
            .iter()
            .filter(|(property, _)| !write_only.contains(&property.as_str()))
            .map(|(property, value)| {
                (
                    property.clone(),
                    without_write_only_members(property, value, write_only),
                )
            })
            .collect(),
    )
}

/// The resource model a mutating request SUBMITS, as the wire carries it: the model the
/// request asks the resource to be, which is what the event accepting that request reports.
///
/// A desired state is the model a caller asks for, so it carries none of the properties the
/// type's registry schema declares read-only ([`read_only_properties`]): the OWNING service
/// computes each of those, no desired state states one, and the model a resource type's
/// handler is handed to carry the work out therefore has none of them. The primary
/// identifier stays whatever the schema says about it — the model a handler is handed names
/// the resource it acts on — which is the one read-only property that list already keeps.
///
/// Everything else is projected exactly as a READ projects it ([`reported_model`]), so the
/// model one request's event reports and the model a later read reports cannot disagree
/// about a property's name or value.
pub fn submitted_model(type_name: &str, identifier_property: &str, properties: &Value) -> String {
    let read_only = read_only_properties(type_name, identifier_property);
    let Some(model) = properties.as_object().filter(|_| !read_only.is_empty()) else {
        return rendered_properties(type_name, properties);
    };
    let submitted = Value::Object(
        model
            .iter()
            .filter(|(property, _)| !read_only.contains(property))
            .map(|(property, value)| (property.clone(), value.clone()))
            .collect(),
    );
    rendered_properties(type_name, &submitted)
}

/// `value`, as the model reports the property `property` holds it under: without the members
/// a write-only pointer of the form `<property>/<member>` names.
///
/// A list of such structures is projected entry by entry, because a pointer into a list of
/// structures names the member the same way: the schema states the member of the structure,
/// and every entry of the list carries that structure.
fn without_write_only_members(property: &str, value: &Value, write_only: &[&str]) -> Value {
    let prefix = format!("{property}/");
    let members: Vec<&str> = write_only
        .iter()
        .filter_map(|pointer| pointer.strip_prefix(&prefix))
        .collect();
    if members.is_empty() {
        return value.clone();
    }
    match value {
        Value::Object(held) => Value::Object(
            held.iter()
                .filter(|(member, _)| !members.contains(&member.as_str()))
                .map(|(member, held)| (member.clone(), held.clone()))
                .collect(),
        ),
        Value::Array(entries) => Value::Array(
            entries
                .iter()
                .map(|entry| without_write_only_members(property, entry, write_only))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// How a mutating operation words a `PatchDocument` its reader would not take, with the
/// prefix Cloud Control API states such a refusal behind.
pub fn invalid_patch_document_message(detail: &str) -> String {
    format!("Invalid PatchDocument: {detail}")
}

/// How the patch reader states an operation whose pointer resolved to nothing in the model
/// the document was applied to: the operation RFC 6902 names, as the reader spells it, and
/// the path the request provided.
///
/// The path is reported the way the reader reports a pointer it has READ — its tokens
/// behind the root separator it reads them from — so a document's own `/X` is stated as
/// `//X`, the reader's separator before the document's own.
pub fn no_such_path_message(operation: &str, path: &str) -> String {
    patch_operation_message(
        operation,
        &format!("noSuchPath in source, path provided : /{path}"),
    )
}

/// How the patch reader states a step that ASSERTED a value the model it was applied to
/// does not hold.
///
/// The verdict is the reason alone: it names neither the pointer the step asserted on nor
/// either of the values that did not match, so the whole sentence is fixed for every such
/// step of every document.
pub fn value_mismatch_message(operation: &str) -> String {
    patch_operation_message(operation, "value mismatch")
}

/// How the patch reader states ANY verdict it reaches about one operation of a patch
/// document: the operation RFC 6902 names, spelled the way the reader spells it, and the
/// reason that step did not hold.
///
/// A verdict in this form is the whole `Message` the refusal carries — the reader's own
/// sentence is what Cloud Control API reports, with none of the prefixes a refusal decided
/// elsewhere is stated behind ([`invalid_patch_document_message`],
/// [`invalid_request_message`]).
pub fn patch_operation_message(operation: &str, reason: &str) -> String {
    format!("[{} Operation] {reason}", operation.to_ascii_uppercase())
}

/// What the document reader states about a `PatchDocument` it could not read as a list
/// of patch operations.
///
/// A patch document is read as a JSON ARRAY first, so a document whose first value
/// character is not `[` is refused by the reader before any operation is looked at, and
/// the complaint names where in the document that character is: the index of the
/// character read, its position on its line and the line it is on, all counted from the
/// document itself. A document that IS an array but carries something that is not a
/// patch operation fails later, on the operation rather than on the text.
pub fn patch_document_read_failure(document: &str) -> String {
    // Where the reader stopped: whitespace before the value is skipped, and the first
    // character of the value is the one it reports.
    let trimmed = document.trim_start();
    let skipped = &document[..document.len() - trimmed.len()];
    let value = trimmed.chars().next();
    if value == Some('[') {
        return "the document carries an operation that is not a JSON Patch operation".to_string();
    }
    // The character of the value itself is read before the reader gives up, so it counts
    // towards the index; a document that holds no value character at all leaves the
    // index at the whitespace it skipped.
    let read = usize::from(value.is_some());
    let index = skipped.chars().count() + read;
    let line = 1 + skipped.matches('\n').count();
    let on_line = match skipped.rfind('\n') {
        Some(newline) => skipped[newline + 1..].chars().count() + read,
        None => index,
    };
    format!(
        "A JSONArray text must start with '[' at {index} [character {} line {line}]",
        on_line + 1
    )
}

/// How a mutating operation words a resource another operation is already acting on: the
/// resource under contention and, when one is still running, the request that holds it.
///
/// The holding request is what lets a caller poll the operation that blocked it to
/// completion; a request that has since terminated leaves the resource named alone.
pub fn concurrent_operation_message(identifier: &str, holding_request: Option<&str>) -> String {
    match holding_request {
        Some(request_token) => format!(
            "Concurrent operation found for resource {identifier} with RequestToken \
             {request_token}"
        ),
        None => format!("Concurrent operation found for resource {identifier}"),
    }
}

/// How a mutating operation words a `ClientToken` that already named another request:
/// the token the caller submitted and the request it was first used for.
pub fn client_token_conflict_message(client_token: &str, request_token: &str) -> String {
    format!(
        "ClientToken {client_token} is already associated with an existing operation with \
         RequestToken {request_token}"
    )
}

/// How `GetResourceRequestStatus` words a token no request of this store answers to,
/// naming the token that was not found.
pub fn request_token_not_found_message(request_token: &str) -> String {
    format!("Request with token {request_token} was not found")
}

/// How a cancel words a request it will not cancel: the token the caller named and the
/// status that request has already reached, because "only resource operations requests
/// with a status of PENDING or IN_PROGRESS can be canceled".
pub fn request_already_in_status_message(request_token: &str, operation_status: &str) -> String {
    format!("Request {request_token} is already in status {operation_status}")
}

/// How an operation that names a `TypeName` words one the registry does not hold.
pub fn type_not_found_message(type_name: &str) -> String {
    format!("The type '{type_name}' cannot be found.")
}

/// How an operation words an action the resource type it names does not support: the type
/// from the request, and the resource action this operation performs.
pub fn unsupported_action_message(type_name: &str, action: &str) -> String {
    format!("Resource type {type_name} does not support {action} action")
}

/// How a mutating operation words a request it has no room to accept.
pub const THROTTLING_MESSAGE: &str = "Rate exceeded";

/// How a create words the service-side resource limit this store enforces.
pub fn resource_limit_message(type_name: &str) -> String {
    format!(
        "The account already holds the maximum of {MAX_RESOURCES} resources, so no resource of \
         type '{type_name}' can be created."
    )
}

// ---------------------------------------------------------------------------
// Wire rendering
// ---------------------------------------------------------------------------

/// The `ProgressEvent` one request record reports as.
///
/// Shared by the three mutating operations and `GetResourceRequestStatus`, so the event
/// a create answers with and the event a later status call reports cannot disagree about
/// one request. A LISTING of requests reports the narrower summary
/// [`request_summary`] projects from the same record.
pub fn progress_event(record: &RequestRecord) -> crate::ops::types::ProgressEvent {
    crate::ops::types::ProgressEvent {
        type_name: Some(record.type_name.clone()),
        identifier: record.identifier.clone(),
        request_token: Some(record.request_token.clone()),
        // "The unique token representing the Hooks operation for the request": the Hooks
        // operation the call that accepted this request ran ([`request_hooks`]).
        hooks_request_token: record.hooks_request_token.clone(),
        operation: Some(record.operation.clone()),
        operation_status: Some(record.operation_status.clone()),
        // Reported at the resolution this API states an instant to, never at the host
        // clock's own ([`reported_instant`]).
        event_time: Some(reported_instant(record.event_time)),
        resource_model: record.resource_model.clone(),
        status_message: record.status_message.clone(),
        error_code: record.error_code.clone(),
        retry_after: record.retry_after.map(reported_instant),
    }
}

/// The summary one request record reports as in a LISTING of resource operation requests.
///
/// A listing of requests reports each request's identity, operation, status and timing —
/// the type, the primary identifier, the request token, the operation, the operation
/// status, when it was initiated and, while one is owed, what the status says and when to
/// poll again. It reports no RESOURCE MODEL: the model of the resource a request left
/// behind is surfaced by the per-request reads, `GetResourceRequestStatus` for the request
/// and `GetResource` for the resource, so an enumeration of requests never carries that
/// payload. Every other member is the one [`progress_event`] reports, so a listing and a
/// status call still cannot disagree about a request.
pub fn request_summary(record: &RequestRecord) -> crate::ops::types::ProgressEvent {
    crate::ops::types::ProgressEvent {
        resource_model: None,
        ..progress_event(record)
    }
}

/// The `ResourceDescription` one stored resource reports as.
///
/// Shared by `GetResource` and `ListResources`, so the two cannot report different
/// properties for one resource. A LISTING reports the narrower projection
/// [`listed_resource_description`] builds from the same resource.
pub fn resource_description(
    resolved: &ResolvedResource,
) -> crate::ops::types::ResourceDescription {
    crate::ops::types::ResourceDescription {
        identifier: Some(resolved.identifier.clone()),
        properties: Some(rendered_properties(&resolved.type_name, &resolved.properties)),
    }
}

/// The resource types whose LIST handler answers each resource's WHOLE model rather than its
/// identity alone.
///
/// Catalog source: the call each type's list handler makes on the OWNING service. The handler
/// of most types enumerates identities — `ListResources` is the cheap inventory and
/// `GetResource` the authoritative read — but a handler whose owning service answers a whole
/// record per entry has the whole record to report and reports it:
/// `scheduler:ListScheduleGroups` answers each group's summary (its ARN, its state and the
/// instants it carries), `apigateway:GetRestApis` answers each api's own record and
/// `logs:DescribeLogGroups` answers each group's whole record, so none of those handlers has
/// anything left to fetch and the listing carries what it got.
///
/// A type absent from here is listed as its identity, which is what the generated resource
/// provider's list handler answers.
const LISTED_IN_FULL: &[&str] = &[
    "AWS::ApiGateway::RestApi",
    // A grant of Data Catalog permissions is enumerated by `lakeformation:ListPermissions`, which
    // answers the whole record of every grant on the resource — the principal it is held by, the
    // resource it is on and the two permission lists — so the type's list handler has nothing left
    // to fetch and the listing carries what it got
    // ([`owning_api::principal_permissions`]).
    "AWS::LakeFormation::PrincipalPermissions",
    "AWS::Logs::LogGroup",
    "AWS::Scheduler::ScheduleGroup",
];

/// The `ResourceDescription` one resource reports as in a LISTING of its type.
///
/// A listing is the resource type's own LIST handler answering, and what that handler answers
/// for each resource is its IDENTITY: `ResourceDescription.Identifier` is "the primary
/// identifier for the resource", and the rest of the model is what `GetResource` "can be used
/// to return information about" — so a listing reports each row's `Properties` as the
/// properties the type's schema points `primaryIdentifier` at and nothing else, and a caller
/// that wants the whole model reads the resource. A type whose list handler answers the whole
/// record is the exception, and [`LISTED_IN_FULL`] is where it is stated.
///
/// Held apart from [`resource_description`] for exactly that reason: a client that
/// distinguishes the cheap enumeration from the authoritative read has to be able to, and a
/// listing that carried the stored model for every type would report properties no listing of
/// the real service populates.
///
/// The properties are read off the resource's own model by the name the type's schema spells
/// them with, IGNORING ASCII case the way every other reading of an identifier property does
/// ([`property_named`]); a property the model does not carry is left out rather than reported
/// empty, because the listing reports what the resource holds.
pub fn listed_resource_description(
    resolved: &ResolvedResource,
) -> crate::ops::types::ResourceDescription {
    if LISTED_IN_FULL.contains(&resolved.type_name.as_str()) {
        return resource_description(resolved);
    }
    let mut projected = ::serde_json::Map::new();
    for property in identifier_properties(&resolved.type_name, &resolved.identifier_property) {
        if let Some((spelled, value)) = property_named(&resolved.properties, &property) {
            projected.insert(spelled, value.clone());
        }
    }
    crate::ops::types::ResourceDescription {
        identifier: Some(resolved.identifier.clone()),
        // Projected through the same schema rendering every reported model goes through, so a
        // property the schema keeps out of the model is out of a listing too.
        properties: Some(rendered_properties(
            &resolved.type_name,
            &Value::Object(projected),
        )),
    }
}

// ---------------------------------------------------------------------------
// Pagination tokens
// ---------------------------------------------------------------------------

/// The byte a page cursor puts between the type a listing is of and the identifier it
/// resumes after. A unit separator cannot occur in a `TypeName`, whose pattern admits
/// only alphanumerics and `::`.
const CURSOR_SEPARATOR: char = '\u{1f}';

/// The cursor that resumes a listing of `type_name` after `identifier`.
pub fn page_cursor(type_name: &str, identifier: &str) -> String {
    format!("{type_name}{CURSOR_SEPARATOR}{identifier}")
}

/// Encode `cursor` as an opaque `NextToken` this store can later recognise as its own:
/// the authenticated bytes of the cursor, hex-encoded.
pub fn encode_page_token(key: &PageTokenKey, cursor: &str) -> String {
    ::hex::encode(key.mint(cursor))
}

/// The identifier a `NextToken` resumes a listing of `type_name` after, or `None` for
/// any token THIS store did not mint for THAT type — one that is not hex, one too short
/// to carry an authenticator, one whose authenticator does not match the cursor it
/// travels with, and one minted for another type's listing.
pub fn decode_page_token(key: &PageTokenKey, type_name: &str, token: &str) -> Option<String> {
    let cursor = key.cursor_of(&::hex::decode(token).ok()?)?;
    let (cursor_type, identifier) = cursor.split_once(CURSOR_SEPARATOR)?;
    (cursor_type == type_name).then(|| identifier.to_string())
}

/// The position a request's `NextToken` names, or `None` when it names none.
///
/// The framework binds an absent member to `None` and an empty one to `Some("")`; an
/// empty token names no position, so a read takes it for no token at all and answers the
/// first page rather than refusing it.
pub fn requested_page_token(token: Option<&str>) -> Option<&str> {
    token.filter(|token| !token.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The constants this service writes onto the wire are values the model's own enums
    /// declare, so a typo cannot reach a client.
    #[test]
    fn the_wire_vocabulary_is_the_models_own() {
        for operation in [OPERATION_CREATE, OPERATION_UPDATE, OPERATION_DELETE] {
            assert!(
                crate::ops::types::OPERATION_VALUES.contains(&operation),
                "operation {operation:?}: not a value the model's Operation enum declares"
            );
        }
        for status in [
            STATUS_PENDING,
            STATUS_IN_PROGRESS,
            STATUS_SUCCESS,
            STATUS_FAILED,
            STATUS_CANCEL_IN_PROGRESS,
            STATUS_CANCEL_COMPLETE,
        ] {
            assert!(
                crate::ops::types::OPERATION_STATUS_VALUES.contains(&status),
                "status {status:?}: not a value the model's OperationStatus enum declares"
            );
        }
        for status in CANCELABLE_STATUSES.iter().chain(&CANCELLATION_STATUSES) {
            assert!(
                crate::ops::types::OPERATION_STATUS_VALUES.contains(status),
                "status {status:?}: not a value the model's OperationStatus enum declares"
            );
        }
        for code in [
            EffectFailure::ResourceGone.error_code(),
            EffectFailure::ResourceExists.error_code(),
            native::HANDLER_ERROR_ACCESS_DENIED,
            native::HANDLER_ERROR_GENERAL_SERVICE_EXCEPTION,
            native::UnreadableReference::Invalid(String::new()).handler_error_code(),
            native::UnreadableReference::Rejected(String::new()).handler_error_code(),
        ] {
            assert!(
                crate::ops::types::HANDLER_ERROR_CODE_VALUES.contains(&code),
                "error code {code:?}: not a value the model's HandlerErrorCode enum declares"
            );
        }
    }

    /// The registry holds a record per resource TYPE, so a name of the right SHAPE — and
    /// even one whose namespace the registry does publish types under — is still not a type
    /// the registry can find.
    #[test]
    fn only_a_type_the_registry_publishes_is_a_registered_type() {
        for registered in [
            // Not a type any check of this service names: the rule is about the catalogue,
            // not about the types one suite happens to use.
            "AWS::Kinesis::Stream",
            "AWS::S3::Bucket",
            // A publisher whose own catalogue of type names this emulator does not hold.
            "Alexa::ASK::Skill",
            // The generic custom resource, which the registry holds a record for as well.
            "AWS::CloudFormation::CustomResource",
        ] {
            assert!(
                type_is_registered(registered),
                "type {registered:?}: expected the registry to hold it"
            );
        }
        // Every type a handler block is recorded for is a record of the same registry: a
        // record ABOUT a type is a record OF it.
        for recorded in ::service_common::cfn_provisioning::handler_catalogued_resource_types() {
            assert!(
                type_is_registered(recorded),
                "type {recorded:?}: a type whose handlers the registry reports must be one it \
                 holds"
            );
        }
        // And every type this service itself SERVES: a provider that states a type's declared
        // properties acts on resources of it, as does the owning service's own API for a type
        // reached that way, so a registry answer that did not hold one would refuse an action
        // this emulator can carry out.
        let served = native::DECLARED_PROPERTIES
            .iter()
            .map(|(type_name, _)| *type_name)
            .chain([
                owning_api::stacks::TYPE_NAME,
                owning_api::apis::TYPE_NAME,
                owning_api::functions::TYPE_NAME,
            ]);
        for type_name in served {
            assert!(
                type_is_registered(type_name),
                "type {type_name:?}: a type this service serves must be one the registry holds"
            );
        }
        for unregistered in [
            // A resource segment nothing publishes, under a namespace that does publish
            // types — what tells a type-keyed registry from a namespace-keyed one.
            "AWS::Logs::Absentkind",
            "AWS::S3::Bucketeer",
            // The same name a published type has, spelled in another case.
            "AWS::Logs::Loggroup",
            "AWS::NoSuchService::FakeResource",
            "AWS::SimParityProbe::NoSuchType",
            "AWS::Custom::Widget",
            "Sqs::Queue",
            "AWS::SQS::Queue::Extra",
        ] {
            assert!(
                !type_is_registered(unregistered),
                "type {unregistered:?}: expected the registry to hold no such type"
            );
        }
    }

    /// A page token round-trips under the key and the type that minted it, and under
    /// nothing else.
    #[test]
    fn a_page_cursor_round_trips_only_for_the_type_it_was_minted_for() {
        let key = PageTokenKey::new();
        let token = encode_page_token(&key, &page_cursor("AWS::S3::Bucket", "demo-bucket"));
        assert_eq!(
            decode_page_token(&key, "AWS::S3::Bucket", &token).as_deref(),
            Some("demo-bucket"),
            "the cursor must round-trip for the type it was minted for"
        );
        assert_eq!(
            decode_page_token(&key, "AWS::Logs::LogGroup", &token),
            None,
            "a token minted for one type must not resume another type's listing"
        );
        assert_eq!(
            decode_page_token(&PageTokenKey::new(), "AWS::S3::Bucket", &token),
            None,
            "a token minted under another key must not decode"
        );
        assert_eq!(
            decode_page_token(&key, "AWS::S3::Bucket", "not-hex"),
            None,
            "a token a caller wrote must not decode"
        );
    }

    /// Absence and the empty string are different member sets, so a retry that drops a
    /// member is not mistaken for the request that sent it empty.
    #[test]
    fn a_fingerprint_distinguishes_absence_from_emptiness() {
        let absent = request_fingerprint(&[Some("CreateResource"), None]);
        let empty = request_fingerprint(&[Some("CreateResource"), Some("")]);
        assert_ne!(
            absent, empty,
            "an absent member must not digest like an empty one"
        );
        assert_eq!(
            absent,
            request_fingerprint(&[Some("CreateResource"), None]),
            "the same member set must digest alike"
        );
    }

    /// One accepted create of a type no provider stands behind, carrying `status`.
    fn record_in(status: &str, now: SystemTime) -> RequestRecord {
        let mut record = RequestRecord::accepted(
            "a-request-token".to_string(),
            "AWS::Kinesis::Stream".to_string(),
            Some("stream".to_string()),
            OPERATION_CREATE,
            now,
            ResourceEffect::Create {
                properties: ::serde_json::json!({ "StreamName": "stream" }),
                identifier_property: "StreamName".to_string(),
                type_version_id: None,
                region: DEFAULT_REGION.to_string(),
            },
            None,
        );
        record.operation_status = status.to_string();
        record
    }

    /// A cancel acts exactly on a request in one of the two cancelable statuses, answers a
    /// request its own earlier call already canceled, and refuses every other status — and
    /// the work it abandons is never applied.
    ///
    /// The rows are the model's OWN `OperationStatus` enum
    /// (`smithy_query(query="shape",shape="OperationStatus")`), so every status a request
    /// can carry is a case — the terminal ones and the two a cancellation itself reaches.
    #[test]
    fn a_cancel_acts_only_inside_the_cancelable_window() {
        let native = NativeResources::for_engine(&());
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        for status in crate::ops::types::OPERATION_STATUS_VALUES {
            let mut store = ComAmazonawsCloudcontrolCloudapiserviceState::default();
            store
                .record_request(record_in(status, now))
                .expect("an empty store takes one record");
            let verdict = store.cancel_request("a-request-token", now);
            if is_cancelable_status(status) {
                let canceling = match &verdict {
                    CancelVerdict::Canceling(record) => record.operation_status.clone(),
                    other => panic!(
                        "case {status:?}: expected the request to be canceled, got {other:?}"
                    ),
                };
                assert_eq!(
                    canceling, STATUS_CANCEL_IN_PROGRESS,
                    "case {status:?}: expected the canceling status, got {canceling:?}"
                );
                // The cancellation is what the request now owes the clock, and settling it
                // applies none of the work the request was carrying: nothing is provisioned.
                store.materialise_due(now + RESOURCE_OPERATION_SPAN, &native);
                assert_eq!(
                    store
                        .request("a-request-token")
                        .map(|record| record.operation_status.as_str()),
                    Some(STATUS_CANCEL_COMPLETE),
                    "case {status:?}: expected the request to settle as canceled, got {:?}",
                    store.request("a-request-token")
                );
                assert_eq!(
                    store.resource_count(),
                    0,
                    "case {status:?}: a canceled create must provision nothing"
                );
                assert!(
                    store
                        .resolve(&native, DEFAULT_REGION, "AWS::Kinesis::Stream", "stream")
                        .is_none(),
                    "case {status:?}: a canceled create must leave no resource to resolve"
                );
            } else if is_cancellation_status(status) {
                // A request already in one of the cancellation statuses is one a cancel put
                // there, so the repeat answers that cancellation and moves nothing.
                match &verdict {
                    CancelVerdict::Canceling(record) => assert_eq!(
                        record.operation_status, *status,
                        "case {status:?}: the repeat must answer the request as it stands, \
                         got {:?}",
                        record.operation_status
                    ),
                    other => panic!(
                        "case {status:?}: expected the cancellation to be answered, got \
                         {other:?}"
                    ),
                }
                assert_eq!(
                    store
                        .request("a-request-token")
                        .map(|record| record.operation_status.as_str()),
                    Some(*status),
                    "case {status:?}: an idempotent repeat must leave the request as it was, \
                     got {:?}",
                    store.request("a-request-token")
                );
            } else {
                match &verdict {
                    CancelVerdict::NotCancelable(reported) => assert_eq!(
                        reported, status,
                        "case {status:?}: expected the refusal to name that status, got \
                         {reported:?}"
                    ),
                    other => panic!(
                        "case {status:?}: expected the cancel to be refused, got {other:?}"
                    ),
                }
                assert_eq!(
                    store
                        .request("a-request-token")
                        .map(|record| record.operation_status.as_str()),
                    Some(*status),
                    "case {status:?}: a refused cancel must leave the request as it was, got \
                     {:?}",
                    store.request("a-request-token")
                );
            }
        }
        let mut empty = ComAmazonawsCloudcontrolCloudapiserviceState::default();
        assert!(
            matches!(
                empty.cancel_request("a-request-token", now),
                CancelVerdict::NotFound
            ),
            "case no such request: expected the token to name nothing"
        );
    }
}
