Issue-Source: trace-sweep-divergence
Issue-Trace: comprehend-dominant-language-job-stop-lifecycle
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehend-dominant-language-job-stop-lifecycle comprehend-entities-job-stop-lifecycle comprehend-kp-detection-job-start-stop-describe comprehend-pii-detection-job-start-stop-describe comprehend-sentiment-job-tag-stop-lifecycle comprehend-targeted-sentiment-job-stopped-before-completion
Issue-Shape-Id: com.amazonaws.comprehend#Comprehend_20171127
Issue-Key: comprehend|DescribeDominantLanguageDetectionJob|2xx->2xx|$.DominantLanguageDetectionJobProperties.EndTime
Issue-Key: comprehend|DescribeDominantLanguageDetectionJob|2xx->2xx|$.DominantLanguageDetectionJobProperties.OutputDataConfig.S3Uri
Issue-Key: comprehend|DescribeDominantLanguageDetectionJob|2xx->2xx|$.DominantLanguageDetectionJobProperties.SubmitTime
Issue-Key: comprehend|DescribeEntitiesDetectionJob|2xx->2xx|$.EntitiesDetectionJobProperties.EndTime
Issue-Key: comprehend|DescribeEntitiesDetectionJob|2xx->2xx|$.EntitiesDetectionJobProperties.OutputDataConfig.S3Uri
Issue-Key: comprehend|DescribeEntitiesDetectionJob|2xx->2xx|$.EntitiesDetectionJobProperties.SubmitTime
Issue-Key: comprehend|DescribeKeyPhrasesDetectionJob|2xx->2xx|$.KeyPhrasesDetectionJobProperties.EndTime
Issue-Key: comprehend|DescribeKeyPhrasesDetectionJob|2xx->2xx|$.KeyPhrasesDetectionJobProperties.OutputDataConfig.S3Uri
Issue-Key: comprehend|DescribeKeyPhrasesDetectionJob|2xx->2xx|$.KeyPhrasesDetectionJobProperties.SubmitTime
Issue-Key: comprehend|DescribePiiEntitiesDetectionJob|2xx->2xx|$.PiiEntitiesDetectionJobProperties.EndTime
Issue-Key: comprehend|DescribePiiEntitiesDetectionJob|2xx->2xx|$.PiiEntitiesDetectionJobProperties.OutputDataConfig.S3Uri
Issue-Key: comprehend|DescribePiiEntitiesDetectionJob|2xx->2xx|$.PiiEntitiesDetectionJobProperties.SubmitTime
Issue-Key: comprehend|DescribeSentimentDetectionJob|2xx->2xx|$.SentimentDetectionJobProperties.EndTime
Issue-Key: comprehend|DescribeSentimentDetectionJob|2xx->2xx|$.SentimentDetectionJobProperties.OutputDataConfig.S3Uri
Issue-Key: comprehend|DescribeSentimentDetectionJob|2xx->2xx|$.SentimentDetectionJobProperties.SubmitTime
Issue-Key: comprehend|DescribeTargetedSentimentDetectionJob|2xx->2xx|$.TargetedSentimentDetectionJobProperties.EndTime
Issue-Key: comprehend|DescribeTargetedSentimentDetectionJob|2xx->2xx|$.TargetedSentimentDetectionJobProperties.OutputDataConfig.S3Uri
Issue-Key: comprehend|DescribeTargetedSentimentDetectionJob|2xx->2xx|$.TargetedSentimentDetectionJobProperties.SubmitTime
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: 727b5a301510142e60bcd63296c59beb7559e257

# Comprehend Describe*DetectionJob reports the request's S3 prefix instead of the job's output file location

> _Note: this issue was identified against the code base at commit `727b5a301510142e60bcd63296c59beb7559e257`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDominantLanguageDetectionJob

## Description
SIX net-new root causes (six distinct divergence clusters, one per asynchronous analysis-job family) in the comprehend crate's job state/Describe* response builder. A fixer must close all SIX causes before submitting.

Shared fault: for every analysis-job family the emulator echoes back the OutputDataConfig.S3Uri exactly as it was supplied to the Start*DetectionJob call. AWS treats the supplied S3Uri as a PREFIX only: once the job reaches a terminal state the Describe*DetectionJob response reports the location of the job's own output inside a directory specific to that job. Smithy, OutputDataConfig$S3Uri documentation: "The location is used as the prefix for the actual location of the output file. When the ... job is finished, the service creates an output file in a directory specific to the job. The S3Uri field contains the location of the output file, called output.tar.gz" and "For a PII entity detection job, the output file is plain text, not a compressed archive." The reported value is therefore <supplied-prefix>/<account-id>-<job-type-code>-<job-id>/output/output.tar.gz for the archive-producing families, and the job's output DIRECTORY <supplied-prefix>/<account-id>-<job-type-code>-<job-id>/output/ for a PII entities job. The fixed parts of that template are the '/output/' segment, the 'output.tar.gz' file name and the per-family job-type code; the variable parts come from the request and from state: the supplied prefix (request), the account id of the caller, and the job id the emulator itself minted and already returns in JobId/JobArn. The concrete bucket names, account id and job ids quoted below are THIS recording's values and are NOT the requirement.

In all six clusters HTTP status is 200 as recorded, there is no error code or message, and every other member of the job properties - JobId, JobArn, JobName, JobStatus (STOPPED/COMPLETED as recorded), Message, InputDataConfig, DataAccessRoleArn, LanguageCode - matches. The SubmitTime/EndTime keys that appear in the same clusters are recorded as '<shaped-not-asserted>' (per-run clock values) and are NOT part of what this issue asks to change.

PRIOR ART: no open issue carries any of these six replay keys - replay reports owned_by EMPTY and stub_path EMPTY for all six steps. The open comprehend issues (e.g. 20261209T045453Z-comprehend-annotation-spans-pos-tags-and-targeted-sentiment.md, 20261205T230044Z-comprehend-single-document-and-batch-inference-confidence-scores.md) are about synchronous inference content, not about job output locations, and do not cover these clusters.

Cause 1 of 6: DescribeDominantLanguageDetectionJob reports the supplied prefix as the output location. Fixture comprehend-dominant-language-job-stop-lifecycle, step task#7.
  AWS: Smithy: DescribeDominantLanguageDetectionJob(JobId required @length 1..32) -> DominantLanguageDetectionJobProperties{JobId, JobArn, JobName, JobStatus, Message, SubmitTime, EndTime, InputDataConfig, OutputDataConfig, DataAccessRoleArn, ...}; errors InvalidRequestException (400), JobNotFoundException (404), TooManyRequestsException (429), InternalServerException (500). OutputDataConfig$S3Uri is documented as a prefix that the service replaces with the job-specific output file path, '<prefix>/<account>-LANGUAGE-<job-id>/output/output.tar.gz' for this family.
  Emulator: $.DominantLanguageDetectionJobProperties.OutputDataConfig.S3Uri comes back as the bare submitted prefix ('s3://<bucket>/out/'), with no '<account>-LANGUAGE-<job-id>/output/output.tar.gz' suffix, while JobStatus and every other property match.
  Why: a client reads S3Uri from the Describe response and then GETs that object (or untars it) to collect the job's results. On AWS it names a concrete output.tar.gz; on the emulator it names a directory prefix, so the fetch fails or silently reads some unrelated key, and nothing in the response signals it - this is the one member a results-collection pipeline depends on.
  Fix: the DescribeDominantLanguageDetectionJob handler's job-properties projection in the comprehend crate (and the job state that records the output location when a job is created/terminates) - store and report the job-specific output path derived from the submitted prefix, the caller's account id and the minted job id, instead of echoing the request's S3Uri.
  Traces: comprehend-dominant-language-job-stop-lifecycle#task#7.

Cause 2 of 6: DescribeEntitiesDetectionJob reports the supplied prefix as the output location. Fixture comprehend-entities-job-stop-lifecycle, step task#7.
  AWS: Smithy: DescribeEntitiesDetectionJob(JobId required) -> EntitiesDetectionJobProperties with the same OutputDataConfig contract; job-type code for this family is 'NER', so the reported value is '<prefix>/<account>-NER-<job-id>/output/output.tar.gz'.
  Emulator: $.EntitiesDetectionJobProperties.OutputDataConfig.S3Uri is the submitted prefix ('s3://<bucket>/out/') with the whole job-specific suffix missing; all other job properties match.
  Why: same as cause 1 - the entity results archive cannot be located from the response.
  Fix: the DescribeEntitiesDetectionJob job-properties projection / job state in the comprehend crate.
  Traces: comprehend-entities-job-stop-lifecycle#task#7.

Cause 3 of 6: DescribeKeyPhrasesDetectionJob reports the supplied prefix as the output location. Fixture comprehend-kp-detection-job-start-stop-describe, step task#7.
  AWS: Smithy: DescribeKeyPhrasesDetectionJob(JobId required) -> KeyPhrasesDetectionJobProperties; job-type code 'KP', reported value '<prefix>/<account>-KP-<job-id>/output/output.tar.gz'.
  Emulator: $.KeyPhrasesDetectionJobProperties.OutputDataConfig.S3Uri is the submitted prefix ('s3://<bucket>/output/') only.
  Why: same as cause 1.
  Fix: the DescribeKeyPhrasesDetectionJob job-properties projection / job state in the comprehend crate.
  Traces: comprehend-kp-detection-job-start-stop-describe#task#7.

Cause 4 of 6: DescribePiiEntitiesDetectionJob reports the supplied prefix instead of the job's output DIRECTORY. Fixture comprehend-pii-detection-job-start-stop-describe, step task#7.
  AWS: Smithy: DescribePiiEntitiesDetectionJob(JobId required) -> PiiEntitiesDetectionJobProperties{..., OutputDataConfig: PiiOutputDataConfig, RedactionConfig, Mode, ...}. The S3Uri documentation states that for a PII entity detection job the output is plain text rather than a compressed archive and the output file name mirrors the input file name, so the reported S3Uri is the job's output DIRECTORY '<prefix>/<account>-PII-<job-id>/output/' and must NOT end in output.tar.gz - the PII family is the reason this cause is distinct from causes 1-3 and 5-6.
  Emulator: $.PiiEntitiesDetectionJobProperties.OutputDataConfig.S3Uri is the submitted prefix ('s3://<bucket>/output/'), missing the '<account>-PII-<job-id>/output/' directory segment.
  Why: redaction pipelines list the reported directory to pick up the per-input .out files; pointing at the submitted prefix lists the wrong (often shared) location, so a run either finds nothing or picks up another job's files.
  Fix: the DescribePiiEntitiesDetectionJob job-properties projection / job state in the comprehend crate, with the PII form of the path (directory, no archive file name).
  Traces: comprehend-pii-detection-job-start-stop-describe#task#7.

Cause 5 of 6: DescribeSentimentDetectionJob reports the supplied prefix as the output location. Fixture comprehend-sentiment-job-tag-stop-lifecycle, step task#13.
  AWS: Smithy: DescribeSentimentDetectionJob(JobId required @length 1..32 pattern '^([\\p{L}\\p{Z}\\p{N}_.:/=+\\-%@]*)$') -> SentimentDetectionJobProperties; errors InvalidRequestException (400), JobNotFoundException (404), TooManyRequestsException (429), InternalServerException (500). Job-type code 'SENTIMENT', reported value '<prefix>/<account>-SENTIMENT-<job-id>/output/output.tar.gz'.
  Emulator: $.SentimentDetectionJobProperties.OutputDataConfig.S3Uri is the submitted prefix ('s3://<bucket>/output/') only.
  Why: same as cause 1.
  Fix: the DescribeSentimentDetectionJob job-properties projection / job state in the comprehend crate.
  Traces: comprehend-sentiment-job-tag-stop-lifecycle#task#13.

Cause 6 of 6: DescribeTargetedSentimentDetectionJob reports the supplied prefix as the output location, including for a job stopped before completion. Fixture comprehend-targeted-sentiment-job-stopped-before-completion, step task#7.
  AWS: Smithy: DescribeTargetedSentimentDetectionJob(JobId required) -> TargetedSentimentDetectionJobProperties; job-type code 'TS', reported value '<prefix>/<account>-TS-<job-id>/output/output.tar.gz'. The recording shows the job-specific path is reported even when the job was STOPPED rather than COMPLETED, so the output location is a property of the job, not of its outcome.
  Emulator: $.TargetedSentimentDetectionJobProperties.OutputDataConfig.S3Uri is the submitted prefix ('s3://<bucket>/results/') only, while JobStatus (STOPPED) and the rest of the properties match.
  Why: same as cause 1, and additionally a client that inspects a stopped job's output location to decide whether partial output exists gets the prefix back and cannot tell.
  Fix: the DescribeTargetedSentimentDetectionJob job-properties projection / job state in the comprehend crate; set the output location when the job is created so it is reported in every terminal state.
  Traces: comprehend-targeted-sentiment-job-stopped-before-completion#task#7.

## Evidence
All six clusters: expected HTTP 200, got HTTP 200; verdict 'mismatch'; no error code or message involved; stub_path EMPTY and owned_by EMPTY for every cluster; affected_count 1 each. Cluster keys are service=comprehend|<operation>|status=200->200|keys=...OutputDataConfig.S3Uri (plus the non-asserted SubmitTime/EndTime).

Cause 1 - comprehend-dominant-language-job-stop-lifecycle#task#7, DescribeDominantLanguageDetectionJob:
  $.DominantLanguageDetectionJobProperties.OutputDataConfig.S3Uri: expected 's3://sim2real-probe-cmp-dl-9b1dfe5a087f/out/000000000000-LANGUAGE-12d23cbb38692956f5c5c45d7c24bdee/output/output.tar.gz', got 's3://sim2real-probe-cmp-dl-9b1dfe5a087f/out/'
  (same cluster also lists $.DominantLanguageDetectionJobProperties.EndTime and .SubmitTime, both expected '<shaped-not-asserted>' - per-run clock values, not a requirement)

Cause 2 - comprehend-entities-job-stop-lifecycle#task#7, DescribeEntitiesDetectionJob:
  $.EntitiesDetectionJobProperties.OutputDataConfig.S3Uri: expected 's3://sim2real-probe-cmp-ent-24bb205e9904/out/000000000000-NER-b35343a65acbfdf67802b77007cc118e/output/output.tar.gz', got 's3://sim2real-probe-cmp-ent-24bb205e9904/out/'

Cause 3 - comprehend-kp-detection-job-start-stop-describe#task#7, DescribeKeyPhrasesDetectionJob:
  $.KeyPhrasesDetectionJobProperties.OutputDataConfig.S3Uri: expected 's3://sim2real-probe-cmpkpjob-a60a4b0a8a/output/000000000000-KP-d4dee2814bb3f906663a4a770a5722ef/output/output.tar.gz', got 's3://sim2real-probe-cmpkpjob-a60a4b0a8a/output/'

Cause 4 - comprehend-pii-detection-job-start-stop-describe#task#7, DescribePiiEntitiesDetectionJob (note: NO output.tar.gz in the expected value - PII output is plain text):
  $.PiiEntitiesDetectionJobProperties.OutputDataConfig.S3Uri: expected 's3://sim2real-probe-cmppiijob-11ea2ede5b/output/000000000000-PII-18bc36f67f41abedf628f589a4fb71ca/output/', got 's3://sim2real-probe-cmppiijob-11ea2ede5b/output/'

Cause 5 - comprehend-sentiment-job-tag-stop-lifecycle#task#13, DescribeSentimentDetectionJob:
  $.SentimentDetectionJobProperties.OutputDataConfig.S3Uri: expected 's3://sim2real-probe-cmp-sent-a628a08a805c/output/000000000000-SENTIMENT-a2958a71b3367a32d8b78d883d0ae121/output/output.tar.gz', got 's3://sim2real-probe-cmp-sent-a628a08a805c/output/'

Cause 6 - comprehend-targeted-sentiment-job-stopped-before-completion#task#7, DescribeTargetedSentimentDetectionJob:
  $.TargetedSentimentDetectionJobProperties.OutputDataConfig.S3Uri: expected 's3://sim2real-probe-tsent-2e8417dc/results/000000000000-TS-625b136a9f465de6ad13feeacd61aaa7/output/output.tar.gz', got 's3://sim2real-probe-tsent-2e8417dc/results/'

Signature across the bundle: in every family the returned value is BYTE-FOR-BYTE the S3Uri that the fixture's Start*DetectionJob call supplied, i.e. the response echoes the request member, while the recording always carries the extra '<account-id>-<job-type-code>-<job-id>/output/[output.tar.gz]' segment built from the account and the job id the emulator itself already reports in JobId/JobArn. The account id, bucket names and job ids above are this recording's values; the '/output/' segment, the 'output.tar.gz' name (absent for PII) and the per-family job-type code are the fixed text.

## Steps to Reproduce
1. Clone the repo, boot the emulator from the checkout and replay the wire corpus (replay_wire_corpus). All six fixtures replay with no blocked and no errored step; replay reports stub_path EMPTY and owned_by EMPTY for all six steps below.
2. Cause 1: fixture comprehend-dominant-language-job-stop-lifecycle - run StartDominantLanguageDetectionJob with OutputDataConfig.S3Uri = 's3://<bucket>/out/', stop the job, then at step task#7 call DescribeDominantLanguageDetectionJob with the returned JobId. Confirm HTTP 200 and that JobId/JobArn/JobName/JobStatus/InputDataConfig match, then read $.DominantLanguageDetectionJobProperties.OutputDataConfig.S3Uri: it is the submitted prefix, with no '<account>-LANGUAGE-<JobId>/output/output.tar.gz' suffix.
3. Cause 2: fixture comprehend-entities-job-stop-lifecycle step task#7 - same check on $.EntitiesDetectionJobProperties.OutputDataConfig.S3Uri; the '<account>-NER-<JobId>/output/output.tar.gz' suffix is missing.
4. Cause 3: fixture comprehend-kp-detection-job-start-stop-describe step task#7 - same check on $.KeyPhrasesDetectionJobProperties.OutputDataConfig.S3Uri; the '<account>-KP-<JobId>/output/output.tar.gz' suffix is missing.
5. Cause 4: fixture comprehend-pii-detection-job-start-stop-describe step task#7 - same check on $.PiiEntitiesDetectionJobProperties.OutputDataConfig.S3Uri; the '<account>-PII-<JobId>/output/' DIRECTORY segment is missing, and the fixed value must NOT end in output.tar.gz for this family.
6. Cause 5: fixture comprehend-sentiment-job-tag-stop-lifecycle step task#13 - same check on $.SentimentDetectionJobProperties.OutputDataConfig.S3Uri; the '<account>-SENTIMENT-<JobId>/output/output.tar.gz' suffix is missing.
7. Cause 6: fixture comprehend-targeted-sentiment-job-stopped-before-completion step task#7 - stop the job before completion, then Describe it; $.TargetedSentimentDetectionJobProperties.OutputDataConfig.S3Uri is the submitted prefix even though JobStatus is STOPPED as recorded.
8. After the fix, re-replay ALL SIX steps - comprehend-dominant-language-job-stop-lifecycle#task#7, comprehend-entities-job-stop-lifecycle#task#7, comprehend-kp-detection-job-start-stop-describe#task#7, comprehend-pii-detection-job-start-stop-describe#task#7, comprehend-sentiment-job-tag-stop-lifecycle#task#13 and comprehend-targeted-sentiment-job-stopped-before-completion#task#7 - not just the representative. Each OutputDataConfig.S3Uri must carry the job-specific output path built from the submitted prefix, the caller's account id and that job's id (directory form, no output.tar.gz, for PII), with HTTP 200 and all other job properties unchanged.
