// SPDX-License-Identifier: CC0-1.0

//! This front door's DATA leg: the calls that act on the CONTENTS of one workflow run — the
//! sessions a run holds and the acts those sessions drive — which CloudTrail records as
//! events of the `Data` category rather than as management events.
//!
//! CloudTrail classes the calls of an account in two, and the two reach different readers.
//! ADMINISTERING the account's resources — creating, reading, changing, removing and
//! ENUMERATING workflow definitions, workflow runs, the sessions of a run and the acts of a
//! session — is management work, recorded in event history where `LookupEvents` reports it
//! ([`super::management_events`]). A call that writes into the contents of one workflow run
//! instead — opening a session inside it, creating an act in that session, advancing one or
//! recording its outcome — is a DATA event:
//!
//! * it is NOT event history ("data events are not logged by default when you create a
//!   trail", and a lookup serves management and Insights events), so no such call appears in
//!   a lookup at all — which is what keeps a client's per-session and per-act traffic out of
//!   the account's event history however much of it the client makes;
//! * it is NOT published onto the default event bus, which carries management events; and
//! * it is delivered to a trail's BUCKET only while one of that trail's event selectors
//!   admits it — which such a selector states by naming the `Data` category and the TYPE of a
//!   resource the call acted on ([`WORKFLOW_RUN_RESOURCE_TYPE`],
//!   [`WORKFLOW_DEFINITION_RESOURCE_TYPE`]), and may narrow further by that resource's ARN.
//!
//! Which class a call falls in is stated once, where this service's routing table is built
//! ([`super::management_events::audited_table`]): the record itself is built from the typed
//! call by the shared recorder either way ([`service_common::audited_operation`]), so a data
//! event reports the same parameters, identity and outcome a management event of this service
//! would.
//!
//! This module is the two things that are THIS service's: which of its operations are data
//! events and which resources each one acts on ([`DATA_EVENT_OPERATIONS`],
//! [`data_event_resources`]), and the delivery of one such record into the account's trails
//! ([`WorkflowRunDataEvents`]).

use std::sync::Arc;
use std::time::SystemTime;

use service_common::data_events::DataEventDelivery;
use service_common::management_events::{recorded_member_name, AuditedResource, ServedApiCall};
use service_common::trail_log_files::DeliveredLogFile;

/// The type a workflow RUN is named by in a delivered record's `resources` and in an advanced
/// event selector's `resources.type` field.
///
/// A session and the acts it drives are the contents of one workflow run — the model nests
/// both under it, `PUT /workflow-definitions/{workflowDefinitionName}/workflow-runs/
/// {workflowRunId}/sessions…` (`smithy_query(query="digest")`) — so the run is the resource
/// whose contents such a call reaches into, and it is therefore the resource a trail selects
/// these data events by. The spelling is CloudTrail's own `AWS::<service>::<resource>` form
/// over this model's service namespace (`smithy_query(query="service_info")` reports
/// `awsService.arnNamespace: nova-act`) and the resource the request's path addresses.
pub const WORKFLOW_RUN_RESOURCE_TYPE: &str = "AWS::NovaAct::WorkflowRun";

/// The type the workflow DEFINITION that run belongs to is named by in the same record.
///
/// The record names both, for the reason a record names a resource at all: a trail's selector
/// narrows the data events it logs by `resources.ARN`, and the definition is the other
/// resource of this model that carries a published ARN (`WorkflowDefinitionArn`,
/// `WorkflowRunArn` — the only two this model declares), so a trail configured to capture the
/// session and act activity of one workflow — by its definition — selects these records by
/// that ARN. Every session and act of the account lives under one definition, which is also
/// the resource this service's IAM actions are scoped to
/// ([`crate::service::authorization`]).
pub const WORKFLOW_DEFINITION_RESOURCE_TYPE: &str = "AWS::NovaAct::WorkflowDefinition";

/// The modelled member a request names the workflow definition its run belongs to in: the
/// `@httpLabel` every operation below carries
/// (`smithy_query(query="operation",operation="CreateSession")`).
const DEFINITION_NAME_MEMBER: &str = "workflowDefinitionName";

/// The modelled member a request names the workflow RUN it acts on in, the `@httpLabel`
/// beside [`DEFINITION_NAME_MEMBER`].
const RUN_ID_MEMBER: &str = "workflowRunId";

/// The operations of this service CloudTrail records as DATA events: the calls that write
/// into the contents of one workflow run.
///
/// `CreateSession` opens a session "within a workflow run to manage conversation state and
/// acts"; `CreateAct` creates "a new AI task (act) within a session"; `InvokeActStep`
/// "executes the next step of an act"; and `UpdateAct` records that act's status or error
/// (`smithy_query(query="digest")`). Each one reaches into what one run holds rather than
/// administering the account's resources.
///
/// Every other operation of this service is a management event: the lifecycle of a workflow
/// definition and of a workflow run administers the account's resources, and `ListSessions`,
/// `ListActs` and `ListModels` report what the account holds rather than acting on a run's
/// contents.
///
/// Public, so this crate's own tests read the catalog the routing table is built from rather
/// than a second copy of it.
pub const DATA_EVENT_OPERATIONS: &[&str] =
    &["CreateSession", "CreateAct", "InvokeActStep", "UpdateAct"];

/// Whether CloudTrail records the calls of `operation` as DATA events.
#[must_use]
pub fn is_data_event(operation: &str) -> bool {
    DATA_EVENT_OPERATIONS.contains(&operation)
}

/// The resources a call of `operation` acted on, read off the parameters its record carries —
/// the workflow run whose contents the call reached into and the workflow definition that run
/// belongs to, each by its ARN.
///
/// A record names the resource a data event acted on because that is what a trail's selector
/// SELECTS the event by: `resources.type` names the class of data events a trail logs and
/// `resources.ARN` narrows it to one resource, so a record naming none is admitted by no such
/// selector. A MANAGEMENT call of this service names none (see [`super::management_events`]),
/// so this answers a resource only for the operations above.
///
/// The resource is the one the REQUEST ADDRESSED, whether or not the call was served: a refused
/// call is a data event of that same resource — it is how a reader of a trail tells an attempt
/// that was refused from one nobody made — so a definition or a run this service does not hold
/// is named too, in `region`, the Region the call was served in. A run this service DOES hold
/// is named by the ARN it was stored under, which is the ARN every read of that run reports,
/// so a record and a read cannot name one run two ways.
///
/// A request whose path members carry no text at all names no resource: nothing addressed a
/// run, so there is nothing for a selector to admit the record by.
#[must_use]
pub fn data_event_resources<Eng: Send + Sync + 'static>(
    engine: &Eng,
    operation: &str,
    request_parameters: &serde_json::Value,
    region: &str,
) -> Vec<AuditedResource> {
    if !is_data_event(operation) {
        return Vec::new();
    }
    let (Some(definition_name), Some(run_id)) = (
        member_text(request_parameters, DEFINITION_NAME_MEMBER),
        member_text(request_parameters, RUN_ID_MEMBER),
    ) else {
        return Vec::new();
    };
    // The ARNs the addressed resources carry where this service holds them, and the ARNs this
    // endpoint mints for them otherwise. The guard is released before the record is built, and
    // an engine carrying no store of this service leaves both readings to the request.
    let (run_arn, definition_arn) = crate::state::service_state(engine)
        .and_then(|store| {
            let state = store.lock();
            let definition = state.definition(&definition_name).ok()?;
            let run = definition.run(&run_id).ok()?;
            Some((run.arn.clone(), definition.arn.clone()))
        })
        .unwrap_or_else(|| {
            (
                crate::state::workflow_run_arn(region, &definition_name, &run_id),
                crate::state::workflow_definition_arn(region, &definition_name),
            )
        });
    vec![
        AuditedResource::new(WORKFLOW_RUN_RESOURCE_TYPE, run_arn),
        AuditedResource::new(WORKFLOW_DEFINITION_RESOURCE_TYPE, definition_arn),
    ]
}

/// The text a record's `request_parameters` carries at the modelled member `member`, as the
/// request wrote it.
fn member_text(request_parameters: &serde_json::Value, member: &str) -> Option<String> {
    request_parameters
        .get(recorded_member_name(member))
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}

/// What this service contributes to the delivery of one of its data events: the log files the
/// account's trails deliver it as.
///
/// Holds the shared engine — the trail projection the delivery is decided by lives in the log
/// that engine carries, the one CloudTrail recomputes whenever a trail of the account is
/// created, reconfigured, started or stopped — so it is generic over the engine type exactly
/// as the service is.
pub struct WorkflowRunDataEvents<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> WorkflowRunDataEvents<Eng> {
    /// Build the deliverer from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: Send + Sync + 'static> DataEventDelivery for WorkflowRunDataEvents<Eng> {
    fn delivered(
        &self,
        call: ServedApiCall,
        served_at: SystemTime,
        answered_as: &str,
    ) -> Vec<DeliveredLogFile> {
        // Decided against the trails of the account that are logging AS THIS CALL IS SERVED,
        // read from CloudTrail's own registry through the one shared seam
        // ([`service_common::delivering_trails`]) — so a trail whose selectors were replaced a
        // moment ago decides this call by its new set.
        ::service_common::delivering_trails::data_event_log_files(
            &*self.engine,
            call,
            served_at,
            answered_as,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use service_common::data_events::{DataEventFieldSelector, DataEventSelector};
    use service_common::management_events::{
        DeliveringTrail, ManagementEventClass, PRINCIPAL_TYPE_IAM_USER,
    };

    /// The Region every run below is created in.
    const REGION: &str = "us-east-1";

    /// The workflow definition every run below belongs to.
    const DEFINITION: &str = "shopper";

    /// The definition and the run under it every row addresses, seeded into the store the way
    /// `CreateWorkflowDefinition` and `CreateWorkflowRun` leave it — each carrying the ARN its
    /// create stored, which is what a record names the run by.
    fn seeded_engine() -> (::engine::InMemoryEngine, String) {
        let engine = ::engine::InMemoryEngine::new();
        let store = crate::state::service_state(&engine).expect("the engine holds this state");
        let mut state = store.lock();
        let insertion_seq = state.next_insertion_seq();
        state.workflow_definitions.insert(
            DEFINITION.to_string(),
            crate::state::WorkflowDefinition {
                name: DEFINITION.to_string(),
                arn: crate::state::workflow_definition_arn(REGION, DEFINITION),
                created_at: SystemTime::UNIX_EPOCH,
                description: None,
                export_config: None,
                status: crate::state::WorkflowDefinitionStatus::Active,
                deletion_due_at: None,
                runs: ::std::collections::BTreeMap::new(),
                insertion_seq,
            },
        );
        let run_id = state.mint_uuid();
        let insertion_seq = state.next_insertion_seq();
        let run = crate::state::WorkflowRun {
            run_id: run_id.clone(),
            definition_name: DEFINITION.to_string(),
            arn: crate::state::workflow_run_arn(REGION, DEFINITION, &run_id),
            status: crate::state::WorkflowRunStatus::Running,
            deletion_due_at: None,
            started_at: SystemTime::UNIX_EPOCH,
            ended_at: None,
            model_id: "nova-act-v1".to_string(),
            log_group_name: None,
            client_info: crate::ops::types::ClientInfo::default(),
            create_fingerprint: String::new(),
            trace_location: None,
            sessions: ::std::collections::BTreeMap::new(),
            insertion_seq,
        };
        state
            .insert_run(DEFINITION, run)
            .expect("the definition the run is stored under is held");
        drop(state);
        (engine, run_id)
    }

    /// The resources as the `<type> <arn>` pairs they name — the SET of them, which is what
    /// the rule is about.
    fn named(resources: &[AuditedResource]) -> Vec<String> {
        resources
            .iter()
            .map(|resource| format!("{} {}", resource.resource_type, resource.resource_name))
            .collect()
    }

    /// RULE: a data event's record names the workflow run the call acted on and the definition
    /// that run belongs to, each by its ARN and under its own data-event resource type — the
    /// run's stored ARN where this service holds the run, and the ARN this endpoint mints for
    /// the resource the request ADDRESSED where it does not, so a refused call is still a data
    /// event of the resource it was refused on; a management call of this service names no
    /// resource, and neither does a request that addresses no run at all.
    ///
    /// The rows differ along which data-plane operation served the call (each one of them,
    /// from the session create down to the step invocation), along the class of the call, along
    /// whether this service holds what the request addressed (an unknown definition, an unknown
    /// run), and along every way a request can carry no run at all (an absent member, an empty
    /// one, one of another type).
    #[test]
    fn a_data_events_record_names_the_workflow_run_the_call_acted_on() {
        let (engine, run_id) = seeded_engine();
        let run_arn = crate::state::workflow_run_arn(REGION, DEFINITION, &run_id);
        let run = vec![
            AuditedResource::new(WORKFLOW_RUN_RESOURCE_TYPE, &run_arn),
            AuditedResource::new(
                WORKFLOW_DEFINITION_RESOURCE_TYPE,
                crate::state::workflow_definition_arn(REGION, DEFINITION),
            ),
        ];
        // The resources a call addressing a definition or a run nothing holds names: this
        // endpoint's ARNs for what the request addressed, in the Region it was served in.
        let addressed_but_unheld = |definition: &str, run: &str| {
            vec![
                AuditedResource::new(
                    WORKFLOW_RUN_RESOURCE_TYPE,
                    crate::state::workflow_run_arn(REGION, definition, run),
                ),
                AuditedResource::new(
                    WORKFLOW_DEFINITION_RESOURCE_TYPE,
                    crate::state::workflow_definition_arn(REGION, definition),
                ),
            ]
        };
        let absent_run = "00000000-0000-4000-8000-000000000000";
        let addressed = serde_json::json!({
            "workflowDefinitionName": DEFINITION,
            "workflowRunId": run_id,
        });

        let rows: Vec<(&str, &str, serde_json::Value, Vec<AuditedResource>)> = vec![
            (
                "a session opened in the run",
                "CreateSession",
                addressed.clone(),
                run.clone(),
            ),
            (
                "an act created in a session of the run",
                "CreateAct",
                serde_json::json!({
                    "workflowDefinitionName": DEFINITION,
                    "workflowRunId": run_id,
                    "sessionId": "0f7a0d0e-0000-4000-8000-000000000001",
                }),
                run.clone(),
            ),
            (
                "a step of that act",
                "InvokeActStep",
                serde_json::json!({
                    "workflowDefinitionName": DEFINITION,
                    "workflowRunId": run_id,
                    "sessionId": "0f7a0d0e-0000-4000-8000-000000000001",
                    "actId": "0f7a0d0e-0000-4000-8000-000000000002",
                }),
                run.clone(),
            ),
            (
                "the outcome recorded on that act",
                "UpdateAct",
                serde_json::json!({
                    "workflowDefinitionName": DEFINITION,
                    "workflowRunId": run_id,
                    "sessionId": "0f7a0d0e-0000-4000-8000-000000000001",
                    "actId": "0f7a0d0e-0000-4000-8000-000000000002",
                    "status": "COMPLETED",
                }),
                run.clone(),
            ),
            (
                "a control-plane read of the same run",
                "GetWorkflowRun",
                addressed.clone(),
                Vec::new(),
            ),
            (
                "a control-plane enumeration of the run's sessions",
                "ListSessions",
                addressed.clone(),
                Vec::new(),
            ),
            (
                "a control-plane create of the run itself",
                "CreateWorkflowRun",
                serde_json::json!({"workflowDefinitionName": DEFINITION}),
                Vec::new(),
            ),
            (
                "a definition this service does not hold",
                "CreateSession",
                serde_json::json!({
                    "workflowDefinitionName": "absent",
                    "workflowRunId": run_id,
                }),
                addressed_but_unheld("absent", &run_id),
            ),
            (
                "a run this definition does not hold",
                "CreateSession",
                serde_json::json!({
                    "workflowDefinitionName": DEFINITION,
                    "workflowRunId": absent_run,
                }),
                addressed_but_unheld(DEFINITION, absent_run),
            ),
            (
                "a call carrying no run at all",
                "CreateSession",
                serde_json::json!({"workflowDefinitionName": DEFINITION}),
                Vec::new(),
            ),
            (
                "a member carrying no text",
                "CreateSession",
                serde_json::json!({"workflowDefinitionName": "", "workflowRunId": run_id}),
                Vec::new(),
            ),
            (
                "a member carrying a value of another type",
                "CreateSession",
                serde_json::json!({"workflowDefinitionName": 7, "workflowRunId": run_id}),
                Vec::new(),
            ),
        ];
        for (case, operation, request_parameters, expected) in rows {
            let actual = data_event_resources(&engine, operation, &request_parameters, REGION);
            assert_eq!(
                named(&actual),
                named(&expected),
                "case {case:?}: expected the record to name {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the operations recorded as data events are exactly the catalog, and every other
    /// operation of this service is a management event.
    ///
    /// Both halves are stated here as literals rather than read off the catalog, so the
    /// catalog cannot move without this failing: the four data-plane operations by name, and
    /// every other operation of the service.
    #[test]
    fn only_the_cataloged_operations_are_data_events() {
        for operation in [
            "CreateSession",
            "CreateAct",
            "InvokeActStep",
            "UpdateAct",
        ] {
            assert!(
                is_data_event(operation),
                "case {operation:?}: a call on the contents of one workflow run is a data event"
            );
        }
        for operation in [
            "CreateWorkflowDefinition",
            "GetWorkflowDefinition",
            "ListWorkflowDefinitions",
            "DeleteWorkflowDefinition",
            "CreateWorkflowRun",
            "GetWorkflowRun",
            "ListWorkflowRuns",
            "UpdateWorkflowRun",
            "DeleteWorkflowRun",
            "ListSessions",
            "ListActs",
            "ListModels",
            "NoSuchOperation",
            "",
        ] {
            assert!(
                !is_data_event(operation),
                "case {operation:?}: a call that administers or enumerates the account's \
                 resources is no data event"
            );
        }
    }

    /// One trail of the account, logging the data events of `resource_type` into `bucket`.
    fn trail(bucket: &str, resource_type: &str) -> DeliveringTrail {
        DeliveringTrail {
            trail_arn: ::emulator_server::emulator_arn(
                "cloudtrail",
                REGION,
                &format!("trail/{bucket}"),
            ),
            home_region: REGION.to_string(),
            s3_bucket_name: bucket.to_string(),
            s3_key_prefix: None,
            multi_region: false,
            global_service_events: false,
            management_events: false,
            event_class: ManagementEventClass::All,
            management_event_selectors: Vec::new(),
            data_event_selectors: vec![DataEventSelector {
                field_selectors: vec![
                    DataEventFieldSelector {
                        field: ::service_common::data_events::EVENT_CATEGORY_FIELD.to_string(),
                        equals: vec![
                            ::service_common::management_events::EVENT_CATEGORY_DATA.to_string(),
                        ],
                        ..DataEventFieldSelector::default()
                    },
                    DataEventFieldSelector {
                        field: ::service_common::data_events::RESOURCES_TYPE_FIELD.to_string(),
                        equals: vec![resource_type.to_string()],
                        ..DataEventFieldSelector::default()
                    },
                ],
            }],
        }
    }

    /// The record of one served data-plane call, naming the run `resources` reports.
    fn served(operation: &str, resources: Vec<AuditedResource>) -> ServedApiCall {
        ServedApiCall {
            event_name: operation.to_string(),
            event_source: super::super::management_events::EVENT_SOURCE.to_string(),
            aws_region: REGION.to_string(),
            read_only: false,
            access_key_id: None,
            user_name: None,
            principal_type: PRINCIPAL_TYPE_IAM_USER.to_string(),
            principal_id: None,
            identity_provider: None,
            invoked_by: None,
            session: None,
            account_id: ::engine::emulator_account_id().to_string(),
            user_agent: None,
            transport: None,
            resources,
            request_parameters: serde_json::json!({}),
            response_elements: None,
            additional_event_data: None,
            error_code: None,
            error_message: None,
        }
    }

    /// RULE: a data event of this service is delivered to the bucket of each trail of the
    /// account whose selectors admit it — by either resource type this service publishes its
    /// data events under — and to no other trail.
    ///
    /// The rows differ along which resource type the trail selects and along whether the
    /// record names a resource at all.
    #[test]
    fn a_data_event_reaches_the_trails_whose_selectors_admit_it() {
        let (engine, run_id) = seeded_engine();
        let resources = data_event_resources(
            &engine,
            "CreateSession",
            &serde_json::json!({
                "workflowDefinitionName": DEFINITION,
                "workflowRunId": run_id,
            }),
            REGION,
        );
        let log = ::service_common::on_behalf_of_calls::management_event_log(&engine)
            .expect("the engine carries the account's log");
        log.lock().trails_delivering(
            1,
            vec![
                trail("by-run-activity", WORKFLOW_RUN_RESOURCE_TYPE),
                trail("by-definition-activity", WORKFLOW_DEFINITION_RESOURCE_TYPE),
                trail("other-activity", "AWS::S3::Object"),
            ],
        );
        let delivery = WorkflowRunDataEvents::new(Arc::new(engine));

        let rows: Vec<(&str, Vec<AuditedResource>, Vec<&str>)> = vec![
            (
                "a session create naming the run it opened a session in",
                resources,
                vec!["by-run-activity", "by-definition-activity"],
            ),
            (
                "a call that addressed no run at all, so the record names no resource",
                Vec::new(),
                Vec::new(),
            ),
        ];
        for (case, resources, expected) in rows {
            let files = delivery.delivered(
                served("CreateSession", resources),
                SystemTime::UNIX_EPOCH,
                "6b1d0a0c-0000-4000-8000-000000000000",
            );
            let buckets: Vec<&str> = files.iter().map(|file| file.bucket.as_str()).collect();
            assert_eq!(
                buckets, expected,
                "case {case:?}: expected the record delivered to {expected:?}, got {buckets:?}"
            );
        }
    }
}
