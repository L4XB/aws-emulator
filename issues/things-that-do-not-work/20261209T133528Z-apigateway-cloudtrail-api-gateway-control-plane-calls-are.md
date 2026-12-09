Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudtrail.default-trail-delivers-rest-api-reads-and-writes-as-management-events apigateway__cloudtrail.trail-default-selectors-log-rest-api-reads-and-writes-as-management-events apigateway__cloudtrail.trail-delivers-rest-api-update-records-under-its-s3-key-prefix apigateway__cloudtrail.trail-on-ungranted-bucket-rejected-then-delivers-rest-api-writes apigateway__cloudtrail.single-region-trail-omits-rest-api-calls-made-in-another-region
Issue-Key: apigateway__cloudtrail.default-trail-delivers-rest-api-reads-and-writes-as-management-events|run#25|AssertionError|raise AssertionError(
Issue-Key: apigateway__cloudtrail.trail-default-selectors-log-rest-api-reads-and-writes-as-management-events|run#29|AssertionError|raise AssertionError(
Issue-Key: apigateway__cloudtrail.trail-delivers-rest-api-update-records-under-its-s3-key-prefix|run#26|AssertionError|raise AssertionError(
Issue-Key: apigateway__cloudtrail.trail-on-ungranted-bucket-rejected-then-delivers-rest-api-writes|run#34|AssertionError|raise AssertionError(
Issue-Key: apigateway__cloudtrail.single-region-trail-omits-rest-api-calls-made-in-another-region|run#27|AssertionError|assert time.monotonic() < deadline, (
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# apigateway__cloudtrail: API Gateway control-plane calls are never delivered to a trail as management events (no GetRestApi/UpdateRestApi records in any log file)

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateRestApi

## Description
Cause 1 of 1: apigateway API calls produce no CloudTrail management-event records, so no trail ever delivers them.
AWS: a trail with default (management) event selectors records every apigateway control-plane call made in its Region — reads (GetRestApi, a ReadOnly=true management event) and writes (UpdateRestApi, ReadOnly=false), including calls that were refused. The records are delivered as gzipped JSON log files to the trail's S3 bucket under '<s3KeyPrefix>/AWSLogs/<account>/CloudTrail/<region>/...', each record carrying eventSource 'apigateway.amazonaws.com', the eventName, the requestParameters and the caller identity. A single-Region trail records only its home Region's calls and omits another Region's. (Recorded behaviour; event names/ids/timestamps in any one run are per-run values.)
Emulator: no apigateway record ever appears. Across five checks the trails' log files held REST API records [] — after 8 rounds of GetRestApi/UpdateRestApi calls, 237 log files contained records only for other sources; no UpdateRestApi record reached the configured 'gateway-audit/AWSLogs/<account>/CloudTrail/<region>/' prefix; and the home-Region write never reached the bucket, so even the single-Region scoping cannot be judged.
Why: CloudTrail is the audit record. A client building compliance checks, change alarms or forensic queries on apigateway management events sees an empty trail on the emulator, so every such rule silently matches nothing — and the negative case (a single-Region trail must NOT hold another Region's calls) passes for the wrong reason.
Fix: the apigateway control-plane handlers' CloudTrail emission (or the shared management-event hook the service dispatch calls) — emit a management event per apigateway API call with eventSource 'apigateway.amazonaws.com', the correct eventName and ReadOnly flag, and let the trail delivery path write it into the trail's bucket under its key prefix for the call's Region.
Traces: apigateway__cloudtrail.default-trail-delivers-rest-api-reads-and-writes-as-management-events, apigateway__cloudtrail.trail-default-selectors-log-rest-api-reads-and-writes-as-management-events, apigateway__cloudtrail.trail-delivers-rest-api-update-records-under-its-s3-key-prefix, apigateway__cloudtrail.trail-on-ungranted-bucket-rejected-then-delivers-rest-api-writes, apigateway__cloudtrail.single-region-trail-omits-rest-api-calls-made-in-another-region.

## Evidence
Behavioral suite: '### apigateway__cloudtrail' 0/5 (0%), all five [mismatch], none 'ALREADY FILED' or 'OWNED by'.

  default-trail-delivers-rest-api-reads-and-writes-as-management-events — "after -60s the trail's 1 log file(s) held REST API records [], expected an UpdateRestApi write and a GetRestApi read"
  trail-default-selectors-log-rest-api-reads-and-writes-as-management-events — 'after 8 round(s) of calls on the check's REST API, 237 log file(s) held records only for []; expected GetRestApi and UpdateRestApi'
  trail-delivers-rest-api-update-records-under-its-s3-key-prefix — "no UpdateRestApi record for the check's REST API reached 'gateway-audit/AWSLogs/000000000000/CloudTrail/us-west-2/' in 237 log file(s) after 8 write(s); trail status delivery error None"
  trail-on-ungranted-bucket-rejected-then-delivers-rest-api-writes — "after -60s the granted trail's 1 log file(s) held no UpdateRestApi record for the REST API; saw []"
  single-region-trail-omits-rest-api-calls-made-in-another-region — 'barrier 1: none of 8 home-Region UpdateRestApi call(s) reached the trail\'s bucket in 237 log file(s)'

Account id, Region, bucket names, prefixes and file counts are per-run values; the presence of apigateway management-event records in the trail's bucket is the requirement.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite().
2. Create an S3 bucket with the CloudTrail service grant, CreateTrail (default management event selectors, optionally an S3KeyPrefix) and StartLogging.
3. Call GetRestApi and UpdateRestApi repeatedly on a REST API in the trail's home Region, then list the trail's bucket and read the delivered log files.
4. Expect records with eventSource 'apigateway.amazonaws.com' and eventName GetRestApi/UpdateRestApi under <prefix>/AWSLogs/<account>/CloudTrail/<region>/; actual: no apigateway record in any log file.
