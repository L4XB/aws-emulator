Issue-Source: trace-sweep-divergence
Issue-Trace: s3c-account-id-host-prefix-is-authorized-before-the-request
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3c-account-id-host-prefix-is-authorized-before-the-request
Issue-Shape-Id: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Key: s3control|GetAccessPoint|4xx->2xx|$.ErrorResponse
Issue-Key: s3control|GetAccessPoint|4xx->2xx|status
Issue-Key: s3control|GetAccessPoint|4xx->4xx|$.ErrorResponse.Error.AccountId
Issue-Key: s3control|GetAccessPoint|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: s3control|GetAccessPoint|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: s3control|GetAccessPoint|4xx->4xx|status
Issue-Key: s3control|ListAccessPoints|4xx->2xx|$.ErrorResponse
Issue-Key: s3control|ListAccessPoints|4xx->2xx|status
Issue-Commit: f5dcb5cc32c14de0efa0bccff3807f822f13897f

# s3control account-id host prefix and x-amz-account-id are not authorized before the request is served

> _Note: this issue was identified against the code base at commit `f5dcb5cc32c14de0efa0bccff3807f822f13897f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccessPoint

## Description
3 net-new root causes, all one shared fault: every s3control account-scoped operation carries its account id twice (Smithy: GetAccessPoint.AccountId / ListAccessPoints.AccountId are @required, @hostLabel with endpoint hostPrefix `{AccountId}.`, also bound @httpHeader `x-amz-account-id`, target AccountId with pattern ^\d{12}$ and @length 0..64). AWS authorizes that account id BEFORE it does any resource resolution: an account id the caller is not authorized for is refused 403 `AccessDenied` regardless of whether the named resource exists. The emulator now serves the `{AccountId}.` host prefix (several open issues — 20261203T211401Z-s3control-createaccesspoint-and-every-account-scoped-operation-is.md, 20261116T222947Z-s3control-the-account-id-host-prefix-every-operation.md, 20261124T090456Z-s3control-the-modeled-accountid-host-prefix-is-unserved.md — report it as entirely unserved; it is served in this replay, and none of them covers the authorization step), but it skips the authorization check entirely and goes straight to resource lookup, so the request is answered on its merits.

The refusal AWS returns for this class is the s3control REST-XML error envelope: HTTP 403, `Error.Code` = `AccessDenied`, `Error.Message` = `Access Denied` (both fixed text, no interpolation), an `Error.AccountId` element carrying the account id taken from the request (the `{AccountId}.` host label / `x-amz-account-id` header), plus the envelope's `RequestId` and `HostId`. The account id value, the request id and the host id in the recordings are per-run values filling that template, not part of it.

--- Cause 1 of 3: GetAccessPoint answers 200 for an account id it must refuse ---
AWS: 403 with `Error.Code` `AccessDenied`, `Error.Message` `Access Denied`, `Error.AccountId` = the account id from the request, plus RequestId/HostId. The access point is never looked up.
Emulator: answers HTTP 200 with a GetAccessPointResult body and no ErrorResponse at all.
Why: the emulator discloses access-point configuration (bucket, network origin, VPC configuration, public-access-block, ARN, alias) to a caller AWS refuses. A client that relies on s3control's cross-account authorization — and any test of least-privilege or account-isolation behavior built on it — gets a success where AWS denies, so the isolation boundary is untested and code that depends on it looks correct against the emulator.
Fix: the s3control request pipeline's account-id authorization step — it must run on the resolved `{AccountId}.` host label / `x-amz-account-id` value before the GetAccessPoint handler resolves the access point, and emit the AccessDenied envelope (including `Error.AccountId`) from the shared error serializer.
Traces: s3c-account-id-host-prefix-is-authorized-before-the-request#task#4.

--- Cause 2 of 3: GetAccessPoint returns 404 NoSuchAccessPoint where AWS returns 403 AccessDenied ---
AWS: the same 403 `AccessDenied` / `Access Denied` envelope with `Error.AccountId`. Authorization precedes existence, so a non-existent access point under an unauthorized account id is still a 403 and AWS never reveals that the name does not exist.
Emulator: answers HTTP 404 with `Error.Code` `NoSuchAccessPoint` and `Error.Message` `The specified accesspoint does not exist`, and omits the `Error.AccountId` element.
Why: ordering is inverted, which both breaks client error handling (a retry/branch keyed on 403 AccessDenied never fires, a 404 is treated as "safe to create") and leaks resource existence across an account boundary — AWS deliberately returns the same 403 either way so the caller cannot probe names in accounts it cannot access.
Fix: same account-id authorization step, ordered ahead of the access-point existence check in the GetAccessPoint handler, rather than mapping the missing resource first.
Traces: s3c-account-id-host-prefix-is-authorized-before-the-request#task#5.

--- Cause 3 of 3: ListAccessPoints answers 200 for an account id it must refuse ---
AWS: 403 with `Error.Code` `AccessDenied`, `Error.Message` `Access Denied`, `Error.AccountId` = the account id from the request, plus RequestId/HostId. No listing is performed.
Emulator: answers HTTP 200 with a ListAccessPointsResult body and no ErrorResponse.
Why: the account-scoped enumeration surface is unauthorized too, so a caller can enumerate the access points of an account id it is not authorized for. The fault is not per-operation: it is the shared pre-handler authorization step, so every account-scoped s3control operation (not only the two exercised here) is affected.
Fix: as cause 1 — the shared s3control account-id authorization step, applied to all `{AccountId}.`-hostPrefix operations including ListAccessPoints, ahead of the listing projection.
Traces: s3c-account-id-host-prefix-is-authorized-before-the-request#task#8.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the emulator (fixture s3c-account-id-host-prefix-is-authorized-before-the-request, 94.7% overall, these 3 clusters net-new):
- GetAccessPoint, task#4: `status: expected 403, got 200`; `$.ErrorResponse: missing` — expected `{'Error': {'Code': 'AccessDenied', 'Message': 'Access Denied', 'AccountId': '<account id from the request>'}, 'RequestId': <per-run>, 'HostId': <per-run>}`, got None. divergence_key `service=s3control|GetAccessPoint|status=403->200|keys=$.ErrorResponse,status`.
- GetAccessPoint, task#5: `status: expected 403, got 404`; `$.ErrorResponse.Error.Code: expected 'AccessDenied', got 'NoSuchAccessPoint'`; `$.ErrorResponse.Error.Message: expected 'Access Denied', got 'The specified accesspoint does not exist'`; `$.ErrorResponse.Error.AccountId: missing`. divergence_key `service=s3control|GetAccessPoint|status=403->404|keys=$.ErrorResponse.Error.AccountId,$.ErrorResponse.Error.Code,$.ErrorResponse.Error.Message,status`.
- ListAccessPoints, task#8: `status: expected 403, got 200`; `$.ErrorResponse: missing` (same expected AccessDenied envelope). divergence_key `service=s3control|ListAccessPoints|status=403->200|keys=$.ErrorResponse,status`.
Model basis: smithy_query operation GetAccessPoint/ListAccessPoints — AccountId @required, hostLabel true with endpoint hostPrefix `{AccountId}.`, httpHeader `x-amz-account-id`, pattern ^\d{12}$; http GET /v20180820/accesspoint/{Name} and GET /v20180820/accesspoint, success code 200.

## Steps to Reproduce
1. Replay fixture s3c-account-id-host-prefix-is-authorized-before-the-request against the emulator.
2. Step task#4 — GET /v20180820/accesspoint/{Name} on the `{AccountId}.<endpoint>` host with an account id the caller is not authorized for: the emulator answers 200 with the access point's configuration instead of 403 `AccessDenied` / `Access Denied` with `Error.AccountId`.
3. Step task#5 — the same request for an access point name that does not exist: the emulator answers 404 `NoSuchAccessPoint` / `The specified accesspoint does not exist` instead of the same 403 `AccessDenied` envelope, revealing non-existence across the account boundary.
4. Step task#8 — GET /v20180820/accesspoint (ListAccessPoints) on the same host prefix: the emulator answers 200 with a listing instead of 403 `AccessDenied`.
5. In every case the response omits the `Error.AccountId` element and the RequestId/HostId the s3control error envelope carries.
