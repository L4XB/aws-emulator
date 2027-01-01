Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__nova-act.workflow-management-calls-land-in-event-history
Issue-Key: cloudtrail__nova-act.workflow-management-calls-land-in-event-history|run#54|AssertionError|assert data_rid not in records, (
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.novaact#AmazonNovaAgentsDataPlane
Issue-Commit: 14b99ed21c875a714452f034cf9e239fba030140

# cloudtrail__nova-act: the CreateSession data event is recorded in event history as a Management event

> _Note: this issue was identified against the code base at commit `14b99ed21c875a714452f034cf9e239fba030140`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSession

## Description
ONE net-new root cause (Cause 1 of 1), grounded in the single failing check below. The replay report marked this check neither ALREADY FILED nor OWNED (the sibling check cloudtrail__nova-act.trail-records-act-data-events-and-update-after-terminal-rejected IS owned by 20261229T122240Z-cloudtrail-signer-puteventselectors-refuses-the-valid-data-event.md, which carries that other key only — it does not cover this one).

Cause 1 of 1: a Nova Act DATA-plane call is classed as a management event and delivered into event history.

AWS: CloudTrail classes an account's API calls in two, and the two reach different readers. A management (control-plane) event is recorded in event history, where LookupEvents reports it whether or not a trail exists (Smithy: com.amazonaws.cloudtrail#LookupEvents — "Looks up management events or CloudTrail Insights events that are captured by CloudTrail"). A DATA event — a call on the CONTENTS of one resource — is NEVER event history: its only sink is the bucket of each trail whose advanced event selectors admit it by naming the resource type the call acted on. CreateSession is a Nova Act data-plane call on the contents of a workflow run (Smithy: com.amazonaws.novaact#CreateSession, PUT /workflow-definitions/{workflowDefinitionName}/workflow-runs/{workflowRunId}/sessions, 201, served by the Amazon Nova Agents DATA plane), and the recording the check was frozen against shows its request id never appearing in LookupEvents for EventSource nova-act.amazonaws.com, while every workflow-definition/run/session READ and WRITE in the same journey does appear there as eventCategory "Management". Recorded behavior only for the per-resource-type selector value a trail admits it by.

Emulator: the request id CreateSession answered IS returned by LookupEvents, with eventCategory "Management". This is a deliberate, stated classification: services/service-com-amazonaws-novaact-amazonnovaagentsdataplane/src/service/data_events.rs declares that this service publishes NO CloudTrail data events and that "Every call this service serves is therefore recorded as a management event of nova-act.amazonaws.com", so no operation of the service is ever registered through service_common::audited_operation::AuditedTable::serves_data_event and every call — session and act calls included — is appended to the shared event-history log (services/common/src/management_events.rs, EVENT_CATEGORY_MANAGEMENT at :58, with EVENT_CATEGORY_DATA at :66 documented as never reaching event history).

Why: a client cannot tell Nova Act's control plane from its data plane. Reading event history for the account's management activity now returns per-session data-plane noise that AWS never puts there, so a consumer that counts or alerts on management events over-counts; and because the call is classed management it is NOT routed to the data-event sink either, so the trail-with-selectors behaviour a client configures to capture session/act activity still shows nothing. Both halves of the classification are therefore wrong from one cause.

Fix: the service's data-event classification — services/service-com-amazonaws-novaact-amazonnovaagentsdataplane/src/service/data_events.rs together with the table built in src/service/management_events.rs — must mark the data-plane operations (CreateSession and its act siblings) as data events through service_common::audited_operation::AuditedTable::serves_data_event, so the record is routed to the trail data-event sink (services/common/src/data_events.rs) and kept out of the event-history log that CloudTrail's LookupEvents reads.

Traces: cloudtrail__nova-act.workflow-management-calls-land-in-event-history

## Evidence
Check cloudtrail__nova-act.workflow-management-calls-land-in-event-history (mismatch):
  expected: after the journey's management calls are all delivered and reads continue for a further settle window, the request id answered by CreateSession is ABSENT from every LookupEvents record for EventSource nova-act.amazonaws.com (it is a data event, so event history never holds it)
  actual:   AssertionError: CreateSession reached event history as 'Management'
            (check_cloudtrail__nova_act_workflow_management_calls_land_in_event_history.py line 202, assert data_rid not in records)
  source:   services/service-com-amazonaws-novaact-amazonnovaagentsdataplane/src/service/data_events.rs:1-28 — "Why this service publishes no CloudTrail DATA events ... Every call this service serves is therefore recorded as a management event of nova-act.amazonaws.com"
            services/common/src/management_events.rs:60-66 — EVENT_CATEGORY_DATA: "A data event is never event history — LookupEvents serves management and Insights events — so it is not recorded in this log"
            services/common/src/audited_operation.rs:63-73 — the per-operation classification seam AuditedTable::serves_data_event, which nova-act registers for no operation

The management half of the same journey passed: CreateWorkflowDefinition, GetWorkflowDefinition, ListWorkflowDefinitions, GetWorkflowRun, ListWorkflowRuns, ListSessions, ListActs and DeleteWorkflowDefinition were each recorded with eventSource nova-act.amazonaws.com, their own eventName, eventCategory "Management", managementEvent true, the right readOnly flag and no errorCode, and the refused Get of the deleted definition carried errorCode "ResourceNotFoundException" / errorMessage "Workflow definition not found". Only the data-plane call's classification diverges.

## Steps to Reproduce
1. In us-east-1, nova-act:CreateWorkflowDefinition a definition, then CreateWorkflowRun on it with a model alias ListModels offers to a clientCompatibilityVersion 1 client.
2. Call nova-act:CreateSession for that definition and run; note ResponseMetadata.RequestId of the CreateSession response.
3. Make at least one further nova-act management call (e.g. ListSessions, then DeleteWorkflowDefinition) so event history has certainly settled past the CreateSession call.
4. Page cloudtrail:LookupEvents with LookupAttributes=[{AttributeKey: EventSource, AttributeValue: nova-act.amazonaws.com}] and StartTime before step 1, collecting json.loads(CloudTrailEvent) keyed by requestID.
5. Observe the CreateSession request id from step 2 IS present, with eventCategory "Management" and managementEvent true; on AWS it is absent from event history entirely (it is delivered only to a trail whose data-event selectors admit it).
