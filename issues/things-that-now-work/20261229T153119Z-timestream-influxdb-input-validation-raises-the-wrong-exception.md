Issue-Source: trace-sweep-divergence
Issue-Trace: timestream-influxdb-create-db-backup-tag-key-length-refused
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: timestream-influxdb-create-db-backup-tag-key-length-refused timestream-influxdb-create-db-backup-tag-value-length-bound timestream-influxdb-list-db-backups-next-token-length timestream-influxdb-list-tags-for-resource-arn-length-bounds timestream-influxdb-reboot-db-cluster-instance-ids-pattern timestream-influxdb-restore-from-db-backup-deployment-type-enum
Issue-Shape-Id: com.amazonaws.timestreaminfluxdb#AmazonTimestreamInfluxDB
Issue-Key: timestream-influxdb|CreateDbBackup|4xx->4xx|$.__type
Issue-Key: timestream-influxdb|ListDbBackups|4xx->2xx|$.__type
Issue-Key: timestream-influxdb|ListDbBackups|4xx->2xx|$.message
Issue-Key: timestream-influxdb|ListDbBackups|4xx->2xx|status
Issue-Key: timestream-influxdb|RebootDbCluster|4xx->4xx|$.message
Issue-Related: 20261229T153119Z-timestream-influxdb-resource-not-found-errors-answer-http.md
Issue-Finder-Service: com.amazonaws.timestreaminfluxdb#AmazonTimestreamInfluxDB
Issue-Trace-Services: com.amazonaws.timestreaminfluxdb#AmazonTimestreamInfluxDB
Issue-Commit: 4febe03ecbc931b5bf734b1951e2efbdf29c822c

# timestream-influxdb: input validation raises the wrong exception type, mis-words its messages, and skips nextToken entirely

> _Note: this issue was identified against the code base at commit `4febe03ecbc931b5bf734b1951e2efbdf29c822c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDbBackup

## Description
This bundle carries 6 causes, all in the emulator's request-validation layer for Timestream for InfluxDB: a constraint that is checked too late (or not at all), and validation messages whose fixed text does not match what AWS emits.

Cause 1 of 6: an over-long tag KEY on CreateDbBackup is not validated at all — the request reaches resource lookup first.
AWS: Smithy: CreateDbBackup.tags targets RequestTagMap, key TagKey @length 1..128. Recorded behavior: status 400, __type 'com.amazon.coral.service#InvalidParameterValueException', message 'Invalid Tag Key' (wholly fixed text — AWS does not interpolate the offending key). AWS evaluates tag constraints BEFORE it resolves dbResourceId, so a bad tag key is reported even when the resource does not exist.
Emulator: status 404, __type 'ResourceNotFoundException', message 'DB resource <dbResourceId> not found' — the tag key is never examined.
Why: a client that sent a too-long tag key is told its resource is missing; it will go create/look up the resource and resend the same invalid tags forever instead of fixing the key.
Fix: CreateDbBackup input validation — validate tags (key length) before the dbResourceId lookup in the handler, and raise InvalidParameterValueException.
Traces: timestream-influxdb-create-db-backup-tag-key-length-refused#task#1.

Cause 2 of 6: an over-long tag VALUE on CreateDbBackup is reported as the wrong exception with the wrong message.
AWS: Smithy: RequestTagMap value TagValue @length 0..256. Recorded behavior: status 400, __type 'com.amazon.coral.service#InvalidParameterValueException', message 'Invalid Tag Value' (wholly fixed text; the member name and the offending value are NOT interpolated).
Emulator: status 400 but __type 'ValidationException' and message "1 validation error(s) detected: Value at 'tags.<key>' failed to satisfy constraint: Member must have length less than or equal to 256".
Why: the SDK surfaces a ValidationException where AWS surfaces InvalidParameterValueException, so a caller's tag-specific error handling never fires; the message text also differs completely.
Fix: CreateDbBackup tag validation — tag constraint failures must be emitted as InvalidParameterValueException with AWS's fixed wording, not routed through the generic Smithy constraint reporter.
Traces: timestream-influxdb-create-db-backup-tag-value-length-bound#task#1.

Cause 3 of 6: ListDbBackups accepts an invalid nextToken and answers 200.
AWS: Smithy: ListDbBackups.nextToken targets NextToken @length min 1; error ValidationException. Recorded behavior: status 400, __type 'com.amazon.aws.timestream.kronos.service.exceptions#ValidationException', message 'Invalid input for nextToken. Provide a valid nextToken value.' (wholly fixed text). A nextToken the service did not mint is rejected, not ignored.
Emulator: status 200 with a normal result page; no __type and no message at all.
Why: this is the worst of the six — a client paginating with a corrupted or foreign token silently restarts at page one and quietly re-reads or skips backups instead of being told the token is bad.
Fix: ListDbBackups handler/pagination state — validate and reject an unrecognised nextToken with ValidationException instead of falling back to an unpaginated scan.
Traces: timestream-influxdb-list-db-backups-next-token-length#task#2.

Cause 4 of 6: multi-error validation messages are joined with the wrong separator.
AWS: Recorded behavior (ListTagsForResource with an empty resourceArn, which violates both @length min 1 and the Arn @pattern): status 400 and a single message that concatenates the per-member clauses with a bare comma and NO space — "2 validation error(s) detected: Value at 'resourceArn' failed to satisfy constraint: Member must have length greater than or equal to 1,Value at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". Fixed text: the 'N validation error(s) detected: ' prefix, each clause's wording, and the ',' joiner; variables are the member path, the bound and the pattern taken from the model.
Emulator: identical content but joined with '; ' (semicolon + space).
Why: any client or test that splits or matches AWS's message to enumerate the failing members mis-parses the emulator's.
Fix: the shared validation-message serializer — join clauses with ',' and no space.
Traces: timestream-influxdb-list-tags-for-resource-arn-length-bounds#task#1.

Cause 5 of 6: a bad LIST MEMBER is reported per-element instead of as AWS's aggregated member constraint.
AWS: Smithy: RebootDbCluster.instanceIds targets DbInstanceIdList (@length 0..3) whose member DbInstanceId is @length 3..64, @pattern ^[a-zA-Z0-9]+$. Recorded behavior: status 400 and message "1 validation error detected: Value at 'instanceIds' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 64, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: [a-zA-Z0-9]+]". Three pieces of fixed text matter: the prefix is 'N validation error detected' with NO '(s)', the path is the LIST member name alone ('instanceIds', not an indexed element path), and the element constraints are aggregated into one bracketed list in that order (max length, min length, pattern).
Emulator: "1 validation error(s) detected: Value at 'instanceIds.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9]+" — '(s)' present, an indexed path, and only the one constraint that happened to fail.
Why: the message points at a path AWS never emits, so clients keying off the member name mis-attribute the failure; the aggregated constraint list AWS gives the caller is lost.
Fix: the validation-message serializer's handling of list-member constraints (collapse to the list member name and aggregate the element constraints), reached from RebootDbCluster's input validation.
Traces: timestream-influxdb-reboot-db-cluster-instance-ids-pattern#task#1.

Cause 6 of 6: an out-of-set ENUM is reported with the wrong clause shape and value order.
AWS: Smithy: RestoreFromDbBackup.deploymentType targets ResourceDeploymentType, modelled values [SINGLE_AZ, WITH_MULTIAZ_STANDBY, MULTI_NODE_READ_REPLICAS]. Recorded behavior: status 400 and message '1 validation error(s) detected: Member deploymentType must satisfy enum value set: [SINGLE_AZ, MULTI_NODE_READ_REPLICAS, WITH_MULTIAZ_STANDBY]'. Fixed text: 'Member <memberName> must satisfy enum value set: [...]' — AWS does NOT use the "Value at '<member>' failed to satisfy constraint:" framing for enums; recorded behavior only for the value ORDER, which the recording shows as SINGLE_AZ, MULTI_NODE_READ_REPLICAS, WITH_MULTIAZ_STANDBY (not the model's declaration order). The variable parts are the member name and the enum's value set.
Emulator: "1 validation error(s) detected: Value at 'deploymentType' failed to satisfy constraint: Member must satisfy enum value set: [SINGLE_AZ, WITH_MULTIAZ_STANDBY, MULTI_NODE_READ_REPLICAS]" — generic constraint framing and the values in model-declaration order.
Why: a caller reading the accepted values out of the error text sees a differently-worded sentence in a different order, so message-driven remediation and golden-output tests diverge.
Fix: the validation-message serializer's enum clause (emit 'Member <name> must satisfy enum value set: [...]' and the recorded value order), reached from RestoreFromDbBackup's input validation.
Traces: timestream-influxdb-restore-from-db-backup-deployment-type-enum#task#1, #task#2.

None of the three open timestream-influxdb issues (TagResource 501 stub, the CloudFormation resource-type issue, the InfluxDB v2 /api/v2/query 501 issue) covers these: every operation here is implemented and answers, it validates wrongly.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200). Expected (recorded AWS) vs actual (emulator):
1. CreateDbBackup, timestream-influxdb-create-db-backup-tag-key-length-refused#task#1: expected 400 / __type 'com.amazon.coral.service#InvalidParameterValueException' / 'Invalid Tag Key'; actual 404 / 'ResourceNotFoundException' / 'DB resource sim2reale5064049e5d431ee not found'.
2. CreateDbBackup, timestream-influxdb-create-db-backup-tag-value-length-bound#task#1: expected 400 / 'com.amazon.coral.service#InvalidParameterValueException' / 'Invalid Tag Value'; actual 400 / 'ValidationException' / "1 validation error(s) detected: Value at 'tags.sim2real' failed to satisfy constraint: Member must have length less than or equal to 256".
3. ListDbBackups, timestream-influxdb-list-db-backups-next-token-length#task#2: expected 400 / 'com.amazon.aws.timestream.kronos.service.exceptions#ValidationException' / 'Invalid input for nextToken. Provide a valid nextToken value.'; actual 200 with no __type and no message.
4. ListTagsForResource, timestream-influxdb-list-tags-for-resource-arn-length-bounds#task#1: both 400; expected joins the two clauses with ',' (no space), actual joins with '; '.
5. RebootDbCluster, timestream-influxdb-reboot-db-cluster-instance-ids-pattern#task#1: both 400; expected "1 validation error detected: Value at 'instanceIds' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 64, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: [a-zA-Z0-9]+]"; actual "1 validation error(s) detected: Value at 'instanceIds.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9]+".
6. RestoreFromDbBackup, timestream-influxdb-restore-from-db-backup-deployment-type-enum#task#1 (+#task#2): both 400; expected '1 validation error(s) detected: Member deploymentType must satisfy enum value set: [SINGLE_AZ, MULTI_NODE_READ_REPLICAS, WITH_MULTIAZ_STANDBY]'; actual "1 validation error(s) detected: Value at 'deploymentType' failed to satisfy constraint: Member must satisfy enum value set: [SINGLE_AZ, WITH_MULTIAZ_STANDBY, MULTI_NODE_READ_REPLICAS]".
The tag key 'sim2real', the resource id and the backup id above are this recording's values filling the templates, not requirements.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus) and read the timestream-influxdb divergences.
3. Or by hand, awsJson1_0 against the data listener (service AmazonTimestreamInfluxDB):
   a. CreateDbBackup with a 129-character tag key and any dbResourceId -> expect 400 InvalidParameterValueException 'Invalid Tag Key'; observe 404 ResourceNotFoundException.
   b. CreateDbBackup with a 257-character tag value -> expect 400 InvalidParameterValueException 'Invalid Tag Value'; observe 400 ValidationException with constraint prose.
   c. ListDbBackups with nextToken set to a string the emulator never minted -> expect 400 ValidationException 'Invalid input for nextToken. Provide a valid nextToken value.'; observe 200 and a first page.
   d. ListTagsForResource with resourceArn='' -> compare the clause joiner in the message (',' vs '; ').
   e. RebootDbCluster with instanceIds containing an element that violates the member pattern -> compare path and constraint aggregation.
   f. RestoreFromDbBackup with deploymentType set to an unmodelled value -> compare the enum clause wording and value order.
