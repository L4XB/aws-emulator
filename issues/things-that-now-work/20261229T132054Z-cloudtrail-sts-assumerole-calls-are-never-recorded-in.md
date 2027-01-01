Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__sts.chained-assume-role-record-carries-the-inherited-source-identity cloudtrail__sts.chained-assume-role-record-lists-the-incoming-transitive-tags
Issue-Key: cloudtrail__sts.chained-assume-role-record-carries-the-inherited-source-identity|_await_sessions#22|AssertionError|raise AssertionError(
Issue-Key: cloudtrail__sts.chained-assume-role-record-lists-the-incoming-transitive-tags|_records_by_session#22|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 978edf67db42a95c75accdb9cdd6561e4a5029c2

# cloudtrail: STS AssumeRole calls are never recorded in event history

> _Note: this issue was identified against the code base at commit `978edf67db42a95c75accdb9cdd6561e4a5029c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LookupEvents

## Description
1 cause.

Cause 1 of 1: CloudTrail event history holds no AssumeRole events at all — neither for a chained session nor for the plain control session the same checks assume in the same window.

AWS: sts:AssumeRole is a management event recorded by CloudTrail and visible through LookupEvents within minutes; each record names the RoleSessionName in responseElements.assumedRoleUser, and carries the session's requestParameters (including the inherited sourceIdentity on a chained hop) and the incoming transitive session tags. Recorded behavior only for the exact record payload; CloudTrail's coverage of STS is documented at https://docs.aws.amazon.com/IAM/latest/UserGuide/cloudtrail-integration.html.

Emulator: after the checks' settle window, LookupEvents returns AssumeRole records for NONE of the sessions assumed in the window — the control session, which needs no chaining or tagging at all, is missing too, so no AssumeRole event is being written.

Why: any client that audits who assumed which role (security tooling, session attribution, source-identity and transitive-tag forensics) sees an empty event history and concludes nothing happened; the inherited sourceIdentity and transitive-tag fields these records are the only source of are unobtainable.

Fix: the STS AssumeRole handler's event emission into CloudTrail state, and CloudTrail's LookupEvents read path over it.

Traces: cloudtrail__sts.chained-assume-role-record-carries-the-inherited-source-identity, cloudtrail__sts.chained-assume-role-record-lists-the-incoming-transitive-tags

## Evidence
Expected: LookupEvents returns one AssumeRole record per session assumed in the window (chained session and control session), the chained record carrying the inherited sourceIdentity and the incoming transitive session tags.
Actual: "after 5s event history held AssumeRole records for [] of the sessions ['chained<id>', 'control<id>']" and "event history held records for [] of ['chained<id>', 'control<id>'] after 5s" — zero records for either session.

## Steps to Reproduce
1. Create two roles that trust the account root and allow sts:AssumeRole / sts:SetSourceIdentity.
2. AssumeRole the first role with a SourceIdentity and transitive session tags, then AssumeRole the second role from that session (the chained hop), plus one plain control AssumeRole.
3. Poll CloudTrail LookupEvents for EventName=AssumeRole over the window.
4. Expect a record per session naming its RoleSessionName; observe no AssumeRole records at all.
