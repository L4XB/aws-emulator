Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connecthealth__s3.coding-job-by-caller-without-bucket-access-rejected connecthealth__s3.coding-job-to-absent-output-bucket-rejected
Issue-Key: connecthealth__s3.coding-job-by-caller-without-bucket-access-rejected|_s3_refusal#32|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Key: connecthealth__s3.coding-job-to-absent-output-bucket-rejected|_error#20|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Finder-Service: com.amazonaws.connecthealth#ConnectHealth
Issue-Trace-Services: com.amazonaws.connecthealth#ConnectHealth com.amazonaws.s3#AmazonS3
Issue-Commit: 211a6fe179b06df9efcc60435564116012632338

# connecthealth StartMedicalCodingJob: 2 net-new causes — a caller with no S3 write access and an output bucket that does not exist are both accepted instead of refused

> _Note: this issue was identified against the code base at commit `211a6fe179b06df9efcc60435564116012632338`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartMedicalCodingJob

## Description
Two independent root causes in how StartMedicalCodingJob validates the S3 output path it is handed. Each is a separate defect and EACH must be closed before this issue is submitted.

Cause 1 of 2: a caller holding no S3 permission on the output bucket is accepted.
AWS: Smithy: StartMedicalCodingJob input outputDataConfig -> MedicalCodingOutputDataConfig @required; errors include AccessDeniedException @httpError 401; success code 200. The model states no authorization rule for the output location, so the refusal is recorded behavior only. Recorded: a caller whose identity policy grants the health-agent actions on the domain but NO s3 action on the bucket named by outputDataConfig.s3OutputPath is refused with error code AccessDeniedException and the FIXED message "Access denied to write S3 resource." — no variable parts. Nothing is written under the requested prefix. Granting the same caller the bucket access and re-sending the IDENTICAL request (same clientToken) then starts a job that reaches SUCCEEDED and writes <prefix>/<jobId>/medical-codes.json.
Emulator: answers HTTP 200 for the unprivileged caller, minting a jobArn/jobId/creationTime — the caller's write access to the output bucket is never evaluated.
Why: the service accepts work it cannot deliver on behalf of a principal that is denied the destination, so a caller with a deliberately narrow policy is told the job started and later finds no results, instead of the synchronous AccessDeniedException; least-privilege enforcement that tests assert against is absent.
Fix: StartMedicalCodingJob's pre-flight validation of outputDataConfig (services/service-com-amazonaws-connecthealth-connecthealth/src/ops/start_medical_coding_job.rs, before any id is minted) must check the CALLER's write access to the bucket in s3OutputPath and refuse with the modelled AccessDeniedException carrying that fixed sentence.
Traces: connecthealth__s3.coding-job-by-caller-without-bucket-access-rejected.

Cause 2 of 2: an output bucket that has never been created is accepted.
AWS: recorded behavior only (the model constrains s3OutputPath only as an S3 URI). Recorded: a request whose s3OutputPath names a bucket that does not exist is refused with HTTP 400, error code ValidationException and the FIXED message "S3 resource not found." — no variable parts; the bucket name is NOT echoed. No job is created. Creating that bucket and re-sending the identical request then starts a job that reaches SUCCEEDED, with medicalCodingOutput.uri s3://<bucket>/codes/<jobId>/medical-codes.json.
Emulator: answers HTTP 200 with a minted jobArn/jobId for the absent bucket — the existence of the bucket named by s3OutputPath is never checked. This is a distinct cause from cause 1: it is resolution of the destination, not the caller's permission on it, and a permission check alone leaves it diverging.
Why: the job is accepted and persisted although its results can never be stored. A client polls a job that either never produces output or fails late, instead of being told at submit time that the destination does not exist, and the documented refuse/create-bucket/retry sequence cannot be exercised.
Fix: the same pre-flight validation of outputDataConfig in start_medical_coding_job.rs must resolve the bucket named by s3OutputPath and refuse an unresolvable one with the modelled ValidationException and that fixed sentence, before anything is minted.
Traces: connecthealth__s3.coding-job-to-absent-output-bucket-rejected.

Related open issues, none of which covers the above: 20261114T103624Z-connecthealth-3-net-new-causes-in-startpatientinsightsjob-clienttoken.md, 20261127T230030Z-connecthealth-3-net-new-causes-the-scribe-streaming.md. The resolved 20261217T113858Z-connecthealth-8-net-new-causes-refusals-of-invalid.md put StartMedicalCodingJob behind the SHAPE-level front door only; neither the caller's bucket access nor the bucket's existence is a shape constraint, and the emulator ACCEPTS both calls, so neither is a reopened refusal.

Note on service attribution: the suite lists these checks under the cross-service heading `connecthealth__s3`; the defects are in the connecthealth StartMedicalCodingJob path (connecthealth and s3 are both bootstrapped).

## Evidence
Behavioral replay of the connecthealth__s3 group (1/3 passed).

Cause 1 — connecthealth__s3.coding-job-by-caller-without-bucket-access-rejected. Two assumed roles differing only in their S3 statement on the output bucket; the privileged twin's identical request runs to SUCCEEDED and writes twin/<jobId>/medical-codes.json.
  Expected: ("AccessDeniedException", "Access denied to write S3 resource.") and nothing under the bare/ prefix.
  Actual: AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'jobArn': 'arn:aws:health-agent:<region>:<account>:domain/<domainId>/medical-coding-job/<jobId>', 'jobId': '<uuid>', 'creationTime': <ts>}

Cause 2 — connecthealth__s3.coding-job-to-absent-output-bucket-rejected. Positive control against an existing bucket succeeds; the break names a bucket that was never created (HeadBucket on it answers 404).
  Expected: ("ValidationException", "S3 resource not found.").
  Actual: AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'jobArn': 'arn:aws:health-agent:<region>:<account>:domain/<domainId>/medical-coding-job/<jobId>', 'jobId': '<uuid>', 'creationTime': <ts>}

(bucket names, role names, domain/job ids and timestamps are per-run values and are not part of the requirement.)

## Steps to Reproduce
Cause 1: create a bucket; CreateDomain; create two IAM roles whose policies both allow health-agent:StartMedicalCodingJob/GetMedicalCodingJob on the domain but only one of which allows s3 writes on the bucket; assume the bucket-less role and call StartMedicalCodingJob with outputDataConfig.s3OutputPath s3://<bucket>/bare/. Observe HTTP 200 with a minted jobId; expect AccessDeniedException "Access denied to write S3 resource." and no object under bare/. Then grant that role the same bucket access and re-send the identical request: it must start and reach SUCCEEDED.
Cause 2: CreateDomain; call StartMedicalCodingJob with outputDataConfig.s3OutputPath s3://<a bucket name never created>/codes/. Observe HTTP 200 with a minted jobId; expect ValidationException "S3 resource not found." and no job. Create that bucket and re-send the identical request: it must start, reach SUCCEEDED and report medicalCodingOutput.uri s3://<bucket>/codes/<jobId>/medical-codes.json.
