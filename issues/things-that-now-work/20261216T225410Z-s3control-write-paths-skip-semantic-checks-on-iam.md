Issue-Source: trace-sweep-divergence
Issue-Trace: s3control-create-access-grants-location-role-arn-of-2049-characters-refused
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3control-create-access-grants-location-role-arn-of-2049-characters-refused s3control-put-access-point-scope-account-id-pattern-edge s3control-put-access-point-scope-name-length-edge
Issue-Shape-Id: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Key: s3control|CreateAccessGrantsLocation|4xx->2xx|$.ErrorResponse
Issue-Key: s3control|CreateAccessGrantsLocation|4xx->2xx|status
Issue-Key: s3control|PutAccessPointScope|4xx->4xx|$.ErrorResponse.Error.AccountId
Issue-Key: s3control|PutAccessPointScope|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: s3control|PutAccessPointScope|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: s3control|PutAccessPointScope|4xx->4xx|status
Issue-Key: s3control|PutAccessPointScope|4xx->4xx|$.ErrorResponse.Error.AccessPointName
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: 5992addd8e58f0c1865e43f00a9b3719b3ebfefa

# s3control write paths skip semantic checks on IAM role, account id and access-point name

> _Note: this issue was identified against the code base at commit `5992addd8e58f0c1865e43f00a9b3719b3ebfefa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAccessGrantsLocation

## Description
Three s3control write paths resolve their request against the wrong stage: a role ARN that satisfies its syntax but names no assumable role is accepted outright, a malformed account id is answered as an authorization failure instead of a bad request, and an access-point name that is syntactically within range is refused at URI-parse time instead of reported absent. This bundle collects 3 causes.

Cause 1 of 3: CreateAccessGrantsLocation accepts an IAM role ARN that cannot be resolved.
AWS: Smithy: CreateAccessGrantsLocation.IAMRoleArn @required @length(min 1, max 2048) @pattern ^arn:[^:]+:iam::\d{12}:role/; the service models no errors, so the error contract is recorded behavior only. Recording: 400 with Code `InvalidIamRole`, Message "The specified IAM Role is invalid" (fixed text) and an `<IamRoleArn>` member carrying the role ARN from the request — AWS validates that the named role exists and is assumable by S3 Access Grants before creating the location.
Emulator: 200 — the location is created and an AccessGrantsLocationId returned, with no error body at all.
Why: the request is a write, so the divergence is not just a message: a client gets a location it believes is usable, and every later grant against it fails at use time instead of at create time. Operators writing least-privilege setup scripts lose the create-time guard entirely.
Fix: CreateAccessGrantsLocation's handler — resolve IAMRoleArn against IAM state and refuse with InvalidIamRole (carrying its IamRoleArn member) before the location is stored.
Traces: s3control-create-access-grants-location-role-arn-of-2049-characters-refused#task#4

Cause 2 of 3: PutAccessPointScope with an account id of 13 digits is answered AccessDenied instead of InvalidRequest.
AWS: Smithy: PutAccessPointScope.AccountId -> AccountId @httpHeader("x-amz-account-id") @hostLabel @required @pattern ^\d{12}$. Recorded behavior only: 400, Code `InvalidRequest`, Message "Request invalid" (fixed text), and an `<AccountId>` member carrying the CALLER's authenticated 12-digit account — not the malformed value from the request. A value that is not 12 digits is a malformed request, evaluated before authorization.
Emulator: 403, Code `AccessDenied`, Message "Access Denied", with `<AccountId>` echoing the malformed 13-digit value from the request.
Why: the status class is wrong (400 vs 403), so a client retries/escalates credentials for what is actually an unfixable malformed field, and the AccountId it is told about is its own input rather than the account the service resolved.
Fix: PutAccessPointScope's account-id handling — validate the x-amz-account-id / host label shape ahead of the authorization check, and populate the error's AccountId from the resolved caller.
Traces: s3control-put-access-point-scope-account-id-pattern-edge#task#4 (cluster also covers task#5)

Cause 3 of 3: PutAccessPointScope with a long access-point name is refused InvalidURI instead of reported absent.
AWS: Smithy: PutAccessPointScope uri PUT /v20180820/accesspoint/{Name}/scope, Name @httpLabel @length(min 3, max 255). Recorded behavior only: the name is within the modeled range, so AWS parses the URI, finds no such access point and answers 404 with Code `NoSuchAccessPoint`, Message "The specified accesspoint does not exist" (fixed text), plus an `<AccountId>` member (the caller's account) and an `<AccessPointName>` member (the name from the request path).
Emulator: 400, Code `InvalidURI`, Message "Couldn't parse the specified URI.", with neither AccountId nor AccessPointName.
Why: the inverse of the InvalidURI bundle — here the emulator refuses to parse a name AWS accepts, so a client probing for an access point's existence gets a malformed-request error instead of a clean 404 and cannot take its create-if-absent branch.
Fix: PutAccessPointScope's path handling — accept names up to the modeled 255-character maximum and fall through to the access-point state lookup, returning NoSuchAccessPoint with both members.
Traces: s3control-put-access-point-scope-name-length-edge#task#5 (cluster also covers task#6)

Related open issue, which covers scope ENFORCEMENT and not these three: 20261215T150054Z-s3control-a-directory-bucket-access-point-s-scope.md.

## Evidence
Replay of trace set simparity-wire-aws-v1, 3 clusters, all service=s3control.
1) s3control-create-access-grants-location-role-arn-of-2049-characters-refused#task#4: expected 400 with {'Error': {'Code': 'InvalidIamRole', 'Message': 'The specified IAM Role is invalid', 'IamRoleArn': '<role arn from the request>'}}; got 200 with no error body — the location was created.
2) s3control-put-access-point-scope-account-id-pattern-edge#task#4 (also task#5): expected 400 Code 'InvalidRequest' / Message 'Request invalid' / AccountId '<caller's 12-digit account>'; got 403 Code 'AccessDenied' / Message 'Access Denied' / AccountId '<the 13-digit value submitted>'.
3) s3control-put-access-point-scope-name-length-edge#task#5 (also task#6): expected 404 Code 'NoSuchAccessPoint' / Message 'The specified accesspoint does not exist' / AccountId + AccessPointName members present; got 400 Code 'InvalidURI' / Message "Couldn't parse the specified URI." / both members absent.

## Steps to Reproduce
1. Boot the emulator and replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Fixture s3control-create-access-grants-location-role-arn-of-2049-characters-refused, step task#4: POST /v20180820/accessgrantsinstance/location with a syntactically valid IAMRoleArn (<=2048 bytes) naming a role that does not exist. Observe 200 instead of 400 InvalidIamRole.
3. Fixture s3control-put-access-point-scope-account-id-pattern-edge, step task#4: PUT /v20180820/accesspoint/<name>/scope with x-amz-account-id set to a 13-digit value. Observe 403 AccessDenied instead of 400 InvalidRequest.
4. Fixture s3control-put-access-point-scope-name-length-edge, step task#5: PUT /v20180820/accesspoint/<name of up to 255 characters>/scope for an access point that does not exist. Observe 400 InvalidURI instead of 404 NoSuchAccessPoint.
