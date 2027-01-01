// SPDX-License-Identifier: CC0-1.0

//! The ECS SERVICE an Express service is served by, and the ENTRY POINT that service publishes.
//!
//! # The service behind an Express service
//!
//! `CreateExpressGatewayService` "creates an Express service that simplifies deploying
//! containerized web applications on Amazon ECS with managed Amazon Web Services
//! infrastructure", and `Service$resourceManagementType` says what the result is:
//! "Identifies whether an ECS Service is an Express Service managed by ECS, or managed by the
//! customer." So an Express service IS an ECS service of its cluster — one Amazon ECS creates
//! and manages for the client ([`RESOURCE_MANAGEMENT_ECS`]) rather than one the client created
//! through `CreateService` — and every read of a service answers for it: `DescribeServices`
//! reports its deployments, `ListServices` lists it, the cluster counts it, and
//! Application Auto Scaling resolves `service/<cluster>/<service>` to it.
//!
//! The Express operations own it end to end: the create stands it up, an update rolls the
//! revision it runs onto it as a new deployment, and the delete drains it exactly as
//! `DeleteService` drains a service a client deleted ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::drain_service`]).
//!
//! The DEPLOYMENT STRATEGY it deploys under is [`DEPLOYMENT_STRATEGY_CANARY`]: an Express
//! service shifts a share of its traffic to the revision an update rolls out and the rest of
//! it after that share has baked, which is what `DeploymentStrategy`'s `CANARY` names — as
//! against the `ROLLING` a service created through `CreateService` takes by default
//! ([`deployment_configuration`]).
//!
//! # The entry point it publishes
//!
//! `ExpressGatewayServiceConfiguration$ingressPaths` is "the entry point into this service
//! revision", one `IngressPathSummary` per entry point, each carrying the `accessType` the
//! endpoint is reachable at and the `endpoint` itself. An Express service publishes ONE: the
//! address its managed load balancer answers at, which every revision of the service is reached
//! through, so the paths are held on the SERVICE and reported on each of its configurations.
//!
//! `AccessType` is the reading of the network the service stands in — "PUBLIC: The resource is
//! publicly accessible from the internet. PRIVATE: The resource is private and reachable only
//! from within the VPC" — so it is answered off the route the service's own subnets carry
//! internet-bound traffic over ([`express_ingress_access_type`]), in the Amazon EC2 inventory
//! that owns those subnets, rather than from anything the request stated about itself.

use super::*;

use ::service_com_amazonaws_ec2_amazonec2::ComAmazonawsEc2Amazonec2State;

/// The scheme the endpoint an Express service publishes is reached over: the service is a
/// containerized WEB application published behind a managed load balancer, and HTTPS is what
/// that load balancer terminates.
const EXPRESS_ENDPOINT_SCHEME: &str = "https://";

/// The domain the name an Express service is published under sits in, after the label of the
/// service itself and the `ecs.<region>` of the Region that serves it — the form a RECORDED
/// endpoint of an Express service carries.
const EXPRESS_ENDPOINT_DOMAIN: &str = "on.aws";

/// How many characters of the service's own name the published label begins with: the RECORDED
/// label of an Express service's endpoint carries the first two characters of the name, with the
/// per-service digest after them.
const EXPRESS_LABEL_NAME_WIDTH: usize = 2;

/// How many BYTES of that digest the label carries, spelled in hexadecimal — 16, which is the 32
/// hexadecimal digits a recorded label carries after the name.
const EXPRESS_LABEL_DIGEST_BYTES: usize = 16;

/// The URL an Express service of `service_name` is published at, in the Region `region`, for a
/// service whose first deployment is `deployment_id`.
///
/// `IngressPathSummary$endpoint` is "the endpoint for access to the service": the one address a
/// client is handed for the application behind the service. The HOST is a name of the service
/// itself — the label it is published under, the `ecs` of the service that publishes it and the
/// Region that serves it — and the label is the first [`EXPRESS_LABEL_NAME_WIDTH`] characters of
/// the service's name followed by a digest of [`EXPRESS_LABEL_DIGEST_BYTES`] bytes, which is the
/// form a RECORDED endpoint carries.
///
/// No request carries that digest, so it is derived from what identifies this service in the
/// account: its Region, its name and the deployment it was stood up with. So one account's
/// Express services never publish one name, every read of one service reports the one name, and
/// a service created again after its delete is published at a new one, as a service given new
/// infrastructure is.
pub fn express_service_endpoint(service_name: &str, deployment_id: &str, region: &str) -> String {
    let head: String = service_name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(EXPRESS_LABEL_NAME_WIDTH)
        .collect();
    let digest = <::sha2::Sha256 as ::sha2::Digest>::digest(
        format!("{region}/{service_name}/{deployment_id}").as_bytes(),
    );
    let digest = ::hex::encode(&digest[..EXPRESS_LABEL_DIGEST_BYTES]);
    format!("{EXPRESS_ENDPOINT_SCHEME}{head}-{digest}.ecs.{region}.{EXPRESS_ENDPOINT_DOMAIN}")
}

/// Whether the endpoint an Express service standing on `subnets` publishes is reachable from
/// outside its VPC, as `AccessType` names the two answers: `PUBLIC` for a service whose subnets
/// carry internet-bound traffic to an internet gateway, and `PRIVATE` — "private and reachable
/// only from within the VPC" — for one whose subnets do not.
///
/// Answered off the route table that APPLIES to each subnet ([`effective_route_table`], the
/// crate's one reading of that question) in the Amazon EC2 inventory that owns the subnets: a
/// default route to an internet gateway is what makes a subnet a public one, which is what lets
/// the load balancer in it be reached from the internet. A placement this emulator holds no
/// network facts about — no inventory, or subnets it does not hold — is reported as `PRIVATE`,
/// since nothing says such a service is reachable from outside the network it stands in.
pub fn express_ingress_access_type<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    network: Option<&ExpressGatewayServiceNetworkConfiguration>,
) -> String {
    let subnets = network
        .and_then(|network| network.subnets.clone())
        .unwrap_or_default();
    let public = ::service_com_amazonaws_ec2_amazonec2::state::service_state(engine)
        .is_some_and(|state| {
            let store = state.lock();
            subnets
                .iter()
                .any(|subnet| subnet_is_internet_facing(&store, subnet))
        });
    match public {
        // The two `AccessType` values, as the gateway surface of this service reports one
        // ([`ACCESS_TYPE_PUBLIC`], [`ACCESS_TYPE_PRIVATE`]): one enum, one pair of values.
        true => ACCESS_TYPE_PUBLIC.to_string(),
        false => ACCESS_TYPE_PRIVATE.to_string(),
    }
}

/// Whether `subnet_id` is a PUBLIC subnet: the table that applies to it carries internet-bound
/// traffic to an internet gateway.
///
/// "A subnet that has a route to an internet gateway" is what the Amazon VPC User Guide calls a
/// public subnet, and a route in the `blackhole` state carries nothing — `Route$state` is
/// `blackhole` while "the specified gateway isn't attached to the VPC" — so such a route makes
/// no subnet public.
fn subnet_is_internet_facing(store: &ComAmazonawsEc2Amazonec2State, subnet_id: &str) -> bool {
    let Some(vpc_id) = store
        .subnets
        .get(subnet_id)
        .and_then(|subnet| subnet.vpc_id.clone())
    else {
        return false;
    };
    let Some(table) = effective_route_table(store, subnet_id, &vpc_id) else {
        return false;
    };
    table
        .routes
        .iter()
        .flatten()
        .filter(|route| {
            route.destination_cidr_block.as_deref() == Some(DEFAULT_IPV4_DESTINATION)
                && route.state.as_deref()
                    != Some(::service_com_amazonaws_ec2_amazonec2::state::ROUTE_STATE_BLACKHOLE)
        })
        .any(|route| {
            route
                .gateway_id
                .as_deref()
                .is_some_and(|gateway_id| gateway_id.starts_with(INTERNET_GATEWAY_ID_PREFIX))
        })
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// Stand up the ECS service that serves the Express service `record`, and place the tasks
    /// its scaling target asks it to run.
    ///
    /// The service is `record`'s own — one name in one cluster names one service, so it carries
    /// the ARN, the cluster, the tags and the deployment the Express record carries — and it
    /// runs the task definition of the configuration that create rolled out, on the Fargate
    /// capacity an Express service's tasks run on, in the network the configuration states.
    ///
    /// A service of the same name that an earlier Express service left `INACTIVE` is REPLACED by
    /// it, exactly as a `CreateService` taking a name back from an inactive service replaces it.
    pub fn provision_express_backing_service(
        &mut self,
        region: &str,
        record: &ExpressGatewayServiceRecord,
        now: SystemTime,
    ) {
        let Some(configuration) = record.target_configuration().cloned() else {
            return;
        };
        let key = (record.cluster_name.clone(), record.name.clone());
        let definition = self.express_revision_key(region, &configuration);
        let created_at = record.created_at;
        let service = ServiceRecord {
            arn: record.arn.clone(),
            name: record.name.clone(),
            cluster_name: record.cluster_name.clone(),
            cluster_arn: record.cluster_arn.clone(),
            status: SERVICE_ACTIVE.to_string(),
            desired_count: express_task_count(configuration.scaling_target.as_ref()),
            // The scheduler has not taken that count on yet: this call is what gives it the
            // work, exactly as `CreateService` does (see `ServiceRecord::scheduled_count`), and
            // a service that wants no task owes it nothing.
            scheduled_count: 0,
            scheduler_due_at: (express_task_count(configuration.scaling_target.as_ref()) != 0)
                .then_some(now),
            task_definition_arn: configuration.task_definition_arn.clone(),
            task_definition: definition.clone(),
            // "The task definition must also have FARGATE compatibility": an Express service's
            // tasks run on the Fargate capacity Amazon ECS manages for it.
            launch_type: Some(LAUNCH_TYPE_FARGATE.to_string()),
            launch_type_before_strategy: None,
            capacity_provider_strategy: Vec::new(),
            platform_version: None,
            // The role Amazon ECS manages this service's infrastructure under is the Express
            // service's own infrastructure role: "the infrastructure role that grants Amazon ECS
            // permission to create and manage Amazon Web Services resources on your behalf for
            // the Express service".
            role_arn: Some(record.infrastructure_role_arn.clone()),
            // The managed load balancer an Express service is published behind is not a
            // `loadBalancers` entry a client bound to it, and the service registers in no
            // Cloud Map namespace of its own.
            load_balancers: Vec::new(),
            service_registries: Vec::new(),
            deployment_configuration: express_deployment_configuration(),
            deployment_controller: DeploymentController {
                r#type: DEPLOYMENT_CONTROLLER_ECS.to_string(),
            },
            placement_constraints: Vec::new(),
            placement_strategy: Vec::new(),
            network_configuration: express_network_configuration(
                configuration.network_configuration.as_ref(),
            ),
            service_connect_configuration: None,
            service_connect_resources: Vec::new(),
            volume_configurations: Vec::new(),
            vpc_lattice_configurations: Vec::new(),
            gateway_connectors: Vec::new(),
            monitoring: None,
            health_check_grace_period_seconds: Some(DEFAULT_HEALTH_CHECK_GRACE_PERIOD_SECONDS),
            scheduling_strategy: SCHEDULING_REPLICA.to_string(),
            propagate_tags: PROPAGATE_TAGS_NONE.to_string(),
            enable_ecs_managed_tags: false,
            enable_execute_command: false,
            // Amazon ECS creates this service itself, naming no value for the member and no
            // task placement for it to be read against, so it takes the create default
            // ([`created_az_rebalancing`]).
            availability_zone_rebalancing: AZ_REBALANCING_ENABLED.to_string(),
            // "an Express Service managed by ECS": this service is Amazon ECS's own.
            resource_management_type: RESOURCE_MANAGEMENT_ECS.to_string(),
            tags: record.tags.clone(),
            created_by: caller_identity_arn(),
            events: Vec::new(),
            client_token: None,
            created_at,
            deployment_id: record.current_deployment.clone(),
            deployment_created_at: created_at,
            deployment_updated_at: created_at,
            service_revision_arn: configuration
                .service_revision_arn
                .clone()
                .unwrap_or_default(),
            deployment_steady_due_at: Some(now + TRANSITION_SPAN),
            drain_due_at: None,
            deployment_rollout_failure: None,
            deployment_rollback_due_at: None,
            retirement_due_at: None,
            unplaceable_launches: UnplaceableLaunches::default(),
            deployment_rollout_completed: false,
            reached_steady_state: false,
            deployment_alarm_watch: None,
            deployment_stable_due_at: Some(now + TRANSITION_SPAN),
            version: 0,
            superseded_deployments: Vec::new(),
            held_task_set: false,
            traffic_shift: None,
            production_target_groups: ::std::collections::BTreeMap::new(),
        };
        self.services.insert(key.clone(), service);
        self.place_express_tasks(&key, region, definition, now);
        // The rollout this create started is a SERVICE DEPLOYMENT of the service's own
        // history, recorded exactly as `CreateService` records the one it starts.
        self.start_service_deployment(&key, region, created_at, now);
    }

    /// Roll the configuration `configuration` out on the ECS service serving the Express
    /// service `key` names, as the deployment `deployment_id`.
    ///
    /// `UpdateExpressGatewayService` "creates a new service revision with updated
    /// configuration", and the rollout of that revision is a new `Deployment` of the service
    /// the revision runs on: the deployment it replaces stays with the service while the tasks
    /// it placed are still being replaced ([`ServiceRecord::supersede_deployment`]), and the
    /// new one is recorded in the service's deployment history like any other rollout.
    pub fn roll_express_backing_service(
        &mut self,
        region: &str,
        key: &(String, String),
        configuration: &ExpressGatewayServiceConfiguration,
        deployment_id: &str,
        updated_at: DateTime,
        now: SystemTime,
    ) {
        let definition = self.express_revision_key(region, configuration);
        let Some(service) = self.services.get_mut(key) else {
            return;
        };
        service.supersede_deployment();
        service.task_definition_arn = configuration.task_definition_arn.clone();
        service.task_definition = definition.clone();
        if let Some(network) =
            express_network_configuration(configuration.network_configuration.as_ref())
        {
            service.network_configuration = Some(network);
        }
        service.wants_task_count(
            express_task_count(configuration.scaling_target.as_ref()),
            now,
        );
        service.deployment_id = deployment_id.to_string();
        service.deployment_created_at = updated_at;
        service.deployment_updated_at = updated_at;
        service.deployment_rollout_completed = false;
        service.deployment_steady_due_at = Some(now + TRANSITION_SPAN);
        service.deployment_stable_due_at = Some(now + TRANSITION_SPAN);
        service.scheduler_due_at = Some(now);
        if let Some(arn) = configuration.service_revision_arn.clone() {
            service.service_revision_arn = arn;
        }
        self.place_express_tasks(key, region, definition, now);
        self.start_service_deployment(key, region, updated_at, now);
    }

    /// The `(region, family, revision)` key the store holds the revision `configuration` runs
    /// under, so the scheduler can read that revision back when it places a task — and `None`
    /// for a configuration naming a revision this Region no longer holds.
    fn express_revision_key(
        &self,
        region: &str,
        configuration: &ExpressGatewayServiceConfiguration,
    ) -> Option<(String, String, i32)> {
        let reference = configuration.task_definition_arn.as_deref()?;
        let (family, revision) = parse_task_definition_reference(reference)?;
        let record = self.usable_revision(region, &family, revision).ok()?;
        Some((region.to_string(), record.family.clone(), record.revision))
    }

    /// Place the tasks the Express service `key` names now wants, for the revision
    /// `definition` names.
    ///
    /// The placement is the scheduler's, made exactly as it is for a service a client created
    /// ([`Self::scale_service`]); a placement this emulator has no room for places nothing and
    /// leaves the service wanting the count it was given, which is what the scheduler's own
    /// shortfall reporting is for.
    fn place_express_tasks(
        &mut self,
        key: &(String, String),
        region: &str,
        definition: Option<(String, String, i32)>,
        now: SystemTime,
    ) {
        let Some(revision) = definition.and_then(|key| self.task_definitions.get(&key).cloned())
        else {
            return;
        };
        let _ = self.scale_service(key, &revision, region, now);
    }
}

/// The task count an Express service runs for the scaling target `scaling_target`.
///
/// `ExpressGatewayScalingTarget$minTaskCount` is "the minimum number of tasks to run in the
/// Express service", so that is the count the service is stood up at and the count its
/// scalable target's floor holds it to; auto scaling takes it up from there. A target that
/// states no minimum states no count for the service to run beyond the ONE a published web
/// application needs to answer at all.
///
/// Held to what this emulator can run ([`MAX_EXPRESS_TASK_COUNT`]): a request asking for more
/// is refused before anything is stored ([`express_scaling_target_ceiling_violation`]), so the
/// count that reaches a stored service is always one the store has room for.
pub fn express_task_count(scaling_target: Option<&ExpressGatewayScalingTarget>) -> i32 {
    scaling_target
        .and_then(|target| target.min_task_count)
        .unwrap_or(DEFAULT_EXPRESS_MIN_TASK_COUNT)
        .clamp(0, MAX_EXPRESS_TASK_COUNT)
}

/// The upper bound of the capacity window an Express service's scalable target is registered
/// with: `ExpressGatewayScalingTarget$maxTaskCount`, "the maximum number of tasks to run in
/// the Express service" — and, for a target that states none, the count the service runs, since
/// nothing has asked for room above it. Held to the same ceiling the minimum is.
pub fn express_max_task_count(scaling_target: Option<&ExpressGatewayScalingTarget>) -> i32 {
    let minimum = express_task_count(scaling_target);
    scaling_target
        .and_then(|target| target.max_task_count)
        .unwrap_or(minimum)
        .clamp(minimum, MAX_EXPRESS_TASK_COUNT)
}

/// How many tasks ONE Express service may be asked to run, in either bound of its scaling
/// target.
///
/// THE EMULATOR'S OWN bound, not an AWS quota: the tasks the count asks the scheduler to place
/// are held in this process, so a service asking for more than this store holds at all
/// ([`MAX_TASKS`]) is asking for work no pass could make.
pub const MAX_EXPRESS_TASK_COUNT: i32 = MAX_TASKS as i32;

/// The refusal for a scaling target asking for more tasks than this emulator can run, or `None`
/// for one within that bound.
///
/// Answered BEFORE anything is stored, so a request past the ceiling creates no service and
/// places nothing — the same reading every other writer of this store's task map is held to
/// ([`MAX_TASKS`]), worded as this service's own bound rather than as an AWS quota.
pub fn express_scaling_target_ceiling_violation(
    scaling_target: Option<&ExpressGatewayScalingTarget>,
) -> Option<String> {
    let stated = [
        scaling_target.and_then(|target| target.min_task_count),
        scaling_target.and_then(|target| target.max_task_count),
    ];
    stated
        .into_iter()
        .flatten()
        .any(|count| count > MAX_EXPRESS_TASK_COUNT)
        .then(|| {
            format!(
                "this emulator runs at most {MAX_EXPRESS_TASK_COUNT} tasks per Express service; \
                 ask for no more than that"
            )
        })
}

/// The tasks an Express service runs when its scaling target states no minimum: one, because a
/// service published at an endpoint has to run something to answer there.
pub const DEFAULT_EXPRESS_MIN_TASK_COUNT: i32 = 1;

/// The deployment configuration the ECS service behind an Express service deploys under: the
/// `CANARY` strategy, with the defaults every other member of the configuration takes
/// ([`deployment_configuration`]).
fn express_deployment_configuration() -> DeploymentConfiguration {
    deployment_configuration(
        Some(DeploymentConfiguration {
            strategy: Some(DEPLOYMENT_STRATEGY_CANARY.to_string()),
            ..DeploymentConfiguration::default()
        }),
        false,
        true,
    )
}

/// The `networkConfiguration` the ECS service behind an Express service runs with: the subnets
/// and security groups the Express configuration states, in the `awsvpc` configuration a
/// Fargate task's own interface is described by — "Fargate ... only supports the `awsvpc`
/// network mode" — with the members Amazon ECS fills in filled in
/// ([`defaulted_network_configuration`]).
///
/// A configuration that states no network states nothing to configure, and the service is
/// reported with none rather than with an invented placement.
fn express_network_configuration(
    network: Option<&ExpressGatewayServiceNetworkConfiguration>,
) -> Option<NetworkConfiguration> {
    let network = network?;
    let subnets = network.subnets.clone().unwrap_or_default();
    if subnets.is_empty() {
        return None;
    }
    defaulted_network_configuration(Some(&NetworkConfiguration {
        awsvpc_configuration: Some(AwsVpcConfiguration {
            subnets,
            security_groups: network.security_groups.clone(),
            assign_public_ip: None,
        }),
    }))
}
