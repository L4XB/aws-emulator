Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__personalize.batch-segment-job-name-off-pattern-rejected iam__personalize.batch-segment-job-user-arn-as-role-rejected personalize__s3.batch-segment-job-input-path-outside-s3-scheme-rejected personalize__s3.batch-segment-job-num-results-above-five-million-rejected personalize__s3.batch-segment-job-output-path-over-256-chars-rejected personalize__s3.batch-segment-job-role-arn-naming-bucket-rejected personalize__s3.batch-segment-job-solution-version-arn-naming-bucket-rejected
Issue-Key: iam__personalize.batch-segment-job-name-off-pattern-rejected|run#13|AssertionError|assert got == (
Issue-Key: iam__personalize.batch-segment-job-user-arn-as-role-rejected|run#20|AssertionError|assert got == (
Issue-Key: personalize__s3.batch-segment-job-input-path-outside-s3-scheme-rejected|run#27|AssertionError|assert control == (
Issue-Key: personalize__s3.batch-segment-job-num-results-above-five-million-rejected|run#30|AssertionError|assert over == expected_over, (
Issue-Key: personalize__s3.batch-segment-job-output-path-over-256-chars-rejected|run#31|AssertionError|assert control == (
Issue-Key: personalize__s3.batch-segment-job-role-arn-naming-bucket-rejected|run#28|AssertionError|assert control == (
Issue-Key: personalize__s3.batch-segment-job-solution-version-arn-naming-bucket-rejected|run#28|AssertionError|assert control == (
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.personalize#AmazonPersonalize com.amazonaws.s3#AmazonS3
Issue-Commit: f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6

# Implement personalize CreateBatchSegmentJob: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBatchSegmentJob

## Description
`CreateBatchSegmentJob` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/create_batch_segment_job.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

7 recorded unit(s) fail on their `CreateBatchSegmentJob` call, so each one unblocks only when `CreateBatchSegmentJob` works: `iam__personalize.batch-segment-job-name-off-pattern-rejected`, `iam__personalize.batch-segment-job-user-arn-as-role-rejected`, `personalize__s3.batch-segment-job-input-path-outside-s3-scheme-rejected`, `personalize__s3.batch-segment-job-num-results-above-five-million-rejected`, `personalize__s3.batch-segment-job-output-path-over-256-chars-rejected`, `personalize__s3.batch-segment-job-role-arn-naming-bucket-rejected`, `personalize__s3.batch-segment-job-solution-version-arn-naming-bucket-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/create_batch_segment_job.rs`. Replaying the corpus, the emulator refused the `CreateBatchSegmentJob` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_iam__personalize_batch_segment_job_name_off_pattern_rejected.py", line 99, in run
    assert got == (
           ^^^^^^^^
AssertionError: a legal jobName was answered ('NotImplemented', 'operation CreateBatchSegmentJob is scaffolded but not implemented in this emulator'), expected the missing solution version

## Steps to Reproduce
Boot the personalize emulator
Call CreateBatchSegmentJob and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
