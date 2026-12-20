// SPDX-License-Identifier: CC0-1.0

//! The INFERENCE ROUTER slice of this service's state: the [`InferenceRouter`] record
//! `CreateInferenceRouter` writes and `DescribeInferenceRouter` replays, with the ARN kind,
//! the statuses, the clock span, the destination check and the lookups that belong to it.
//!
//! One submodule rather than more lines in [`crate::state`], because this is one resource
//! kind with its own key, quota, status span and lookups: a reader looking for how an
//! inference router is stored finds all of it here, and the parent module carries a single
//! map field for it.
//!
//! Keyed by `(Region, InferenceRouterName)`: `CreateInferenceRouter$InferenceRouterName` is
//! documented unique "within your account in the current Amazon Web Services Region", and the
//! ARN carries the Region beside the name, so the Region a caller created a router in is part
//! of its identity and a reader signing for another Region does not find it.
//!
//! A router is returned in a NON-TERMINAL status ("The router's status is Creating until it's
//! ready to use", `CreateInferenceRouter`), so its move to `InService` is owed by the clock:
//! the due instant is stored at create time and the readers only materialise what is already
//! due ([`InferenceRouter::settle_status`]), so a read never changes what a later caller sees
//! and the transient status is observable because the span is never zero.

use super::*;

use crate::ops::types::RoutingTarget;

/// The ARN resource kind an inference router carries, i.e. the `<kind>` in [`resource_arn`].
/// Fixed by `InferenceRouterArn`'s modelled pattern
/// (`^arn:aws[a-z-]*:sagemaker:[a-z0-9-]+:[0-9]{12}:inference-router/...`), and named once
/// here so the create mints and the readers match the same ARN.
pub const INFERENCE_ROUTER_KIND: &str = "inference-router";

/// The kind label the family's not-found sentence names an inference router by: the refusals
/// of a router the account does not hold in the Region signed for quote the
/// `InferenceRouterName` the request carried, which is the only member any operation of this
/// family addresses a router by, so every one of them words the same fact the same way. See
/// [`inference_router_not_found`].
pub const INFERENCE_ROUTER_KIND_LABEL: &str = "inference router";

/// See [`MODEL_QUOTA`]: the same bound on the inference-router store, which
/// `CreateInferenceRouter` answers `ResourceLimitExceeded` past.
pub const INFERENCE_ROUTER_QUOTA: usize = 1_000;

/// `InferenceRouterStatus`'s members this slice reaches: "The inference router is being
/// created" and "The inference router's latest change has been applied, and the router is
/// ready" (the modelled enum also declares `Updating`, `Failed` and `Deleting`, which the
/// update and the delete of a router reach). Named once here so no handler compares a bare
/// string literal.
pub const INFERENCE_ROUTER_STATUS_CREATING: &str = "Creating";
/// See [`INFERENCE_ROUTER_STATUS_CREATING`].
pub const INFERENCE_ROUTER_STATUS_IN_SERVICE: &str = "InService";

/// How long after `CreateInferenceRouter` the clock owes the `Creating` -> `InService`
/// transition.
///
/// "The router's status is Creating until it's ready to use" (`CreateInferenceRouter`), so a
/// caller that describes the router straight after creating it still observes `Creating`, and
/// one that waits observes `InService`. Real SageMaker AI takes its own time; the span here is
/// compressed, never zero, and the due instant is STORED rather than slept on — see
/// [`InferenceRouter::settle_status`].
pub const INFERENCE_ROUTER_IN_SERVICE_AFTER: Duration = Duration::from_secs(3);

/// Why a create presenting a `ClientToken` already spent on a DIFFERENT request is refused.
///
/// "If you reuse a client token, use the same request parameters. Otherwise, the request
/// fails" (`CreateInferenceRouter$ClientToken`), so a retry that changed what it asks for is
/// not the original call and is answered with the operation's modelled `ConflictException`
/// rather than with the ARN of a router it did not describe. The sentence is this service's
/// recorded idempotency-reuse template, naming the entity and the identity of the record the
/// token was spent on.
pub fn inference_router_client_token_reused(name: &str) -> String {
    format!(
        "Specified idempotent client token in Inference router with Name:{name} was used with \
         different request parameters within the idempotency window."
    )
}

/// Why a reader could not resolve an inference router.
///
/// The SageMaker family's own sentence for a resource the account does not hold, called from
/// `service_common::sagemaker_resource_refusal` — the shared module that module's own header
/// says every new caller is to use, while this crate's [`could_not_find`] copy awaits the
/// migration that header records. The identifier it names is the caller's OWN:
/// `InferenceRouterName` is the only member any operation of this family addresses a router by,
/// so the name the request carried is what the sentence quotes.
pub fn inference_router_not_found(name: &str) -> String {
    ::service_common::sagemaker_resource_refusal::could_not_find(INFERENCE_ROUTER_KIND_LABEL, name)
}

/// Why a routing target naming the same destination twice is refused: "Each destination can
/// appear only once in a routing target" (`RoutingTarget$Destinations`).
///
/// The recorded sentence for that rule, which names the routing target and the destination it
/// repeats, both taken from the request.
pub fn duplicate_destination(target: &str, destination: &str) -> String {
    format!(
        "Routing target {target} lists the destination {destination} more than once. Each \
         destination may appear at most once within a routing target."
    )
}

/// Why a request carrying two routing targets of one name is refused: "The name must be
/// unique within the router" (`RoutingTarget$Name`). Worded on the recorded sentence
/// [`duplicate_destination`] states for the sibling rule of the same member's list.
pub fn duplicate_routing_target(target: &str) -> String {
    format!(
        "Inference router lists the routing target {target} more than once. Each routing \
         target name may appear at most once within an inference router."
    )
}

/// Why a destination of the wrong INFERENCE MODE is refused: "In an asynchronous routing
/// target, every destination must be an asynchronous inference endpoint. In a real-time
/// routing target, no destination can be one" (`RoutingTarget$Destinations`).
///
/// `asynchronous` is whether the routing target carries
/// `RoutingTarget$AsyncInferenceConfig`, which is what makes it asynchronous ("Specify this
/// setting to make the routing target asynchronous. If you omit it, the routing target serves
/// real-time requests").
pub fn destination_wrong_mode(target: &str, destination: &str, asynchronous: bool) -> String {
    if asynchronous {
        format!(
            "Routing target {target} is asynchronous, and its destination {destination} is not \
             an asynchronous inference endpoint. In an asynchronous routing target, every \
             destination must be an asynchronous inference endpoint."
        )
    } else {
        format!(
            "Routing target {target} is real-time, and its destination {destination} is an \
             asynchronous inference endpoint. In a real-time routing target, no destination \
             can be one."
        )
    }
}

/// `RoutingStatus`'s three members, named once here so no handler compares a bare string
/// literal: whether the router can send a destination requests.
///
/// "The destination is serving, and the inference router can send it requests."
pub const ROUTING_STATUS_ROUTABLE: &str = "Routable";
/// "The destination can't serve requests now, or it doesn't exist in your account."
pub const ROUTING_STATUS_UNROUTABLE: &str = "Unroutable";
/// "SageMaker AI couldn't check the destination. The destination might be serving."
pub const ROUTING_STATUS_UNKNOWN: &str = "Unknown";

/// What this store knows about one DESTINATION of a routing target: whether the resource it
/// names can be checked here at all, and — where it can — whether it exists and what
/// inference mode it serves.
///
/// SageMaker AI "accepts an endpoint that it can't check, for example one that doesn't exist"
/// (`CreateInferenceRouter`), so this is the distinction both the create's mode check and the
/// describe's `RoutingStatus` rest on, resolved in ONE place rather than twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DestinationCheck {
    /// The destination names no resource this emulator holds the control plane for — another
    /// account, another Region, or an identifier that is no SageMaker resource ARN at all —
    /// so nothing here can say whether it serves.
    Unchecked,
    /// The account holds no endpoint or inference component in this Region under the name the
    /// destination ARN carries.
    Missing,
    /// The destination resolves to a resource of this account in this Region.
    Resolved {
        /// Whether the destination is serving requests right now: an endpoint that is
        /// `InService`, or one whose next deployment is still rolling out while the fleet
        /// that is serving keeps serving.
        serving: bool,
        /// Whether the destination serves ASYNCHRONOUS inference, i.e. the endpoint behind it
        /// was created from a configuration carrying `AsyncInferenceConfig`.
        asynchronous: bool,
    },
}

impl DestinationCheck {
    /// The `RoutingStatus` this check reports for the destination, as the modelled enum
    /// documents its three members.
    pub fn routing_status(self) -> &'static str {
        match self {
            DestinationCheck::Unchecked => ROUTING_STATUS_UNKNOWN,
            DestinationCheck::Missing => ROUTING_STATUS_UNROUTABLE,
            DestinationCheck::Resolved { serving: true, .. } => ROUTING_STATUS_ROUTABLE,
            DestinationCheck::Resolved { serving: false, .. } => ROUTING_STATUS_UNROUTABLE,
        }
    }
}

/// An inference router created by `CreateInferenceRouter`, as `DescribeInferenceRouter`
/// replays it.
///
/// Holds exactly what the create carried plus what the service assigns: the ARN it minted, the
/// status it is in and the two instants it reports. The destinations are stored WITHOUT the
/// `RoutingStatus` a request may have carried, because that member is the service's reading of
/// a destination rather than the caller's: the readers resolve it against the store each time
/// they report one ([`DestinationCheck`]), so a destination that stops serving stops being
/// reported as routable.
///
/// `in_service_at` is the instant the clock owes the `Creating` -> `InService` transition; it
/// is stored, never slept on, and materialised by whichever reporting call first runs at or
/// after it.
#[derive(Debug, Clone)]
pub struct InferenceRouter {
    pub name: String,
    pub arn: String,
    pub routing_targets: Vec<RoutingTarget>,
    pub tags: Vec<Tag>,
    /// The `ClientToken` the create presented, or `None` when it presented none: what makes a
    /// retry of that one call answer the ARN it already minted instead of a second router
    /// (`CreateInferenceRouter$ClientToken` is modelled `@idempotencyToken`).
    pub client_token: Option<String>,
    pub status: String,
    pub status_reason: Option<String>,
    pub creation_time: SystemTime,
    pub last_modified_time: SystemTime,
    pub in_service_at: SystemTime,
}

impl InferenceRouter {
    /// Materialise the `Creating` -> `InService` transition the clock already owes, the way
    /// [`crate::state::Endpoint::settle_status`] does for an endpoint: it was due at
    /// `in_service_at` whether or not anybody called, and `last_modified_time` moves to that
    /// instant rather than to "now", so the value is stable across later reads.
    ///
    /// Answers whether the transition happened on this call, so the caller can record it.
    pub fn settle_status(&mut self, now: SystemTime) -> bool {
        if self.status == INFERENCE_ROUTER_STATUS_CREATING && now >= self.in_service_at {
            self.status = INFERENCE_ROUTER_STATUS_IN_SERVICE.to_string();
            self.last_modified_time = self.in_service_at;
            return true;
        }
        false
    }
}

/// Whether a routing target serves ASYNCHRONOUS inference: it does exactly when it carries
/// `RoutingTarget$AsyncInferenceConfig` ("Specify this setting to make the routing target
/// asynchronous. If you omit it, the routing target serves real-time requests").
pub fn routing_target_is_asynchronous(target: &RoutingTarget) -> bool {
    target.async_inference_config.is_some()
}

/// `InferenceRouterRoutingPreference`'s two members, named once here so no handler compares a
/// bare string literal: "how the inference router chooses among the routing target's
/// destinations".
///
/// "The default is `LocalRegionFirst`" (`RoutingTarget$RoutingPreference`), so that is what a
/// target naming no preference is stored with — resolved ONCE, where the record is written,
/// rather than left to each reader to decide again.
pub const ROUTING_PREFERENCE_LOCAL_REGION_FIRST: &str = "LocalRegionFirst";
/// See [`ROUTING_PREFERENCE_LOCAL_REGION_FIRST`]: the preference that "is supported only for
/// asynchronous routing targets".
pub const ROUTING_PREFERENCE_INSTANCE_POOL_ORDER: &str = "InstancePoolOrder";

/// Why a REAL-TIME routing target naming [`ROUTING_PREFERENCE_INSTANCE_POOL_ORDER`] is
/// refused: that preference "is supported only for asynchronous routing targets"
/// (`RoutingTarget$RoutingPreference`).
pub fn routing_preference_needs_async(target: &str) -> String {
    format!(
        "Routing target {target} is real-time, so it cannot use the routing preference \
         {ROUTING_PREFERENCE_INSTANCE_POOL_ORDER}. That routing preference is supported only \
         for asynchronous routing targets."
    )
}

/// The routing targets a create or an update STORES for what the request carried: the targets
/// as sent, with every destination's `RoutingStatus` cleared and the routing preference
/// resolved to the documented default where the request named none.
///
/// `RoutingStatus` is the service's reading of a destination rather than something the caller
/// configures, so it is resolved against the store each time a destination is reported
/// ([`ComAmazonawsSagemakerSagemakerState::destination_check`]) instead of being replayed from
/// a request. Stated once here so the create and the update of a router store the same shape.
pub fn stored_routing_targets(targets: &[RoutingTarget]) -> Vec<RoutingTarget> {
    targets
        .iter()
        .map(|target| RoutingTarget {
            name: target.name.clone(),
            destinations: target
                .destinations
                .iter()
                .map(|destination| crate::ops::types::Destination {
                    resource_arn: destination.resource_arn.clone(),
                    routing_status: None,
                })
                .collect(),
            async_inference_config: target.async_inference_config.clone(),
            routing_preference: Some(
                target
                    .routing_preference
                    .clone()
                    .unwrap_or_else(|| ROUTING_PREFERENCE_LOCAL_REGION_FIRST.to_string()),
            ),
        })
        .collect()
}

impl ComAmazonawsSagemakerSagemakerState {
    /// Whether another inference router fits, i.e. the store is below
    /// [`INFERENCE_ROUTER_QUOTA`].
    pub fn inference_routers_below_quota(&self) -> bool {
        self.inference_routers.len() < INFERENCE_ROUTER_QUOTA
    }

    /// The router a retry of `CreateInferenceRouter` presenting `client_token` already created
    /// in `region`, or `None` when the token is new there.
    ///
    /// An idempotency token identifies one CALL of the operation, so the record it created is
    /// what a request presenting it again answers with — rather than a second router, or a
    /// refusal of a name the same caller already took.
    pub fn inference_router_by_client_token(
        &self,
        region: &str,
        client_token: &str,
    ) -> Option<&InferenceRouter> {
        self.inference_routers
            .iter()
            .find(|((router_region, _), router)| {
                router_region == region && router.client_token.as_deref() == Some(client_token)
            })
            .map(|(_, router)| router)
    }

    /// What this store knows about the destination `destination_arn` names for a router in
    /// `region`, materialising any clock-owed transition of the endpoint behind it and
    /// answering that endpoint's ARN when one was materialised, so the caller can record the
    /// state change.
    ///
    /// A destination is one SageMaker AI can check only where this emulator holds that
    /// Region's control plane: a `DestinationResourceArn` naming another account, another
    /// Region or anything that is no SageMaker resource ARN is [`DestinationCheck::Unchecked`]
    /// — "SageMaker AI couldn't check the destination" — and is accepted unchecked, the way
    /// the real service accepts "an endpoint that it can't check". An inference component is
    /// served by the endpoint hosting it, so a component destination reports that endpoint's
    /// mode and whether it is serving.
    pub fn destination_check(
        &mut self,
        now: SystemTime,
        region: &str,
        destination_arn: &str,
    ) -> (DestinationCheck, Option<String>) {
        let Some(resource) = arn_resource(destination_arn, region) else {
            return (DestinationCheck::Unchecked, None);
        };
        // The two resource kinds a `DestinationResourceArn` may name
        // (`…:(endpoint|inference-component)/<name>`); anything else names no destination this
        // service serves, so nothing here can check it.
        let endpoint_name = match resource.split_once('/') {
            Some(("endpoint", name)) => name.to_string(),
            Some(("inference-component", name)) => {
                let Some(component) = self
                    .inference_components
                    .get(name)
                    .filter(|component| component.arn == destination_arn)
                else {
                    return (DestinationCheck::Missing, None);
                };
                component.endpoint_name.clone()
            }
            _ => return (DestinationCheck::Unchecked, None),
        };
        let Some(endpoint) = self.endpoints.get_mut(&endpoint_name) else {
            return (DestinationCheck::Missing, None);
        };
        // The only write resolving a destination makes: the deployment the clock already owed
        // that endpoint. It was due at the stored instant whether or not anybody asked about
        // the router, so what a later caller sees is unchanged.
        let settled = endpoint
            .settle_status(now)
            .then(|| endpoint.arn.clone());
        let check = DestinationCheck::Resolved {
            // An endpoint part-way through a deployment keeps serving on the fleet that is
            // already up (`Endpoint::settle_update`), so both statuses are serving ones.
            serving: endpoint.status == STATUS_IN_SERVICE || endpoint.status == STATUS_UPDATING,
            asynchronous: endpoint.async_inference_config.is_some(),
        };
        (check, settled)
    }
}

/// Register `router` and its routing targets with the inference router's DATA PLANE, so the
/// router this control plane created is one that plane really holds.
///
/// `SageMakerInferenceRouterRuntime` serves `InvokeInferenceRouter` and
/// `InvokeInferenceRouterAsync` out of its own registry, and its model binds no operation that
/// writes one — the registry is written through that service's registration seam instead. The
/// router's control plane is what creates a router, so this is the call that makes the created
/// resource routable: without it a caller that creates a router and invokes it is told by the
/// data plane that no such router exists.
///
/// `ready` says, per destination ARN, whether that destination can take a request right now —
/// resolved by [`ComAmazonawsSagemakerSagemakerState::destination_check`] against this
/// account's own state, so a destination nothing here holds or nothing here can check is not
/// registered as one that serves. What a destination ANSWERS is the destination's own, and no
/// answer is registered for it: the router reports a destination that did not respond rather
/// than an inference nothing computed.
///
/// Both stores live on the SAME shared engine and are reached by the same downcast of it, so a
/// caller that reached this service's own state ([`crate::state::service_state`], which every
/// handler does before anything else and refuses with [`NO_STATE`] without) is on an engine
/// that carries the data plane's store too: there is no reachable case in which this registers
/// nothing, which is why it answers nothing.
///
/// REGISTERED BY THE CREATE, not by the transition the clock owes the router. The router's
/// STATUS lives in the control plane, which is what reports it and what a caller polls; the data
/// plane's registry holds the routing configuration and no status, and its invocations model no
/// "the router is not ready yet" failure at all (`ModelNotReadyException` is a DESTINATION that
/// "isn't ready to serve the model"). Registering the configuration when the router is created
/// is therefore what this seam can say truthfully; withholding it until the transition falls due
/// would leave the router unroutable until something happened to read it, and representing
/// `Creating` down there would mean choosing an error class the data plane's model does not
/// declare for it.
///
/// ONE REGION PER NAME, because that is what the data plane can address. Its route is
/// `/inference-routers/{InferenceRouterName}/invocations`, so the name is the whole identifier
/// an invocation carries and its registry is keyed by that name, recording the router's Region
/// on the registration that created the entry. This control plane keys routers by `(Region,
/// InferenceRouterName)`, so the same name can name two routers here. Such a second router is
/// left UNREGISTERED rather than merged into the entry of the Region that holds the name: a
/// merge would let an invocation of one Region's router reach a destination of the other's,
/// which is worse than a router whose data plane does not answer. Its control-plane record is
/// untouched, and `DescribeInferenceRouter` reports it like any other.
pub fn register_with_data_plane<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    router: &InferenceRouter,
    ready: &BTreeMap<String, bool>,
) {
    use ::service_com_amazonaws_sagemakerinferencerouterruntime_sagemakerinferencerouterruntime::state as router_runtime;

    let Some(registry) = router_runtime::service_state(engine) else {
        return;
    };
    let mut held = registry.lock();
    if held
        .router(&router.name)
        .is_some_and(|registered| registered.region != region)
    {
        return;
    }
    held.put_router(region, &router.name);
    for target in &router.routing_targets {
        let destinations = target
            .destinations
            .iter()
            .map(|destination| {
                let mut registered =
                    router_runtime::Destination::new(destination.resource_arn.clone());
                if !ready
                    .get(&destination.resource_arn)
                    .copied()
                    .unwrap_or(false)
                {
                    registered = registered.not_ready();
                }
                registered
            })
            .collect();
        let mut registered = router_runtime::RoutingTarget::new(target.name.clone(), destinations);
        // The asynchronous settings the data plane needs to report an accepted submission:
        // where the inference response and a failure object are written, and how long a
        // destination may leave a request unstarted. Taken from the target the create carried,
        // so the paths a submission reports are the ones the router was configured with.
        if let Some(async_config) = target.async_inference_config.as_ref() {
            registered = registered.writing_to(
                async_config.output_config.s3_output_path.clone(),
                Some(async_config.output_config.s3_failure_path.clone()),
            );
            if let Some(seconds) = async_config
                .client_config
                .as_ref()
                .and_then(|client| client.max_time_in_backlog_seconds)
            {
                registered = registered.with_max_time_in_backlog_seconds(seconds);
            }
        }
        held.put_routing_target(&router.name, registered);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A router created at `created_at`, as `CreateInferenceRouter` writes one.
    fn router(created_at: SystemTime) -> InferenceRouter {
        InferenceRouter {
            name: "router".to_string(),
            arn: resource_arn("us-east-1", INFERENCE_ROUTER_KIND, "router"),
            routing_targets: Vec::new(),
            tags: Vec::new(),
            client_token: None,
            status: INFERENCE_ROUTER_STATUS_CREATING.to_string(),
            status_reason: None,
            creation_time: created_at,
            last_modified_time: created_at,
            in_service_at: created_at + INFERENCE_ROUTER_IN_SERVICE_AFTER,
        }
    }

    /// The transition is owed by the CLOCK: it is not materialised before it falls due, it is
    /// materialised at or after the due instant, and a second settle at any later instant
    /// changes nothing — so a reader never moves a router a caller would not already have
    /// seen moved.
    #[test]
    fn the_in_service_transition_is_materialised_only_once_it_is_due() {
        let created_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let before_due = [
            Duration::ZERO,
            Duration::from_millis(1),
            INFERENCE_ROUTER_IN_SERVICE_AFTER - Duration::from_millis(1),
        ];
        for early in before_due {
            let mut subject = router(created_at);
            let settled = subject.settle_status(created_at + early);
            assert!(
                !settled && subject.status == INFERENCE_ROUTER_STATUS_CREATING,
                "case {early:?} before the due instant: the router must still report \
                 {INFERENCE_ROUTER_STATUS_CREATING}, got {:?}",
                subject.status
            );
        }
        for late in [
            INFERENCE_ROUTER_IN_SERVICE_AFTER,
            INFERENCE_ROUTER_IN_SERVICE_AFTER + Duration::from_secs(60),
        ] {
            let mut subject = router(created_at);
            let settled = subject.settle_status(created_at + late);
            assert!(
                settled && subject.status == INFERENCE_ROUTER_STATUS_IN_SERVICE,
                "case {late:?} past the due instant: the router must report \
                 {INFERENCE_ROUTER_STATUS_IN_SERVICE}, got {:?}",
                subject.status
            );
            assert_eq!(
                subject.last_modified_time,
                created_at + INFERENCE_ROUTER_IN_SERVICE_AFTER,
                "case {late:?}: LastModifiedTime must be the instant the transition was due, \
                 not the instant it was observed"
            );
            assert!(
                !subject.settle_status(created_at + late + Duration::from_secs(1)),
                "case {late:?}: a second settle must report no transition"
            );
        }
    }

    /// The `RoutingStatus` each reading of a destination reports, as the modelled enum
    /// documents its members.
    #[test]
    fn a_destination_check_reports_the_modelled_routing_status() {
        let cases = [
            (DestinationCheck::Unchecked, ROUTING_STATUS_UNKNOWN),
            (DestinationCheck::Missing, ROUTING_STATUS_UNROUTABLE),
            (
                DestinationCheck::Resolved {
                    serving: true,
                    asynchronous: false,
                },
                ROUTING_STATUS_ROUTABLE,
            ),
            (
                DestinationCheck::Resolved {
                    serving: true,
                    asynchronous: true,
                },
                ROUTING_STATUS_ROUTABLE,
            ),
            (
                DestinationCheck::Resolved {
                    serving: false,
                    asynchronous: false,
                },
                ROUTING_STATUS_UNROUTABLE,
            ),
        ];
        for (check, expected) in cases {
            assert_eq!(
                check.routing_status(),
                expected,
                "case {check:?}: expected {expected}, got {:?}",
                check.routing_status()
            );
        }
    }
}
