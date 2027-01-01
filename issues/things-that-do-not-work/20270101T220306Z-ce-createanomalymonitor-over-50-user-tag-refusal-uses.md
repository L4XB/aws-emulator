Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ce.create-anomaly-monitor-tag-count-over-limit-rejected
Issue-Shape-Id: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Key: ce.create-anomaly-monitor-tag-count-over-limit-rejected|run#5|AssertionError|assert got == want, f"a create with {count} tags answered {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Trace-Services: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Commit: f71cdd21e7f52cd113df44810093bdd092e900ed

# ce CreateAnomalyMonitor over-50-user-tag refusal uses an emulator-authored message instead of AWS's "resultant tag set" sentence

> _Note: this issue was identified against the code base at commit `f71cdd21e7f52cd113df44810093bdd092e900ed`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAnomalyMonitor

## Description
Cause 1 of 1: the ValidationException message Cost Explorer returns when a CreateAnomalyMonitor request carries more user tags than the 50-user-tag resultant ceiling is emulator-authored rather than AWS's wording. Failing check id: ce.create-anomaly-monitor-tag-count-over-limit-rejected.

AWS: CreateAnomalyMonitor$ResourceTags is modeled as ResourceTagList with @length min 0 / max 200 (Smithy: CreateAnomalyMonitor input member ResourceTags -> ResourceTagList, length {min:0,max:200}), and the member's own documentation states the rule the recorded refusal enforces: "Although the maximum number of array members is 200, you can assign a maximum of 50 user-tags to one resource. The remaining are reserved for Amazon Web Services use". Two distinct refusals therefore exist for this one member, both HTTP 400 with error code ValidationException:
  (a) more than 50 USER tags but within the 200-member list bound -> the fixed sentence "The resultant tag set must not have more than 50 user tags." The sentence is wholly fixed text apart from the ceiling 50, which is the service's user-tag quota (not a value from the request).
  (b) more than 200 list members -> the generic constraint message "1 validation error detected: Value '<rendered resourceTags list>' at 'resourceTags' failed to satisfy constraint: Member must have length less than or equal to 200", where the count of errors, the rendered list value and the member path 'resourceTags' come from the request and 200 is the modeled @length max. The list is rendered as "[ResourceTag(key=<k>, value=<v>), ...]".
The model declares only LimitExceededException for this operation, so the ValidationException code and these messages are recorded behavior.

Emulator: a CreateAnomalyMonitor with 51 ResourceTags is refused with the right error code but the wrong message — ValidationException "The request exceeds the maximum number of tags allowed per resource." instead of "The resultant tag set must not have more than 50 user tags." The replay failed at the first (51-tag) case, so the 200- and 201-member cases were never reached and their messages are unverified; the same code path most likely serves one generic tag-cap sentence for every over-cap tag list, which would also mean case (b) never produces the "1 validation error detected: ... Member must have length less than or equal to 200" body.

Why: the refusal's message is the only thing distinguishing the user-tag quota breach from the list-length breach — both arrive as 400/ValidationException. A client (or an SDK retry/error-classification layer, or a test asserting on the documented sentence) that matches AWS's "resultant tag set must not have more than 50 user tags." text to tell the caller to drop user tags sees an unrecognized message and cannot distinguish "you sent too many user tags" from "your list is structurally too long", and any assertion or log parse keyed on AWS's wording fails against the emulator.

Fix: the ce crate's tag-set validation shared by CreateAnomalyMonitor (and its sibling tag writers) — it must emit the fixed user-tag-ceiling sentence when the resultant set exceeds 50 user tags, and the generic "<N> validation error(s) detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must have length less than or equal to 200" body only when the list itself exceeds its modeled @length max, with the value and member path taken from the request.

Traces: ce.create-anomaly-monitor-tag-count-over-limit-rejected (51-tag create; the 200- and 201-tag creates and the 50-tag success in the same check were not reached).

## Evidence
Check ce.create-anomaly-monitor-tag-count-over-limit-rejected, AssertionError:
  a create with 51 tags answered ('ValidationException', 'The request exceeds the maximum number of tags allowed per resource.'), expected ('ValidationException', 'The resultant tag set must not have more than 50 user tags.')

Expected (AWS, 400 ValidationException): message "The resultant tag set must not have more than 50 user tags." — entirely fixed text; 50 is the service's user-tag quota.
Actual (emulator, 400 ValidationException): message "The request exceeds the maximum number of tags allowed per resource."

Model grounding: Smithy CreateAnomalyMonitor$ResourceTags -> ResourceTagList @length(min:0,max:200); member documentation: "Although the maximum number of array members is 200, you can assign a maximum of 50 user-tags to one resource. The remaining are reserved for Amazon Web Services use". Operation declares only LimitExceededException, so ValidationException and its text are recorded behavior only.

## Steps to Reproduce
1. Boot the emulator and point a botocore `ce` client at it.
2. Call CreateAnomalyMonitor with AnomalyMonitor={"MonitorName": <unique>, "MonitorType": "DIMENSIONAL", "MonitorDimension": "SERVICE"} and ResourceTags=[{"Key": f"cc-label-{n:03d}", "Value": f"val-{n}"} for n in 1..=51].
3. Observe the ClientError: Code is ValidationException (correct) but Message is "The request exceeds the maximum number of tags allowed per resource." where AWS returns "The resultant tag set must not have more than 50 user tags."
4. Repeat with 200 ResourceTags (must be refused with the same 50-user-tag sentence) and with 201 ResourceTags (must be refused with "1 validation error detected: Value '[ResourceTag(key=..., value=...), ...]' at 'resourceTags' failed to satisfy constraint: Member must have length less than or equal to 200"); with 50 tags the create must succeed and read all 50 tags back via ListTagsForResource.
