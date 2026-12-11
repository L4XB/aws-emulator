Issue-Source: trace-sweep-divergence
Issue-Trace: s3control-directory-bucket-access-point-scope-replace-and-delete
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3control-directory-bucket-access-point-scope-replace-and-delete
Issue-Shape-Id: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Key: s3control|CreateAccessPoint|2xx->4xx|$.CreateAccessPointResult
Issue-Key: s3control|CreateAccessPoint|2xx->4xx|$headers.content-type
Issue-Key: s3control|CreateAccessPoint|2xx->4xx|status
Issue-Key: s3control|GetAccessPointScope|2xx->4xx|$.GetAccessPointScopeResult
Issue-Key: s3control|GetAccessPointScope|2xx->4xx|$headers.content-type
Issue-Key: s3control|GetAccessPointScope|2xx->4xx|status
Issue-Key: s3control|PutAccessPointScope|2xx->4xx|$
Issue-Key: s3control|PutAccessPointScope|2xx->4xx|$headers.content-type
Issue-Key: s3control|PutAccessPointScope|2xx->4xx|status
Issue-Key: s3control|DeleteAccessPointScope|2xx->4xx|$
Issue-Key: s3control|DeleteAccessPointScope|2xx->4xx|$headers.content-type
Issue-Key: s3control|DeleteAccessPointScope|2xx->4xx|status
Issue-Key: s3control|DeleteAccessPoint|2xx->4xx|$
Issue-Key: s3control|DeleteAccessPoint|2xx->4xx|$headers.content-type
Issue-Key: s3control|DeleteAccessPoint|2xx->4xx|status
Issue-Key: s3control|PutAccessPointScope|4xx->4xx|$.ErrorResponse
Issue-Key: s3control|PutAccessPointScope|4xx->4xx|$headers.content-type
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: 35e71864f9fb65ae856c4a5ea9dc96ca72e7d251

# s3control directory-bucket access point operations are routed to an unregistered s3express service

> _Note: this issue was identified against the code base at commit `35e71864f9fb65ae856c4a5ea9dc96ca72e7d251`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAccessPoint

## Description
Six net-new root causes in the s3control emulator, all grounded in replayed wire fixture steps. They share one fault: every s3control request that concerns a DIRECTORY-BUCKET (S3 Express One Zone) access point is not dispatched to the s3control implementation at all. The emulator's front-door router maps the request to a service token 's3express' that has no registered emulated service and answers HTTP 404 with a JSON envelope {"__type": "UnknownService", "message": "no emulated service is registered for 's3express'"} and Content-Type: application/x-amz-json-1.1 — a JSON-protocol error shape foreign to s3control, which is a REST-XML service. Each of the six operations below must be closed before this issue is submitted. No existing open issue covers them: 20261022T213144Z-s3control-access-points-directory-bucket-listing-job-object.md covers only ListAccessPointsForDirectoryBuckets routing (a different operation) and the many open '{AccountId}. host prefix is unserved' issues are about host-prefix admission, not about the s3express endpoint/route mapping; the replay report marks none of these six as owned.

Cause 1 of 6: CreateAccessPoint for a directory bucket is unreachable.
AWS: Smithy CreateAccessPoint — PUT /v20180820/accesspoint/{Name}, success code 200, hostPrefix '{AccountId}.', input AccountId (x-amz-account-id header + hostLabel, pattern ^\d{12}$), Name (httpLabel, length 3..255), Bucket (required), Scope. Output CreateAccessPointResult carries AccessPointArn (S3AccessPointArn) and Alias. When Bucket is a directory bucket the access point is created in the s3express namespace, so the ARN service field is 's3express' (arn:aws:s3express:<region>:<account>:accesspoint/<name>) and the Alias equals the access-point name; the answer is 200 with an application/xml body.
Emulator: HTTP 404, body {"__type":"UnknownService","message":"no emulated service is registered for 's3express'"}, Content-Type application/x-amz-json-1.1; no CreateAccessPointResult element at all.
Why: a client cannot create a directory-bucket access point, and the 404/JSON answer is not a modeled s3control error, so SDK error handling does not match any s3control code — the call surfaces as a bare HTTP 404 rather than as a service error.
Fix: endpoint/route resolution in the request router (the s3express-control endpoint and the s3express ARN namespace must dispatch to the s3control handler table), plus the CreateAccessPoint handler's directory-bucket branch and the s3control REST-XML serializer.
Traces: s3control-directory-bucket-access-point-scope-replace-and-delete#task#2.

Cause 2 of 6: GetAccessPointScope is unreachable.
AWS: Smithy GetAccessPointScope — GET /v20180820/accesspoint/{Name}/scope, success code 200, input AccountId (x-amz-account-id + hostLabel) and Name (httpLabel). Output GetAccessPointScopeResult carries Scope (structure with Prefixes and Permissions lists). For an access point created with no scope, and after DeleteAccessPointScope, the answer is 200 with an empty <Scope/> container; after PutAccessPointScope it reflects the stored prefixes/permissions.
Emulator: HTTP 404 with the same UnknownService JSON envelope and Content-Type application/x-amz-json-1.1 instead of 200 + application/xml with GetAccessPointScopeResult.
Why: a client can neither read the initial empty scope nor confirm a scope it just wrote nor observe a scope deletion — the whole scope surface reads as 'operation absent'.
Fix: same router/endpoint resolution, plus the GetAccessPointScope handler and the Scope XML serialization (an empty Scope must still be emitted as a present, empty element).
Traces: s3control-directory-bucket-access-point-scope-replace-and-delete#task#3 (also task#5, task#7, task#9 in the same fixture).

Cause 3 of 6: PutAccessPointScope is unreachable.
AWS: Smithy PutAccessPointScope — PUT /v20180820/accesspoint/{Name}/scope, input AccountId, Name (httpLabel) and a required Scope (Prefixes, Permissions); the output shape is Unit, and the recorded success answer carries no body and no Content-Type (recorded status 204; the model's declared success code is 200). A subsequent GetAccessPointScope returns exactly the scope written, including a replacement that overwrites a previously stored scope.
Emulator: HTTP 404 with body {"__type":"UnknownService","message":"no emulated service is registered for 's3express'"} and Content-Type application/x-amz-json-1.1, where an empty-bodied success with no Content-Type was recorded.
Why: scope cannot be set or replaced, so prefix/permission restriction on a directory-bucket access point is unenforceable and untestable.
Fix: same router/endpoint resolution, plus the PutAccessPointScope handler, its Scope validation and the access-point state that must retain the scope; the empty success response must not carry a body or a Content-Type.
Traces: s3control-directory-bucket-access-point-scope-replace-and-delete#task#4 (also task#6 in the same fixture).

Cause 4 of 6: DeleteAccessPointScope is unreachable.
AWS: Smithy DeleteAccessPointScope — DELETE /v20180820/accesspoint/{Name}/scope, input AccountId and Name (httpLabel), output Unit; the recorded success answer is an empty body with no Content-Type (recorded status 204). After it, GetAccessPointScope answers 200 with an empty Scope.
Emulator: HTTP 404 with the UnknownService JSON envelope and Content-Type application/x-amz-json-1.1.
Why: a stored scope can never be cleared, so the access point stays restricted from the client's point of view with no way back to the unscoped state.
Fix: same router/endpoint resolution, plus the DeleteAccessPointScope handler clearing the scope held in access-point state, with an empty, header-free success response.
Traces: s3control-directory-bucket-access-point-scope-replace-and-delete#task#8.

Cause 5 of 6: DeleteAccessPoint for a directory-bucket access point is unreachable.
AWS: Smithy DeleteAccessPoint — DELETE /v20180820/accesspoint/{Name}, hostPrefix '{AccountId}.', input AccountId and Name (httpLabel), output Unit; the recorded success answer is an empty body with no Content-Type (recorded status 204), and the access point is gone from the namespace afterwards.
Emulator: HTTP 404 with the UnknownService JSON envelope and Content-Type application/x-amz-json-1.1.
Why: directory-bucket access points cannot be deleted, so the resource leaks and the post-delete negative path (Cause 6) is unreachable.
Fix: same router/endpoint resolution, plus the DeleteAccessPoint handler's s3express-namespace branch and its state removal.
Traces: s3control-directory-bucket-access-point-scope-replace-and-delete#task#10.

Cause 6 of 6: after the access point is deleted, a scope operation on it must be refused with the s3control XML NoSuchAccessPoint error, not an UnknownService JSON body.
AWS: recorded behavior only (the Smithy model binds no errors to PutAccessPointScope). A scope write naming an access point that does not exist is refused with HTTP 404 and the s3control REST-XML error envelope, Content-Type application/xml: <ErrorResponse><Error><Code>NoSuchAccessPoint</Code><Message>The specified accesspoint does not exist</Message><AccountId>…</AccountId><AccessPointName>…</AccessPointName></Error><RequestId>…</RequestId><HostId>…</HostId></ErrorResponse>. Fixed text: the code 'NoSuchAccessPoint' and the message 'The specified accesspoint does not exist' verbatim. Variable, taken from the request: AccountId is the request's x-amz-account-id / host label and AccessPointName is the {Name} label; RequestId and HostId are per-run values and are not part of the requirement.
Emulator: the status happens to be 404, but the body is {"__type":"UnknownService","message":"no emulated service is registered for 's3express'"} with Content-Type application/x-amz-json-1.1 — no ErrorResponse element, no Code, no Message, no AccountId/AccessPointName.
Why: a client branching on the s3control error code NoSuchAccessPoint never matches; the 404 is indistinguishable from the emulator simply not implementing the route, so 'access point is gone' cannot be confirmed.
Fix: once the route resolves, the PutAccessPointScope handler's access-point lookup must raise NoSuchAccessPoint and the s3control error serializer must emit this service's XML ErrorResponse envelope (never a JSON __type body) for the s3express access-point namespace too.
Traces: s3control-directory-bucket-access-point-scope-replace-and-delete#task#11.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (score 91.6%, 32 mismatched steps of 380). Six net-new divergence clusters, all in fixture s3control-directory-bucket-access-point-scope-replace-and-delete, none carrying stub_path or owned_by:

1. CreateAccessPoint, step task#2 — status: expected 200, got 404; $.CreateAccessPointResult: missing (expected {'AccessPointArn': 'arn:aws:s3express:<region>:<account>:accesspoint/<name>', 'Alias': '<name>'}, got None); $headers.content-type: expected 'application/xml', got 'application/x-amz-json-1.1'.
2. GetAccessPointScope, steps task#3, task#5, task#7, task#9 (4 affected) — status: expected 200, got 404; $.GetAccessPointScopeResult: missing (expected {'Scope': ''}, got None); content-type expected 'application/xml', got 'application/x-amz-json-1.1'.
3. PutAccessPointScope, steps task#4, task#6 (2 affected) — status: expected 204, got 404; body expected {} (empty), got {'__type': 'UnknownService', 'message': "no emulated service is registered for 's3express'"}; $headers.content-type: unexpected_present (expected None, got 'application/x-amz-json-1.1').
4. DeleteAccessPointScope, step task#8 — status: expected 204, got 404; same UnknownService JSON body and unexpected content-type.
5. DeleteAccessPoint, step task#10 — status: expected 204, got 404; same UnknownService JSON body and unexpected content-type.
6. PutAccessPointScope after delete, step task#11 — status 404 on both sides, but $.ErrorResponse: missing (expected {'Error': {'Code': 'NoSuchAccessPoint', 'Message': 'The specified accesspoint does not exist', 'AccountId': '<12-digit account>', 'AccessPointName': '<access point name>'}, 'RequestId': <per-run>, 'HostId': <per-run>}, got None); content-type expected 'application/xml', got 'application/x-amz-json-1.1'.

Model evidence (services/service-com-amazonaws-s3control-awss3controlservicev20180820/smithy-model/com-amazonaws-s3control-awss3controlservicev20180820.json): CreateAccessPoint PUT /v20180820/accesspoint/{Name} 200 -> CreateAccessPointResult{AccessPointArn, Alias}; GetAccessPointScope GET /v20180820/accesspoint/{Name}/scope 200 -> GetAccessPointScopeResult{Scope}; PutAccessPointScope PUT .../scope (Scope required) -> Unit; DeleteAccessPointScope DELETE .../scope -> Unit; DeleteAccessPoint DELETE /v20180820/accesspoint/{Name} -> Unit, hostPrefix {AccountId}.; shape Scope{Prefixes: PrefixesList, Permissions: ScopePermissionList}. s3control is REST-XML, so application/x-amz-json-1.1 and a __type body are never its wire shape.

## Steps to Reproduce
Replay fixture s3control-directory-bucket-access-point-scope-replace-and-delete from trace set simparity-wire-aws-v1 against the emulator; the six causes are steps task#2, task#3 (and task#5/7/9), task#4 (and task#6), task#8, task#10 and task#11. Equivalently, by hand against the s3control endpoint with x-amz-account-id and the {AccountId}. host prefix:

1. Create an S3 Express One Zone directory bucket, then PUT /v20180820/accesspoint/<ap-name> with Bucket=<directory bucket>; expect 200, Content-Type application/xml, and CreateAccessPointResult with an arn:aws:s3express:… AccessPointArn and Alias.
2. GET /v20180820/accesspoint/<ap-name>/scope; expect 200, application/xml, GetAccessPointScopeResult with an empty Scope element.
3. PUT /v20180820/accesspoint/<ap-name>/scope with a Scope carrying Prefixes and Permissions; expect an empty success response (recorded 204) with no Content-Type, then GET the scope again and expect the written scope. Repeat the PUT with a different scope and confirm it replaces the previous one.
4. DELETE /v20180820/accesspoint/<ap-name>/scope; expect an empty success response (recorded 204), then GET the scope and expect 200 with an empty Scope.
5. DELETE /v20180820/accesspoint/<ap-name>; expect an empty success response (recorded 204).
6. PUT /v20180820/accesspoint/<ap-name>/scope again; expect 404, Content-Type application/xml, and an ErrorResponse with Code NoSuchAccessPoint, Message 'The specified accesspoint does not exist', AccountId = the request's account and AccessPointName = <ap-name>.

In every step the emulator currently answers 404 with {"__type":"UnknownService","message":"no emulated service is registered for 's3express'"}.
