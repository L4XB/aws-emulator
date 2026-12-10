Issue-Source: trace-sweep-divergence
Issue-Trace: comprehend-dominant-language-job-stop-lifecycle
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehend-dominant-language-job-stop-lifecycle comprehend-entities-job-stop-lifecycle comprehend-kp-detection-job-start-stop-describe comprehend-sentiment-job-tag-stop-lifecycle comprehend-targeted-sentiment-job-stopped-before-completion
Issue-Shape-Id: com.amazonaws.comprehend#Comprehend_20171127
Issue-Key: comprehend|ListDominantLanguageDetectionJobs|2xx->2xx|$.DominantLanguageDetectionJobPropertiesList[*].EndTime
Issue-Key: comprehend|ListDominantLanguageDetectionJobs|2xx->2xx|$.DominantLanguageDetectionJobPropertiesList[*].OutputDataConfig.S3Uri
Issue-Key: comprehend|ListDominantLanguageDetectionJobs|2xx->2xx|$.DominantLanguageDetectionJobPropertiesList[*].SubmitTime
Issue-Key: comprehend|ListEntitiesDetectionJobs|2xx->2xx|$.EntitiesDetectionJobPropertiesList[*].EndTime
Issue-Key: comprehend|ListEntitiesDetectionJobs|2xx->2xx|$.EntitiesDetectionJobPropertiesList[*].OutputDataConfig.S3Uri
Issue-Key: comprehend|ListEntitiesDetectionJobs|2xx->2xx|$.EntitiesDetectionJobPropertiesList[*].SubmitTime
Issue-Key: comprehend|ListKeyPhrasesDetectionJobs|2xx->2xx|$.KeyPhrasesDetectionJobPropertiesList[*].EndTime
Issue-Key: comprehend|ListKeyPhrasesDetectionJobs|2xx->2xx|$.KeyPhrasesDetectionJobPropertiesList[*].OutputDataConfig.S3Uri
Issue-Key: comprehend|ListKeyPhrasesDetectionJobs|2xx->2xx|$.KeyPhrasesDetectionJobPropertiesList[*].SubmitTime
Issue-Key: comprehend|ListSentimentDetectionJobs|2xx->2xx|$.SentimentDetectionJobPropertiesList[*].EndTime
Issue-Key: comprehend|ListSentimentDetectionJobs|2xx->2xx|$.SentimentDetectionJobPropertiesList[*].OutputDataConfig.S3Uri
Issue-Key: comprehend|ListSentimentDetectionJobs|2xx->2xx|$.SentimentDetectionJobPropertiesList[*].SubmitTime
Issue-Key: comprehend|ListTargetedSentimentDetectionJobs|2xx->2xx|$.TargetedSentimentDetectionJobPropertiesList[*].EndTime
Issue-Key: comprehend|ListTargetedSentimentDetectionJobs|2xx->2xx|$.TargetedSentimentDetectionJobPropertiesList[*].OutputDataConfig.S3Uri
Issue-Key: comprehend|ListTargetedSentimentDetectionJobs|2xx->2xx|$.TargetedSentimentDetectionJobPropertiesList[*].SubmitTime
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: 727b5a301510142e60bcd63296c59beb7559e257

# Comprehend List*DetectionJobs reports the request's S3 prefix instead of the job's output file location

> _Note: this issue was identified against the code base at commit `727b5a301510142e60bcd63296c59beb7559e257`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDominantLanguageDetectionJobs

## Description
FIVE net-new root causes (five distinct divergence clusters, one per analysis-job family) on the LIST side of the comprehend crate's job state: the *JobPropertiesList projections used by List*DetectionJobs report OutputDataConfig.S3Uri as the prefix the Start* call supplied instead of the job's own output location. A fixer must close all FIVE causes before submitting. (The Describe* side of the same families is filed separately as 'Comprehend Describe*DetectionJob reports the request's S3 prefix instead of the job's output file location'; the two bundles are split only because one issue may carry at most ten causes.)

AWS contract shared by all five causes: Smithy, OutputDataConfig$S3Uri documentation - "The location is used as the prefix for the actual location of the output file. When the ... job is finished, the service creates an output file in a directory specific to the job. The S3Uri field contains the location of the output file, called output.tar.gz." So every element of a List*DetectionJobs response carries '<supplied-prefix>/<account-id>-<job-type-code>-<job-id>/output/output.tar.gz' - the '/output/' segment, the 'output.tar.gz' file name and the per-family job-type code are fixed text, while the prefix comes from the request and the account id and job id come from state (the emulator already reports that job id in the same element's JobId/JobArn). The List projection must agree with the Describe projection for the same job. The bucket names, account id and job ids quoted below are THIS recording's values, not the requirement.

In all five clusters HTTP status is 200 as recorded, there is no error code or message, the list has the recorded number of elements, and every other member of each element (JobId, JobArn, JobName, JobStatus, Message, InputDataConfig, DataAccessRoleArn, LanguageCode) matches. The SubmitTime/EndTime keys in the same clusters are recorded '<shaped-not-asserted>' (per-run clock values) and are NOT part of this ask.

PRIOR ART: replay reports owned_by EMPTY and stub_path EMPTY for all five steps; no open issue carries these replay keys. The open comprehend issues concern synchronous inference content, not job output locations.

Cause 1 of 5: ListDominantLanguageDetectionJobs echoes the submitted prefix. Fixture comprehend-dominant-language-job-stop-lifecycle, step task#8.
  AWS: Smithy: ListDominantLanguageDetectionJobs(Filter, NextToken, MaxResults) -> DominantLanguageDetectionJobPropertiesList + NextToken; errors InvalidRequestException (400), InvalidFilterException (400), TooManyRequestsException (429), InternalServerException (500). Each element's OutputDataConfig.S3Uri is '<prefix>/<account>-LANGUAGE-<job-id>/output/output.tar.gz' as documented.
  Emulator: $.DominantLanguageDetectionJobPropertiesList[0].OutputDataConfig.S3Uri is the bare submitted prefix ('s3://<bucket>/out/'); the element's JobId, JobStatus and remaining members match.
  Why: a client that lists jobs to harvest finished output reads S3Uri per element and fetches that object. Against the emulator every element points at the shared submitted prefix, so the harvest fetches the wrong key (or nothing) and, because all elements collapse onto the same prefix, two different jobs become indistinguishable by output location.
  Fix: the ListDominantLanguageDetectionJobs handler's job-properties-list projection in the comprehend crate (and the stored job record it reads) - report the same job-specific output path the Describe path must report.
  Traces: comprehend-dominant-language-job-stop-lifecycle#task#8.

Cause 2 of 5: ListEntitiesDetectionJobs echoes the submitted prefix. Fixture comprehend-entities-job-stop-lifecycle, step task#8.
  AWS: Smithy: ListEntitiesDetectionJobs(Filter, NextToken, MaxResults) -> EntitiesDetectionJobPropertiesList; job-type code 'NER', element value '<prefix>/<account>-NER-<job-id>/output/output.tar.gz'.
  Emulator: $.EntitiesDetectionJobPropertiesList[0].OutputDataConfig.S3Uri is the submitted prefix ('s3://<bucket>/out/').
  Why: same as cause 1.
  Fix: the ListEntitiesDetectionJobs job-properties-list projection / job state in the comprehend crate.
  Traces: comprehend-entities-job-stop-lifecycle#task#8.

Cause 3 of 5: ListKeyPhrasesDetectionJobs echoes the submitted prefix. Fixture comprehend-kp-detection-job-start-stop-describe, step task#8.
  AWS: Smithy: ListKeyPhrasesDetectionJobs(Filter, NextToken, MaxResults) -> KeyPhrasesDetectionJobPropertiesList; job-type code 'KP', element value '<prefix>/<account>-KP-<job-id>/output/output.tar.gz'.
  Emulator: $.KeyPhrasesDetectionJobPropertiesList[0].OutputDataConfig.S3Uri is the submitted prefix ('s3://<bucket>/output/').
  Why: same as cause 1.
  Fix: the ListKeyPhrasesDetectionJobs job-properties-list projection / job state in the comprehend crate.
  Traces: comprehend-kp-detection-job-start-stop-describe#task#8.

Cause 4 of 5: ListSentimentDetectionJobs echoes the submitted prefix. Fixture comprehend-sentiment-job-tag-stop-lifecycle, step task#14.
  AWS: Smithy: ListSentimentDetectionJobs(Filter, NextToken, MaxResults) -> SentimentDetectionJobPropertiesList; job-type code 'SENTIMENT', element value '<prefix>/<account>-SENTIMENT-<job-id>/output/output.tar.gz'.
  Emulator: $.SentimentDetectionJobPropertiesList[0].OutputDataConfig.S3Uri is the submitted prefix ('s3://<bucket>/output/').
  Why: same as cause 1.
  Fix: the ListSentimentDetectionJobs job-properties-list projection / job state in the comprehend crate.
  Traces: comprehend-sentiment-job-tag-stop-lifecycle#task#14.

Cause 5 of 5: ListTargetedSentimentDetectionJobs echoes the submitted prefix, including for a job stopped before completion. Fixture comprehend-targeted-sentiment-job-stopped-before-completion, step task#9.
  AWS: Smithy: ListTargetedSentimentDetectionJobs(Filter, NextToken, MaxResults) -> TargetedSentimentDetectionJobPropertiesList; job-type code 'TS', element value '<prefix>/<account>-TS-<job-id>/output/output.tar.gz'. The recording shows the job-specific path is reported for a STOPPED job too, so the output location is a property of the job rather than of its outcome.
  Emulator: $.TargetedSentimentDetectionJobPropertiesList[0].OutputDataConfig.S3Uri is the submitted prefix ('s3://<bucket>/results/') while JobStatus (STOPPED) matches.
  Why: same as cause 1, and a caller cannot distinguish the stopped job's output location from the prefix it submitted.
  Fix: the ListTargetedSentimentDetectionJobs job-properties-list projection / job state in the comprehend crate.
  Traces: comprehend-targeted-sentiment-job-stopped-before-completion#task#9.

## Evidence
All five clusters: expected HTTP 200, got HTTP 200; verdict 'mismatch'; no error code or message involved; stub_path EMPTY and owned_by EMPTY; affected_count 1 each. Cluster keys are service=comprehend|List<Family>DetectionJobs|status=200->200|keys=...[0].OutputDataConfig.S3Uri (plus the non-asserted SubmitTime/EndTime).

Cause 1 - comprehend-dominant-language-job-stop-lifecycle#task#8, ListDominantLanguageDetectionJobs:
  $.DominantLanguageDetectionJobPropertiesList[0].OutputDataConfig.S3Uri: expected 's3://sim2real-probe-cmp-dl-9b1dfe5a087f/out/000000000000-LANGUAGE-12d23cbb38692956f5c5c45d7c24bdee/output/output.tar.gz', got 's3://sim2real-probe-cmp-dl-9b1dfe5a087f/out/'
  (cluster also lists [0].EndTime and [0].SubmitTime, expected '<shaped-not-asserted>' - per-run clock values, not a requirement)

Cause 2 - comprehend-entities-job-stop-lifecycle#task#8, ListEntitiesDetectionJobs:
  $.EntitiesDetectionJobPropertiesList[0].OutputDataConfig.S3Uri: expected 's3://sim2real-probe-cmp-ent-24bb205e9904/out/000000000000-NER-b35343a65acbfdf67802b77007cc118e/output/output.tar.gz', got 's3://sim2real-probe-cmp-ent-24bb205e9904/out/'

Cause 3 - comprehend-kp-detection-job-start-stop-describe#task#8, ListKeyPhrasesDetectionJobs:
  $.KeyPhrasesDetectionJobPropertiesList[0].OutputDataConfig.S3Uri: expected 's3://sim2real-probe-cmpkpjob-a60a4b0a8a/output/000000000000-KP-d4dee2814bb3f906663a4a770a5722ef/output/output.tar.gz', got 's3://sim2real-probe-cmpkpjob-a60a4b0a8a/output/'

Cause 4 - comprehend-sentiment-job-tag-stop-lifecycle#task#14, ListSentimentDetectionJobs:
  $.SentimentDetectionJobPropertiesList[0].OutputDataConfig.S3Uri: expected 's3://sim2real-probe-cmp-sent-a628a08a805c/output/000000000000-SENTIMENT-a2958a71b3367a32d8b78d883d0ae121/output/output.tar.gz', got 's3://sim2real-probe-cmp-sent-a628a08a805c/output/'

Cause 5 - comprehend-targeted-sentiment-job-stopped-before-completion#task#9, ListTargetedSentimentDetectionJobs:
  $.TargetedSentimentDetectionJobPropertiesList[0].OutputDataConfig.S3Uri: expected 's3://sim2real-probe-tsent-2e8417dc/results/000000000000-TS-625b136a9f465de6ad13feeacd61aaa7/output/output.tar.gz', got 's3://sim2real-probe-tsent-2e8417dc/results/'

Signature: in each family the returned element value is byte-for-byte the S3Uri submitted to that fixture's Start*DetectionJob call, and it agrees with the (equally wrong) Describe* projection of the same job - so both projections read the same stored field, which holds the request value rather than the computed output location. The quoted buckets, account id and job ids are this recording's values; the '/output/output.tar.gz' tail and the per-family job-type code are the fixed text.

## Steps to Reproduce
1. Clone the repo, boot the emulator from the checkout and replay the wire corpus (replay_wire_corpus). All five fixtures replay with no blocked and no errored step; replay reports stub_path EMPTY and owned_by EMPTY for all five steps below.
2. Cause 1: fixture comprehend-dominant-language-job-stop-lifecycle - Start the job with OutputDataConfig.S3Uri = 's3://<bucket>/out/', stop it, then at step task#8 call ListDominantLanguageDetectionJobs with the fixture's filter. Confirm HTTP 200 and one element whose JobId/JobStatus match, then read $.DominantLanguageDetectionJobPropertiesList[0].OutputDataConfig.S3Uri: it is the submitted prefix with no '<account>-LANGUAGE-<JobId>/output/output.tar.gz' suffix.
3. Cause 2: fixture comprehend-entities-job-stop-lifecycle step task#8 - same check on $.EntitiesDetectionJobPropertiesList[0].OutputDataConfig.S3Uri ('<account>-NER-<JobId>/output/output.tar.gz' missing).
4. Cause 3: fixture comprehend-kp-detection-job-start-stop-describe step task#8 - same check on $.KeyPhrasesDetectionJobPropertiesList[0].OutputDataConfig.S3Uri ('<account>-KP-<JobId>/output/output.tar.gz' missing).
5. Cause 4: fixture comprehend-sentiment-job-tag-stop-lifecycle step task#14 - same check on $.SentimentDetectionJobPropertiesList[0].OutputDataConfig.S3Uri ('<account>-SENTIMENT-<JobId>/output/output.tar.gz' missing).
6. Cause 5: fixture comprehend-targeted-sentiment-job-stopped-before-completion step task#9 - stop the job before completion, then list; $.TargetedSentimentDetectionJobPropertiesList[0].OutputDataConfig.S3Uri is the submitted prefix although JobStatus is STOPPED as recorded.
7. Cross-check each listed element against the matching Describe* call for the same JobId: both must report the identical job-specific output path once fixed.
8. After the fix, re-replay ALL FIVE steps - comprehend-dominant-language-job-stop-lifecycle#task#8, comprehend-entities-job-stop-lifecycle#task#8, comprehend-kp-detection-job-start-stop-describe#task#8, comprehend-sentiment-job-tag-stop-lifecycle#task#14 and comprehend-targeted-sentiment-job-stopped-before-completion#task#9 - not just the representative, with HTTP 200 and every other element member unchanged.
