Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control.delete-gateway-without-iam-permission-denied
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|DeleteGateway|ValidationException
Issue-Commit: c3452dc29dbaaa2d8fb39c95785f85b542049728

# bedrock-agentcore-control: DeleteGateway on a gateway created moments earlier is refused 400 ValidationException "... in Creating state" instead of being accepted 202 — the CREATING→READY transition is a wall-clock window a local client outruns

> _Note: this issue was identified against the code base at commit `c3452dc29dbaaa2d8fb39c95785f85b542049728`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteGateway

## Description
One net-new root cause.

Cause 1 of 1: a gateway stays in CREATING for a fixed real-time span after CreateGateway, and DeleteGateway refuses every non-settled status, so the delete leg of a create-then-delete sequence that AWS serves is refused. Failing check: bedrock-agentcore-control.delete-gateway-without-iam-permission-denied.

AWS: Smithy (com.amazonaws.bedrockagentcorecontrol): CreateGateway is POST /gateways/ with success status 202 and a required `status` member of GatewayStatus (CREATING | UPDATING | UPDATE_UNSUCCESSFUL | DELETING | READY | FAILED); DeleteGateway is DELETE /gateways/{gatewayIdentifier}/ with success status 202, output {gatewayId, status, statusReasons} and modeled errors AccessDeniedException 403, ConflictException 409, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400. The model says nothing about a status precondition on the delete — recorded behavior only: in the recording the gateway created at the start of the check is deletable by the time the caller comes back from the IAM-denial leg (create a deny role, assume it, make one denied DeleteGateway, one GetGateway): that DeleteGateway is ACCEPTED (202, status DELETING) and a later GetGateway then answers 404 ResourceNotFoundException "Failed to retrieve gateway because it doesn't exist. Retry the request with a different resource identifier." AWS does word a 400 ValidationException "<Operation> operation can't be performed on gateway when it is in <Status> state. Retry the request when the gateway is in a valid state." (fixed text; variable parts are the asking operation's name and the gateway's current status spelled as prose) — but only while the gateway is genuinely still provisioning, which in the recording it no longer is by the time this delete arrives.

Emulator: the gateway's CREATING→READY transition is owed to a wall clock — CreateGateway stores transient_status=CREATING, settled_status=READY and settles_at = now + crate::state::GATEWAY_SETTLE_DELAY (100 ms), and GatewayRecord::status_at reports CREATING until that instant passes. DeleteGateway refuses any status that is not settled (READY/FAILED/UPDATE_UNSUCCESSFUL) via refusal_for_gateway_deletion. Every call in this check is served locally and returns in a few milliseconds, so the whole intervening leg finishes inside that window and the positive-control DeleteGateway is answered 400 ValidationException "DeleteGateway operation can't be performed on gateway when it is in Creating state. Retry the request when the gateway is in a valid state." instead of 202. The check dies on that uncaught refusal, so the accepted-delete half of the contract (202 + DELETING, then the 404 ResourceNotFoundException with the wording above) is never reached. Hypothesis: the same window makes any other lifecycle call issued promptly after a create (UpdateGateway, a target create) refusable the same way.

Why: a client that follows AWS's own recorded sequence — create a gateway, do a little work, delete it — is refused an operation AWS accepts, and cannot delete the gateway it just made. Worse, the verdict depends on how fast the client and host are: the same program is served on a slow machine and refused on a fast one, so the refusal is not reproducible from the request alone and a gateway can be left behind by a teardown that does not poll CREATING out.

Fix: the gateway lifecycle in this service's state (GatewayRecord's transient/settled status and settles_at, and the GATEWAY_SETTLE_DELAY span) together with the deletion precondition in the DeleteGateway handler. The CREATING→READY transition must not be a race a client can outrun — settle the gateway on observed request progress rather than on an unsynchronized wall-clock span — so that a delete issued after the create's response has been seen is served 202/DELETING as AWS serves it, while the Creating-state ValidationException stays reserved for a gateway that really has not provisioned. This is distinct from the open issue 20261102T055559Z-bedrock-agentcore-control-creategateway-and-getgateway-gateway-representation-diverges, which is about the gateway representation (gatewayUrl/workloadIdentityDetails) and not about the status precondition.

Traces: bedrock-agentcore-control.delete-gateway-without-iam-permission-denied (its denied-caller leg passed: the 403 AccessDeniedException and its message matched; the failure is on the positive-control delete that follows).

## Evidence
Check bedrock-agentcore-control.delete-gateway-without-iam-permission-denied, verdict [error].

Expected (AWS, from the recording): DeleteGateway(gatewayIdentifier=<gatewayId>) by the full-permission caller → HTTP 202, body {gatewayId: <the same id>, status: "DELETING"}; a following GetGateway → HTTP 404 ResourceNotFoundException, message "Failed to retrieve gateway because it doesn't exist. Retry the request with a different resource identifier."

Actual (emulator): HTTP 400 ValidationException —
  botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the DeleteGateway operation: DeleteGateway operation can't be performed on gateway when it is in Creating state. Retry the request when the gateway is in a valid state.
The message's fixed text ("<op> operation can't be performed on gateway when it is in <status> state. Retry the request when the gateway is in a valid state.") is AWS's; the defect is that it is produced at all here — its variable parts (operation name "DeleteGateway", status prose "Creating") come from the emulator's own state, which still reports CREATING for a gateway AWS has long since reported READY.

Supporting code in the checkout (citations only): services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/src/state.rs:4326 (GATEWAY_SETTLE_DELAY = Duration::from_millis(100)); state.rs:1083 (GatewayRecord::status_at reports transient_status while now < settles_at); src/ops/create_gateway.rs:327-329 (transient CREATING, settled READY, settles_at = now + GATEWAY_SETTLE_DELAY); src/ops/delete_gateway.rs:206-210 and src/state/gateway_lifecycle.rs:79-88 (any non-settled status refuses the delete).

## Steps to Reproduce
1. CreateGateway(name=<unique>, roleArn=<any role arn matching the modeled pattern>, authorizerType="NONE") → note gatewayId and gatewayArn (202, status CREATING).
2. Immediately (no sleep; a handful of fast local calls in between is enough — e.g. iam:CreateRole + iam:PutRolePolicy + sts:AssumeRole + one denied DeleteGateway + one GetGateway) call DeleteGateway(gatewayIdentifier=<gatewayId>) as the full-permission caller.
3. Observe HTTP 400 ValidationException "DeleteGateway operation can't be performed on gateway when it is in Creating state. Retry the request when the gateway is in a valid state." where AWS answers HTTP 202 with {gatewayId, status: "DELETING"}.
4. Repeat with a sleep of >100 ms after step 1 and the same delete is accepted — showing the outcome is decided by elapsed wall-clock time rather than by the request.
5. Full replay: run behavioral check bedrock-agentcore-control.delete-gateway-without-iam-permission-denied.
