Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__s3__s3control.batch-update-encryption-rekeys-listed-objects-and-rejects-an-alias-key-arn
Issue-Key: kms__s3__s3control.batch-update-encryption-rekeys-listed-objects-and-rejects-an-alias-key-arn|_run_job#21|EgressRefused|job_id = s3c.create_job(**request())["JobId"]
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.s3#AmazonS3 com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: 44ecfae3a6eb01d713005d3cb4d3f468073a72cd

# kms__s3__s3control: the modeled s3control {AccountId}. host prefix is unserved, so the Batch Operations rekey check never reaches the emulator (1 cause)

> _Note: this issue was identified against the code base at commit `44ecfae3a6eb01d713005d3cb4d3f468073a72cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateJob

## Description
This bundle has 1 cause; it must be closed. NOTE: several open issues describe the same front-door defect under OTHER service tokens (e.g. 20261116T222947Z-s3control-the-account-id-host-prefix-every-operation.md, 20261116T230421Z-emr-glue-s3-the-account-id-prefixed-s3control.md); none carries the replay key of this check, so it is not covered by them and is filed here. Fixing that front door should close this one, and this check id must be re-replayed to confirm.

Cause 1 of 1: the emulator announces/serves no address for the account-id-prefixed s3control host that the API model mandates, so the S3 Batch Operations calls this cross-service rekey check makes are never delivered. Failing check id: kms__s3__s3control.batch-update-encryption-rekeys-listed-objects-and-rejects-an-alias-key-arn.

AWS: Smithy (com.amazonaws.s3control#AWSS3ControlServiceV20180820, restXml, endpointPrefix 's3-control', sigv4Name 's3'): every account-scoped s3control operation carries @endpoint(hostPrefix: "{AccountId}.") and binds AccountId as BOTH @httpHeader("x-amz-account-id") and @hostLabel, target AccountId with pattern ^\d{12}$. Verified on the Batch Operations path this check drives — DescribeJob (GET /v20180820/jobs/{JobId}, endpoint.hostPrefix "{AccountId}.", modeled errors BadRequestException, NotFoundException, TooManyRequestsException, InternalServiceException) and CreateJob, which carries the same host prefix. An AWS SDK therefore prepends the request's 12-digit AccountId and a dot to the resolved endpoint authority: against real AWS the request goes to <account-id>.s3-control.<region>.amazonaws.com, and against a custom endpoint authority to <account-id>.<that authority>, where AWS answers the operation's modeled 200 body or its modeled refusal. The '<12-digit account id>.' segment is fixed only in its POSITION; its value comes from the request's AccountId member.

Emulator: the emulator offers only the bare endpoint authority it is reached on. When the SDK applies the modeled host prefix, the address is refused before any HTTP request is made: 'CapabilityNotOffered: the target serves no address for <account-id>.<endpoint-host>' / simparity.egress.EgressRefused: "egress refused: '<account-id>.<endpoint-host>' is not the endpoint under test (<endpoint-host>); an emulator run may reach only the emulator". No HTTP status, no error code and no body is produced. (In this run the host was 000000000000.127.0.0.1; the account id and the loopback authority are per-environment values — the requirement is that <AccountId>.<served authority> is served and routed, not those literals.)

Why: no client can run an S3 Batch Operations job against the emulator — CreateJob/DescribeJob fail at address resolution rather than returning a response — so the whole KMS/S3/S3-Control rekey workflow is unusable. The behaviors under test are unreachable: that an S3ReplicateObject/encryption-update batch job rekeys exactly the objects named in the manifest and leaves unlisted objects on their original key, and that a job whose target KMS key is given as an ALIAS ARN (arn:<partition>:kms:<region>:<account-id>:alias/<name>) rather than a key ARN (arn:<partition>:kms:<region>:<account-id>:key/<uuid>) is refused.

Fix: the emulator's HTTP front door — the set of authorities it announces it serves and its host-based request dispatch — must accept and route the modeled '{AccountId}.' host prefix for the s3control endpoint, validate the label against the x-amz-account-id header and the AccountId @hostLabel pattern ^\d{12}$, and land such requests on the same s3control Batch Operations handlers a bare-authority request reaches. Only then can CreateJob's KMS key-ARN validation and the job's rekey execution/settlement be exercised.

Traces: kms__s3__s3control.batch-update-encryption-rekeys-listed-objects-and-rejects-an-alias-key-arn, refused on its first account-scoped s3control call with the pre-request EgressRefused on <account-id>.<endpoint-host>.

## Evidence
Behavioral suite: 1/88 passed (1.1%); kms__s3__s3control 0/1.

  #### [mismatch] kms__s3__s3control.batch-update-encryption-rekeys-listed-objects-and-rejects-an-alias-key-arn
  Error: CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1
    File "egress.py", line 417, in resolve -> refuse(
    File "egress.py", line 317, in refuse -> raise EgressRefused(
    simparity.egress.EgressRefused: egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on

Expected: botocore resolves the s3control host as '<AccountId>.' + the endpoint authority (CreateJob and DescribeJob both carry endpoint.hostPrefix "{AccountId}."; AccountId is @hostLabel with pattern ^\d{12}$), that host answers, CreateJob returns a JobId matching ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$, DescribeJob settles the job through its modeled states to 'Complete', the two manifest-listed objects are rekeyed to the target KMS key ARN (arn:<partition>:kms:<region>:<account-id>:key/<uuid>) while the unlisted object keeps its original key, and a CreateJob whose target key is an ALIAS ARN is refused.

Actual: nothing is served on the host-prefixed address, so the call fails at address resolution — no HTTP status, no error code, no body. The account id (000000000000) and the authority (127.0.0.1) in the message are per-run values.

This check id does not appear in the Issue-Trace-Ids / Issue-Key lines of any open s3control front-door issue, which is why the replay reports it as unowned.

## Steps to Reproduce
1. Clone the repo and boot the emulator; confirm the s3control endpoint answers on the BARE authority (e.g. GET /v20180820/jobs with header x-amz-account-id: <12-digit account id>).
2. With boto3, create an s3control client against the emulator's endpoint and call s3control.create_job(AccountId=<account id>, ...) or s3control.describe_job(AccountId=<account id>, JobId=<job id>).
3. Observe that botocore applies the modeled @endpoint(hostPrefix "{AccountId}.") and addresses '<account id>.<emulator authority>'; the request never reaches the emulator — under the harness it is refused with 'CapabilityNotOffered: the target serves no address for <account id>.<authority>' and simparity.egress.EgressRefused.
4. Fix the front door: accept and route '<12-digit account id>.<served authority>' to the same s3control handlers, validating the host label against the x-amz-account-id header and the ^\d{12}$ pattern.
5. Then verify the behavior under test: a Batch Operations encryption-update job rekeys exactly the manifest-listed objects to the target KMS key and leaves unlisted objects on their original key, and a job whose target KMS key is supplied as an alias ARN instead of a key ARN is refused.
6. Re-replay kms__s3__s3control.batch-update-encryption-rekeys-listed-objects-and-rejects-an-alias-key-arn.
