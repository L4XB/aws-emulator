Issue-Source: trace-sweep-divergence
Issue-Trace: quick-create-managed-default-stage-survives-delete-and-takes-update
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: quick-create-managed-default-stage-survives-delete-and-takes-update
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|GetStage|2xx->4xx|$.createdDate
Issue-Key: apigateway|GetStage|2xx->4xx|$.defaultRouteSettings
Issue-Key: apigateway|GetStage|2xx->4xx|$.description
Issue-Key: apigateway|GetStage|2xx->4xx|$.lastUpdatedDate
Issue-Key: apigateway|GetStage|2xx->4xx|$.routeSettings
Issue-Key: apigateway|GetStage|2xx->4xx|$.stageName
Issue-Key: apigateway|GetStage|2xx->4xx|$.stageVariables
Issue-Key: apigateway|GetStage|2xx->4xx|$.tags
Issue-Key: apigateway|GetStage|2xx->4xx|status
Issue-Related: 20261216T192029Z-apigateway-quick-create-managed-default-stage-does-not.md
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 4fb53485d404d3dd8a918f3eba1dc2d005104019

# apigateway GetStage cannot read the quick-create managed $default stage back, answering 404 with no stage body

> _Note: this issue was identified against the code base at commit `4fb53485d404d3dd8a918f3eba1dc2d005104019`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetStage

## Description
One net-new root cause on the apiGatewayManaged '$default' stage of a quick-create HTTP API: after the caller deletes that stage, the emulator drops the stage record entirely, so reading it back answers a not-found instead of the managed stage.

Cause 1 of 1: GetStage on the apiGatewayManaged '$default' stage answers 404 instead of 200 with the stage.
  AWS: recorded behavior only — an HTTP API created with a quick-create Target owns an API-Gateway-managed '$default' stage, and that managed stage stays addressable: GetStage answers HTTP 200 with stageName '$default', the description the caller last applied, defaultRouteSettings {detailedMetricsEnabled: false}, routeSettings {}, stageVariables {}, autoDeploy true, tags {}, apiGatewayManaged true, plus createdDate and lastUpdatedDate timestamps (per-run values, not requirements). Smithy (com.amazonaws.apigatewayv2#ApiGatewayV2, GetStage): GET /v2/apis/{ApiId}/stages/{StageName} success code 200, output carries ApiGatewayManaged, AutoDeploy, DefaultRouteSettings, RouteSettings, StageVariables, StageName, Description, Tags, CreatedDate, LastUpdatedDate; modeled errors NotFoundException @httpError 404 and TooManyRequestsException 429 — so 404 is reserved for a stage that genuinely does not exist, which a managed default stage of a live quick-create API is not.
  Emulator: GetStage answers HTTP 404 and produces no stage body — every output member above is absent.
  Why: a client cannot confirm that its quick-create API still has an invocable default stage, and cannot read the configuration it just wrote. Deployment tooling that reads the managed stage back after reconfiguring it concludes the API has no default stage and either errors out or recreates resources that in fact exist, while the API itself is left with no addressable default stage to invoke.
  Fix: the stage state's treatment of apiGatewayManaged stages on DeleteStage (a managed '$default' must survive, or be re-materialised for a quick-create API) together with the GetStage handler's lookup for it.
  Traces: quick-create-managed-default-stage-survives-delete-and-takes-update#task#4.

Related open issue that does NOT carry this fixture step's replay key: 20261216T192029Z-apigateway-quick-create-managed-default-stage-does-not.md is bound to task#3 (UpdateStage) of the same fixture and discusses GetStage in prose, but its Issue-Step and Issue-Trace-Ids do not name task#4, so a fixer replaying its pointer never exercises this read path. It is filed here so the GetStage step is actually re-replayed; the two will resolve together if the underlying managed-stage state is fixed.

## Evidence
Fixture quick-create-managed-default-stage-survives-delete-and-takes-update, step task#4, operation GetStage (service apigateway):
Expected: HTTP 200 with $.stageName '$default', $.description 'changed by the caller', $.defaultRouteSettings {'detailedMetricsEnabled': False}, $.routeSettings {}, $.stageVariables {}, $.autoDeploy true, $.tags {}, $.apiGatewayManaged true, plus $.createdDate and $.lastUpdatedDate (shape-asserted only).
Actual: HTTP 404 with every one of those members missing (None).
Divergence key: service=apigateway|GetStage|status=200->404|keys=$.apiGatewayManaged,$.autoDeploy,$.createdDate,$.defaultRouteSettings,$.description,$.lastUpdatedDate,$.routeSettings,$.stageName,$.stageVariables,$.tags,status.
The stage name '$default', the apiGatewayManaged/autoDeploy flags and the empty routeSettings/stageVariables/tags maps are the requirement; the timestamps are per-run values.

## Steps to Reproduce
1. Replay fixture quick-create-managed-default-stage-survives-delete-and-takes-update against the emulator.
2. The fixture creates a quick-create HTTP API (CreateApi with Target set) so an apiGatewayManaged '$default' stage exists, then deletes that stage, then updates it (task#3).
3. Step task#4 issues GetStage(ApiId=<api>, StageName='$default') -> expected HTTP 200 with the managed stage (apiGatewayManaged true, autoDeploy true, the updated description); observed HTTP 404 with no stage body.
