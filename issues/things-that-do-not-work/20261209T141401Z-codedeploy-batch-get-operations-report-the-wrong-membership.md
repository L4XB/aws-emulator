Issue-Source: trace-sweep-divergence
Issue-Trace: codedeploy-batch-get-application-revisions-input-refusals
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codedeploy-batch-get-application-revisions-input-refusals codedeploy-batch-get-applications-name-validation-errors codedeploy-batch-get-applications-omits-unknown-names
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy|BatchGetApplicationRevisions|2xx->2xx|$.errorMessage
Issue-Key: codedeploy|BatchGetApplicationRevisions|2xx->2xx|$.revisions[*]
Issue-Key: codedeploy|BatchGetApplications|2xx->4xx|$.applicationsInfo
Issue-Key: codedeploy|BatchGetApplications|2xx->4xx|status
Issue-Commit: 5580c611ba45c8f94725b728563a29fb29c380e6

# CodeDeploy batch-get operations report the wrong membership result for unknown names and revisions

> _Note: this issue was identified against the code base at commit `5580c611ba45c8f94725b728563a29fb29c380e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetApplicationRevisions

## Description
This bundle has 2 causes, sharing one fault in how the CodeDeploy BatchGet* operations decide what a batch of names/revisions resolves to: one invents a result for an entry that does not exist, the other refuses a whole batch AWS answers successfully. Both must be closed.

Cause 1 of 2 — BatchGetApplicationRevisions returns revision info for a revision that was never registered, and omits the partial-failure errorMessage. AWS: Smithy (services/service-com-amazonaws-codedeploy-codedeploy-20141006/smithy-model/com-amazonaws-codedeploy-codedeploy-20141006.json, com.amazonaws.codedeploy#CodeDeploy_20141006) BatchGetApplicationRevisions(applicationName required, revisions required: RevisionLocationList) -> {applicationName, errorMessage: ErrorMessage, revisions: RevisionInfoList}. The output's errorMessage member is how this operation reports a PARTIAL failure: when a requested revision location is not a registered revision of the application, it is not returned in revisions and the call still succeeds with 200, carrying errorMessage. Its template is 'Only <retrieved> out of <requested> application revision(s) can be retrieved.' — fixed text 'Only ' / ' out of ' / ' application revision(s) can be retrieved.' with the two variable parts being the count the service could retrieve and the count the request asked for. For a single unregistered revision the recorded response is 200 with revisions == [] and errorMessage 'Only 0 out of 1 application revision(s) can be retrieved.' Emulator: 200 with errorMessage empty ('') and a fabricated revisions[0] echoing the requested revisionLocation back (an S3 location with the requested bucket/key/bundleType) plus a genericRevisionInfo with an empty deploymentGroups list — i.e. it reports an unregistered revision as registered. Fix: the BatchGetApplicationRevisions handler — resolve each requested location against the application's registered revisions, return only the ones found, and set the output errorMessage with the retrieved/requested counts when any were not. Traces: codedeploy-batch-get-application-revisions-input-refusals#task#2.

Cause 2 of 2 — BatchGetApplications refuses a batch of unknown application names instead of returning an empty list. AWS: Smithy BatchGetApplications(applicationNames required: ApplicationsList) -> {applicationsInfo: ApplicationsInfoList}. Although ApplicationDoesNotExistException is bound to the operation, the recorded behavior for a batch naming applications that do not exist is HTTP 200 with applicationsInfo == [] — unknown names are omitted from the result rather than failing the batch (this is recorded behavior; the model does not state when the exception is chosen). Emulator: HTTP 400, with applicationsInfo absent, so the call fails outright. Fix: the BatchGetApplications handler — omit unresolved names from applicationsInfo and return 200, rather than raising on the first miss. Traces: codedeploy-batch-get-applications-name-validation-errors#task#4 (cluster also covers codedeploy-batch-get-applications-omits-unknown-names#task#2, #task#3 and #task#5).

Why (both): batch reads are how clients reconcile a set of names in one call, and both causes break that reconciliation in opposite directions. Cause 1 makes a nonexistent revision indistinguishable from a registered one: a caller checking 'is this bundle registered on the application?' always gets yes, so deployment tooling proceeds on a revision that does not exist, and because errorMessage is empty the documented partial-failure signal is unavailable — a caller cannot tell how many of its requested revisions were actually found. Cause 2 turns a partial miss into a total failure: a client enumerating a mixed set of names gets a 400 instead of the subset that exists, so it cannot discover which applications are present without probing them one at a time, and the fixture that specifically exercises 'unknown names are omitted' fails on every step.

Fix (both): the batch resolution logic of these two operations in the codedeploy service under services/service-com-amazonaws-codedeploy-codedeploy-20141006 — lookup-miss handling in the BatchGetApplicationRevisions handler (including population of the output errorMessage) and in the BatchGetApplications handler.

## Evidence
Replayed corpus simparity-wire-aws-v1; 2 clusters, both service=codedeploy, verdict=mismatch.

Cause 1 BatchGetApplicationRevisions (codedeploy-batch-get-application-revisions-input-refusals#task#2, expected_status 200 / actual_status 200): $.errorMessage expected 'Only 0 out of 1 application revision(s) can be retrieved.', got ''; $.revisions[0] extra — expected absent, got {'revisionLocation': {'revisionType': 'S3', 's3Location': {'bucket': 'sim2real-probe-cdrev-c0e56274', 'key': 'bundle.zip', 'bundleType': 'zip'}}, 'genericRevisionInfo': {'deploymentGroups': []}}. The bucket name is this run's generated value; the requirement is that an unregistered revision is not returned and that errorMessage carries the retrieved/requested counts.

Cause 2 BatchGetApplications (codedeploy-batch-get-applications-name-validation-errors#task#4, 4 steps affected): status expected 200, got 400; $.applicationsInfo missing (expected []).

## Steps to Reproduce
1. Boot the emulator; point a codedeploy client at it.
2. Cause 1: CreateApplication(<app>) and register NO revisions. Call BatchGetApplicationRevisions(applicationName=<app>, revisions=[{revisionType:'S3', s3Location:{bucket:'<some-bucket>', key:'bundle.zip', bundleType:'zip'}}]) -> expect 200 with revisions == [] and errorMessage 'Only 0 out of 1 application revision(s) can be retrieved.'; observe 200 with the requested location echoed back as a revision and errorMessage ''.
3. Cause 2: BatchGetApplications(applicationNames=['does-not-exist-1','does-not-exist-2']) -> expect 200 with applicationsInfo == []; observe 400. Repeat with a mix of one existing and one unknown name and confirm only the existing one is returned, at 200.
4. Re-replay the fixtures in Issue-Trace/Issue-Step and Issue-Trace-Ids.
