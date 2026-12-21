Issue-Source: trace-sweep-divergence
Issue-Trace: databrew-create-dataset-name-length-bounds
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: databrew-create-dataset-name-length-bounds databrew-job-run-and-session-name-bounds
Issue-Shape-Id: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Key: databrew|DescribeDataset|2xx->2xx|$.FormatOptions
Issue-Key: databrew|StopJobRun|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Trace-Services: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Commit: a556869ddbb84e9286fa217a84b23640f52699bb

# databrew: 2 net-new causes — DescribeDataset omits the dataset's FormatOptions and StopJobRun's job-miss names the RunId

> _Note: this issue was identified against the code base at commit `a556869ddbb84e9286fa217a84b23640f52699bb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDataset

## Description
Two net-new wire divergences in the DataBrew emulator, both cases of a read/refusal path reporting the record's raw stored field instead of the value AWS derives for it. BOTH causes must be closed before this issue is submitted.

Cause 1 of 2 — DescribeDataset answers with no FormatOptions member at all for a dataset AWS reports format options for (fixture databrew-create-dataset-name-length-bounds, step task#6).
AWS: Smithy: DescribeDataset (GET /datasets/{Name}, 200) binds output member FormatOptions -> com.amazonaws.databrew#FormatOptions {Csv: CsvOptions, Excel: ExcelOptions, Json: JsonOptions}; JsonOptions$MultiLine is a boolean with @default false. The recorded 200 body for the described dataset carries FormatOptions with its Json branch populated and MultiLine serialized as false (Csv and Excel absent). So a described dataset reports the format options that apply to it, with the format branch's defaulted members materialized rather than elided.
Hypothesis: the recorded write for this dataset carried no explicit FormatOptions (or none for that branch) and the service materialized the default options for the dataset's declared Format; the emulator only ever echoes what the write carried.
Emulator: the replayed DescribeDataset answers 200 but the response has no $.FormatOptions key at all — replay reports "$.FormatOptions: missing (expected {'Csv': None, 'Excel': None, 'Json': {'MultiLine': False}}, got None)". services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/describe_dataset.rs serializes record.format_options verbatim, and CreateDataset/UpdateDataset store input.format_options verbatim (create_dataset.rs; DatasetRecord::apply_update in state.rs), so a write that carried no FormatOptions leaves the member permanently absent and nothing ever fills in the format's defaults.
Why: a client that reads a dataset's parsing options back — to re-submit the definition on UpdateDataset (a PUT that replaces every definition member, so an omitted member is CLEARED), or to decide how input is interpreted — sees FormatOptions as unset against AWS where it is set. Round-tripping a describe into an update therefore silently drops the dataset's format options, and SDK code that dereferences FormatOptions.Json gets a null it never gets from AWS.
Fix: the DescribeDataset handler's response assembly together with the dataset record's format-options derivation (describe_dataset.rs / the DatasetRecord derivation in state.rs): a described dataset must report the FormatOptions AWS reports for its Format, with the branch's @default members (JsonOptions$MultiLine = false) present in the body, not elided. Keep ListDatasets' Dataset projection (DatasetRecord::to_wire) consistent with it.
Traces: databrew-create-dataset-name-length-bounds#task#6.

Cause 2 of 2 — StopJobRun's ResourceNotFoundException for a job this account does not hold names the request's RunId where AWS names the job Name (fixture databrew-job-run-and-session-name-bounds, step task#4).
AWS: Smithy: StopJobRun (POST /jobs/{Name}/jobRun/{RunId}/stopJobRun) binds BOTH Name (JobName, len 1..240, httpLabel, required) and RunId (JobRunId, len 1..255, httpLabel, required); error ResourceNotFoundException (HTTP 404, member Message). The recorded 404 answers Message "The job <JobName> wasn't found" — fixed text "The job " + " wasn't found", no terminating period, and its ONE variable part is the job name the request carried in the Name path label. (In the recording that value is the 'jr_...' identifier the request's Name carried; the 'db_...' identifier is the RunId the same request carried.)
Emulator: answers 404 with the right code but the wrong variable part — "The job db_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef wasn't found", i.e. the RunId path label substituted into the sentence, against the expected "The job jr_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef wasn't found". (Those literal ids are this recording's filler values, not part of the requirement; the requirement is WHICH path label fills the slot.) The substitution comes from crate::state::job_miss_identifier_stated_by, whose SITES_RESOLVING_THE_RUN_ID_FIRST list (state.rs ~line 230) names "StopJobRun" and so hands the run id to the message builder in ops/stop_job_run.rs ~line 174.
Why: the message is the only place a 404 says which resource was missing. A client stopping a run is told the run id it supplied "wasn't found" as a job, so operators and log-scraping retry logic conclude the run id is bad and re-resolve the run, when the actual fault is an unknown job name; message-matching assertions against AWS's text fail.
Fix: the StopJobRun handler's not-found refusal and the job-miss identifier selection it calls (ops/stop_job_run.rs, state.rs job_miss_identifier_stated_by / SITES_RESOLVING_THE_RUN_ID_FIRST): a job miss stated by StopJobRun must name the request's Name label, like the other run-addressing sites, keeping the article-predicate form (no trailing period). The pair sentence for a run missing under an EXISTING job is unaffected.
Traces: databrew-job-run-and-session-name-bounds#task#4.

Neither cause is covered by an open issue: the replay marked both clusters with an empty owned_by and empty stub_path. The closest open databrew issues are about other operations entirely (DataBrew CreateProfileJob's missing-dataset message trailing period; databrew CreateSchedule cron wording; databrew StartJobRun concurrent start) and none carries these fixtures' replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 (17 fixtures, 202 steps, 191 passed, score 94.6%), 2 divergence clusters, both service=databrew, both stub_path empty and owned_by empty.

Cause 1 — fixture databrew-create-dataset-name-length-bounds, step task#6, operation DescribeDataset, verdict mismatch, expected status 200, actual status 200.
  Expected: body carries $.FormatOptions = {Csv: absent, Excel: absent, Json: {MultiLine: false}}.
  Actual:   $.FormatOptions missing from the 200 body (got None).
  Replay detail: "$.FormatOptions: missing (expected {'Csv': None, 'Excel': None, 'Json': {'MultiLine': False}}, got None)".
  divergence_key: service=databrew|DescribeDataset|status=200->200|keys=$.FormatOptions

Cause 2 — fixture databrew-job-run-and-session-name-bounds, step task#4, operation StopJobRun, verdict mismatch, expected status 404, actual status 404.
  Expected $.Message: "The job jr_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef wasn't found"  (fixed text "The job "/" wasn't found"; variable part = the request's Name path label).
  Actual   $.Message: "The job db_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef wasn't found"  (variable part filled from the request's RunId path label).
  Replay detail: "$.Message: value_mismatch".
  divergence_key: service=databrew|StopJobRun|status=404->404|keys=$.Message

Source corroboration: ops/describe_dataset.rs line 180 returns record.format_options unchanged; create_dataset.rs line 192 stores input.format_options unchanged (nothing derives the format's default options). state.rs SITES_RESOLVING_THE_RUN_ID_FIRST = ["StopJobRun"] (~line 230) makes job_miss_identifier_stated_by (~line 245) return run_id, which ops/stop_job_run.rs (~line 174) substitutes into the not-found sentence.

## Steps to Reproduce
Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus against trace set simparity-wire-aws-v1).

Cause 1 (databrew-create-dataset-name-length-bounds#task#6):
1. Replay the fixture's dataset writes as recorded, then issue GET /datasets/{Name} (DescribeDataset) for that dataset at step task#6.
2. Observe the 200 body has no FormatOptions member; the recording carries FormatOptions.Json.MultiLine = false.

Cause 2 (databrew-job-run-and-session-name-bounds#task#4):
1. With no job stored under the request's Name, POST /jobs/{Name}/jobRun/{RunId}/stopJobRun (StopJobRun) with the fixture's Name and RunId path labels at step task#4.
2. Observe HTTP 404 ResourceNotFoundException whose Message names the RunId ("The job <RunId> wasn't found") instead of the Name ("The job <Name> wasn't found").
