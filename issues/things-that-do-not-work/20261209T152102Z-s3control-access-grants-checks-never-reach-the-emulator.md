Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3control.access-grant-tag-key-over-128-chars-rejected s3control.list-caller-access-grants-scope-without-s3-scheme-rejected
Issue-Shape-Id: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Key: s3control.access-grant-tag-key-over-128-chars-rejected|_instance_owned#4|EgressRefused|s3c.get_access_grants_instance(AccountId=ctx.account)
Issue-Key: s3control.list-caller-access-grants-scope-without-s3-scheme-rejected|_instance#17|EgressRefused|s3c.get_access_grants_instance(AccountId=account)
Issue-Commit: 79e904e440ff5afc714c4239f416de13009389b7

# s3control: Access Grants checks never reach the emulator — the modeled {AccountId}. host prefix is unserved (1 cause)

> _Note: this issue was identified against the code base at commit `79e904e440ff5afc714c4239f416de13009389b7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccessGrantsInstance

## Description
This bundle has 1 cause; it must be closed. Two s3control Access Grants behavioral checks fail before any s3control operation reaches the emulator. NOTE: the open issue 20261116T222947Z-s3control-the-account-id-host-prefix-every-operation.md describes the same front-door defect but does NOT carry the replay keys of these two checks (they are absent from its Issue-Trace-Ids / Issue-Key list), so they are not covered by it and are filed here; fixing that issue's front door should close this one, and these two check ids must be re-replayed to confirm.

Cause 1 of 1: the emulator serves/announces no address for the account-id-prefixed s3control host that the API model mandates, so a compliant SDK request for any account-scoped Access Grants operation is never delivered.

AWS: Smithy (com.amazonaws.s3control#AWSS3ControlServiceV20180820, restXml, endpointPrefix 's3-control', sigv4Name 's3'): every account-scoped operation carries @endpoint(hostPrefix: "{AccountId}.") and binds AccountId as both @httpHeader("x-amz-account-id") and @hostLabel (target AccountId, pattern ^\d{12}$). Confirmed on the operations these checks drive: GetAccessGrantsInstance (GET /v20180820/accessgrantsinstance, endpoint.hostPrefix "{AccountId}."), CreateAccessGrant (POST /v20180820/accessgrantsinstance/grant, endpoint.hostPrefix "{AccountId}."), ListCallerAccessGrants (GET /v20180820/accessgrantsinstance/caller/grants, endpoint.hostPrefix "{AccountId}."). An AWS SDK therefore prepends the caller's 12-digit account id and a dot to the resolved endpoint authority for every such call: against real AWS the request goes to <account-id>.s3-control.<region>.amazonaws.com, and against a custom endpoint authority it goes to <account-id>.<that authority>, where AWS answers with the operation's modeled 200 body or its modeled refusal. The '<12-digit account id>.' segment is fixed only in its position; its value comes from the request's AccountId member.

Emulator: the emulator offers only the bare endpoint authority it is reached on. When the SDK applies the modeled host prefix, the address is refused before any HTTP request is made: 'CapabilityNotOffered: the target serves no address for <account-id>.<endpoint-host>' / simparity.egress.EgressRefused: "egress refused: '<account-id>.<endpoint-host>' is not the endpoint under test (<endpoint-host>); an emulator run may reach only the emulator". No HTTP status, no error code and no body is produced — the emulator announces no address for the host its own API contract requires clients to use. (In this run the host was 000000000000.127.0.0.1; the account id and the loopback authority are per-environment values, the requirement is that <AccountId>.<served authority> is served, not those literals.)

Why: every SDK/CLI client of s3control Access Grants is unusable against the emulator. boto3, the AWS CLI and all other SDKs apply the modeled hostPrefix unconditionally, so a client gets an address-resolution/connection failure instead of a response. The behavior each check is asserting is consequently unverifiable: access-grant-tag-key-over-128-chars-rejected expects CreateAccessGrant with a 129-character tag key to be refused with code 'InvalidRequest' and message 'Invalid Request' (fixed text for this error class; no request-derived values) while the same request with a 128-character key succeeds and the grant reads back that full key; list-caller-access-grants-scope-without-s3-scheme-rejected expects ListCallerAccessGrants to refuse a GrantScope lacking the 's3://' scheme. Neither assertion can even be reached today.

Fix: the emulator's HTTP front door — the set of hostnames/authorities it announces it serves, and its host-based request dispatch — must accept and route the modeled '{AccountId}.' host prefix for the s3control endpoint, validating the label against the x-amz-account-id header and the AccountId @hostLabel pattern ^\d{12}$, and land such requests on the same s3control Access Grants handlers that a bare-authority request reaches. Once reachable, the Access Grants tag-key length validation and the GrantScope scheme validation in those operations' input validation must be re-checked.

Traces: s3control.access-grant-tag-key-over-128-chars-rejected (refused on the first call, GetAccessGrantsInstance) and s3control.list-caller-access-grants-scope-without-s3-scheme-rejected (same refusal), both with the identical pre-request EgressRefused on <account-id>.<endpoint-host>.

## Evidence
Behavioral suite: 0/62 passed (0.0%); s3control 0/39. The two checks not already owned by an open issue both report the same pre-request failure:

  #### [mismatch] s3control.access-grant-tag-key-over-128-chars-rejected
  Error: CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1
    File "egress.py", line 417, in resolve -> refuse(...)
    File "egress.py", line 317, in refuse -> raise EgressRefused(
    simparity.egress.EgressRefused: egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on

  #### [mismatch] s3control.list-caller-access-grants-scope-without-s3-scheme-rejected
  Error: CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1
    (identical EgressRefused trace)

Expected: the SDK call reaches the emulator. Per the model, botocore resolves the host for each of these operations as '<AccountId>.' + the endpoint authority (GetAccessGrantsInstance, CreateAccessGrant and ListCallerAccessGrants all carry endpoint.hostPrefix "{AccountId}."; AccountId is @hostLabel with pattern ^\d{12}$), and that host answers. Specifically, access-grant-tag-key-over-128-chars-rejected expects CreateAccessGrant with Tags=[{Key: <129 chars>, Value: 'bound'}] to be refused with Error.Code 'InvalidRequest' and Error.Message 'Invalid Request' and to leave no grant in the scope, then the same call with a 128-character key to return 200 with an AccessGrantId matching ^[a-zA-Z0-9-]{1,64}$, an AccessGrantArn of the form arn:aws:s3:<region>:<account-id>:access-grants/default/grant/<grant-id> and the 128-character tag key readable via ListTagsForResource.

Actual: nothing is served on the host-prefixed address, so the call fails at address resolution — no HTTP status, no error code, no body. The account id (000000000000) and authority (127.0.0.1) in the message are per-run values; the requirement is that the served authority prefixed with '<12-digit account id>.' is served and routed.

These two check ids do not appear in the Issue-Trace-Ids or Issue-Key lines of the open issue 20261116T222947Z-s3control-the-account-id-host-prefix-every-operation.md, which is why the replay reports them as unowned.

## Steps to Reproduce
1. Clone the repo and boot the emulator; confirm the s3control endpoint answers on the bare authority (e.g. GET /v20180820/accessgrantsinstance with header x-amz-account-id: <12-digit account id>).
2. With boto3, create an s3control client against the emulator's endpoint and call any account-scoped Access Grants operation, e.g. s3control.get_access_grants_instance(AccountId=<account id>), s3control.create_access_grant(...) or s3control.list_caller_access_grants(AccountId=<account id>, GrantScope='s3://<bucket>/').
3. Observe that botocore applies the modeled @endpoint(hostPrefix "{AccountId}.") and addresses '<account id>.<emulator authority>'; the request never reaches the emulator — under the harness it is refused with 'CapabilityNotOffered: the target serves no address for <account id>.<authority>' and simparity.egress.EgressRefused.
4. After the fix, the same call must be routed to the s3control handlers (host prefix accepted, validated against x-amz-account-id and the ^\d{12}$ label pattern) and answer the operation's modeled response.
5. Then verify the two behaviors the checks assert: CreateAccessGrant with a 129-character tag key is refused with ('InvalidRequest', 'Invalid Request') and leaves no grant, while a 128-character key succeeds and round-trips through ListTagsForResource; and ListCallerAccessGrants refuses a GrantScope without the 's3://' scheme.
6. Re-replay s3control.access-grant-tag-key-over-128-chars-rejected and s3control.list-caller-access-grants-scope-without-s3-scheme-rejected.
