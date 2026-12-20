Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__databrew.create-profile-job-for-missing-dataset-rejected-and-history-echoes-the-request
Issue-Key: cloudtrail__databrew.create-profile-job-for-missing-dataset-rejected-and-history-echoes-the-request|run#37|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.databrew#AWSGlueDataBrew
Issue-Commit: c58add9b9bf73808622cefb53d001ca71f5dd949

# DataBrew CreateProfileJob calls never reach CloudTrail event history, so neither the refusal nor the accepted request is auditable

> _Note: this issue was identified against the code base at commit `c58add9b9bf73808622cefb53d001ca71f5dd949`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProfileJob

## Description
Cause 1 of 1 — no AWS Glue DataBrew management event is recorded for LookupEvents.
AWS: CreateProfileJob is a DataBrew management event and is recorded in CloudTrail event history. LookupEvents with LookupAttributes EventName=CreateProfileJob returns, within the usual event-history delay, one record per call: the accepted call's record carries eventSource `databrew.amazonaws.com`, no errorCode, requestParameters echoing `Name`, `DatasetName`, `RoleArn` and `OutputLocation` as sent, and responseElements.Name equal to the created job's name; the refused call's record carries the same eventSource plus errorCode `ResourceNotFoundException` and requestParameters naming the dataset that does not exist. Recorded behavior only for the exact field set (the CloudTrail model does not describe per-service record contents) — the recording shows both records present with those fields.
Emulator: LookupEvents returns NO CreateProfileJob record at all. The check polled event history until its budget expired and reported records for 0 of the 2 job names, with the set of requestParameters member-sets seen being empty `[]` — so not a field-level divergence but a total absence: the DataBrew operations do not emit audit records into CloudTrail's event store. The DataBrew calls themselves behaved: the valid CreateProfileJob succeeded and DescribeJob read back Type=PROFILE, and the orphan job was correctly refused with ResourceNotFoundException before the audit poll began.
Why: any client, control or compliance workflow that proves an action happened — or that a refused action did NOT take effect — by reading CloudTrail event history gets nothing for DataBrew. An audit-driven reconciliation loop blocks forever rather than failing; a detective control that alerts on job creation never alerts.
Fix: the audit-emission seam between the DataBrew operation handlers and CloudTrail's event store — DataBrew's CreateProfileJob handler (and its sibling management operations) must record a management event, with eventSource databrew.amazonaws.com, the request parameters, the response elements on success and the errorCode/errorMessage on a refusal, into the same store CloudTrail LookupEvents reads.
This is the same shape as the already-filed per-service audit gaps 20261216T202136Z-cloudtrail-datasync-datasync-createtask-calls-never-reach-cloudtrail-event-history.md, 20261216T202136Z-acm-cloudtrail-acm-api-calls-never-reach-cloudtrail-event-history.md and 20261216T202136Z-amp-cloudtrail-amazon-managed-prometheus-amp-calls-never-reach-cloudtrail.md, but none of those covers DataBrew.
Traces: cloudtrail__databrew.create-profile-job-for-missing-dataset-rejected-and-history-echoes-the-request.

## Evidence
cloudtrail__databrew.create-profile-job-for-missing-dataset-rejected-and-history-echoes-the-request:
  AssertionError: event history held CreateProfileJob records for 0 of the 2 job names before the wait ran out; request member sets seen: []

Expected: LookupEvents(LookupAttributes=[{EventName: CreateProfileJob}], StartTime=<before the calls>) yields two records —
  (a) eventSource 'databrew.amazonaws.com', errorCode absent, requestParameters.Name = <accepted job>, requestParameters.DatasetName = <dataset>, requestParameters.RoleArn = <role arn>, requestParameters.OutputLocation = {Bucket,Key}, responseElements.Name = <accepted job>;
  (b) eventSource 'databrew.amazonaws.com', errorCode 'ResourceNotFoundException', requestParameters.Name = <refused job>, requestParameters.DatasetName = <missing dataset>.
Actual: zero records; the set of observed requestParameters member-sets is empty, i.e. no CreateProfileJob event exists in the store at all.
The DataBrew calls themselves were correct: CreateProfileJob succeeded and DescribeJob returned Type='PROFILE'; CreateProfileJob on a missing dataset was refused with ResourceNotFoundException 'Dataset <name> wasn't found'.

## Steps to Reproduce
1. Create an S3 bucket in the test Region, put an object at 'input/rows.csv', and create an IAM role DataBrew can assume for that bucket.
2. brew.create_dataset(Name=<ds>, Format='CSV', Input={'S3InputDefinition': {...}}).
3. brew.create_profile_job(Name=<job>, DatasetName=<ds>, RoleArn=<role>, OutputLocation={'Bucket':<bucket>,'Key':'profiles/'}) — succeeds.
4. brew.create_profile_job(Name=<orphan>, DatasetName=<never-created>, RoleArn=<role>, OutputLocation=...) — refused with ResourceNotFoundException (correct).
5. Poll cloudtrail.lookup_events(LookupAttributes=[{'AttributeKey':'EventName','AttributeValue':'CreateProfileJob'}], StartTime=<step 2 minus 2 min>).
   Expected: the two records described in Evidence appear.
   Actual: Events is empty for the whole polling budget.
