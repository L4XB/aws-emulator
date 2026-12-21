Issue-Source: trace-sweep-divergence
Issue-Trace: rds-mysql-parameter-group-memory-formulas-pending-reboot-read-back-as-user
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-mysql-parameter-group-memory-formulas-pending-reboot-read-back-as-user rds-postgres18-log-connections-list-parameter-values rds-parameter-group-tag-value-control-characters
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|ModifyDBParameterGroup|4xx->2xx|$.ErrorResponse
Issue-Key: rds|ModifyDBParameterGroup|4xx->2xx|status
Issue-Key: rds|DescribeDBParameters|2xx->2xx|$.DescribeDBParametersResponse.DescribeDBParametersResult.Parameters.Parameter
Issue-Key: rds|AddTagsToResource|4xx->2xx|$.ErrorResponse
Issue-Key: rds|AddTagsToResource|4xx->2xx|status
Issue-Key: rds|ListTagsForResource|2xx->2xx|$
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 3724f34bf9b53752bedffa9a38f8cf36322ca85e

# rds: invalid request values are stored instead of refused and are echoed back unescaped

> _Note: this issue was identified against the code base at commit `3724f34bf9b53752bedffa9a38f8cf36322ca85e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyDBParameterGroup

## Description
4 causes with one root: the emulator admits request values AWS refuses, persists them, and then serves them back — in the tag case producing a response body the client cannot parse.

Cause 1 of 4: ModifyDBParameterGroup accepts a malformed DBInstanceClassMemory formula.
AWS: Smithy: ModifyDBParameterGroup models only DBParameterGroupNotFoundFault (404) and InvalidDBParameterGroupStateFault (400); the value refusal is recorded behavior only — HTTP 400, ErrorResponse.Error.Type 'Sender', Error.Code 'InvalidParameterValue', and a message stating the submitted value does not match the permitted pattern for the parameter. The fixed part is the InvalidParameterValue/Sender classification and the 'does not match pattern' statement; the parameter name and rejected value are taken from the request.
Emulator: answers 200 with no ErrorResponse — the formula is accepted.
Why: a client that mistypes a formula macro (e.g. a misspelled DBInstanceClassMemory token) gets a success, and the parameter group reaches a state AWS would never have produced; the typo is only discovered at engine start, where the emulator gives no signal at all.
Fix: the ModifyDBParameterGroup handler's parameter-value validation, which must check formula values against the parameter's permitted pattern before storing.
Traces: rds-mysql-parameter-group-memory-formulas-pending-reboot-read-back-as-user#task#4.

Cause 2 of 4: DescribeDBParameters then reports the rejected parameter as a user override.
AWS: recorded behavior only — because the modify is refused, the Source=user read returns exactly the one legitimately-set parameter (innodb_buffer_pool_size, Source 'user', ApplyMethod 'pending-reboot', ParameterValue '{DBInstanceClassMemory*1/2}', DataType 'integer', AllowedValues '5242880-18446744073709551615').
Emulator: returns a two-element Parameter list, the second being the parameter carrying the malformed formula.
Why: the group's reported configuration contains a value AWS would not hold, so drift detection and config export both reproduce an impossible state.
Fix: downstream of cause 1 — parameter-group state must not contain the rejected entry; re-replay this step after fixing cause 1.
Traces: rds-mysql-parameter-group-memory-formulas-pending-reboot-read-back-as-user#task#5.

Cause 3 of 4: AddTagsToResource accepts control characters in a tag value.
AWS: Smithy: AddTagsToResource takes ResourceName and Tags (both required) and returns Unit; its 20 modeled errors are all not-found/invalid-state faults, so the value refusal is recorded behavior only — HTTP 400 with ErrorResponse.Error.Type 'Sender', Error.Code 'InvalidParameterValue' and the message "The input isn't valid. Input can't contain control characters." That sentence is fixed text with no variable part.
Emulator: answers 200 with no ErrorResponse, storing the tag.
Why: a client that passes through user-supplied text gets a success where AWS refuses, so the invalid tag enters the resource and every later read of it is corrupt (cause 4).
Fix: the AddTagsToResource handler's tag validation (reject any control character in a tag Key or Value).
Traces: rds-parameter-group-tag-value-control-characters#task#2.

Cause 4 of 4: ListTagsForResource emits the stored control characters into the XML body.
AWS: recorded behavior only — with the tag refused, ListTagsForResource answers 200 with a well-formed ListTagsForResourceResponse whose TagList holds only the valid tag, plus ResponseMetadata.RequestId.
Emulator: answers 200 with a body that cannot be parsed as the modeled response at all (the replay reports the whole document as a raw string): it writes the raw control characters into a <Value> element, and additionally repeats the xmlns attribute on the first <Tag> element but not on the second.
Why: the response is not valid XML for a client, so an SDK call fails to deserialize and the error surfaces as a protocol fault rather than as anything actionable — every subsequent tag read on that resource breaks.
Fix: the ListTagsForResource serializer (character-escaping and the uniform namespace declaration on list members), on top of refusing the value in cause 3.
Traces: rds-parameter-group-tag-value-control-characters#task#3.

## Evidence
rds-mysql-parameter-group-memory-formulas-pending-reboot-read-back-as-user#task#4 (also rds-postgres18-log-connections-list-parameter-values#task#8) ModifyDBParameterGroup — expected status 400 with $.ErrorResponse = {'Error': {'Type': 'Sender', 'Code': 'InvalidParameterValue', 'Message': 'value does not match pattern'}, 'RequestId': ...}; got status 200 and no ErrorResponse.

#task#5 DescribeDBParameters 200/200 — expected Parameters.Parameter to be the single innodb_buffer_pool_size row (Source 'user', ApplyMethod 'pending-reboot', ParameterValue '{DBInstanceClassMemory*1/2}'); got a 2-element list whose second entry is max_connections with ParameterValue '{DBInstanceClassMemry/12582880}' (the malformed macro).

rds-parameter-group-tag-value-control-characters#task#2 AddTagsToResource — expected status 400 with Error.Code 'InvalidParameterValue' and Message "The input isn't valid. Input can't contain control characters."; got status 200 and no ErrorResponse.

#task#3 ListTagsForResource 200/200 — expected the parsed ListTagsForResourceResponse with a single Tag; got an unparseable document: '<ListTagsForResourceResponse xmlns="http://rds.amazonaws.com/doc/2014-10-31/"><ListTagsForResourceResult><TagList><Tag xmlns="..."><Key>sim2real</Key><Value>...</Value></Tag><Tag><Key>label</Key><Value>a\x01b\x07c\x1fd</Value></Tag></TagList>...' — raw C0 control characters in <Value>, and xmlns present on the first <Tag> only.

## Steps to Reproduce
1. Replay fixture rds-mysql-parameter-group-memory-formulas-pending-reboot-read-back-as-user. At task#4, ModifyDBParameterGroup sets a parameter to a formula with a misspelled macro — observe HTTP 200 instead of 400 InvalidParameterValue. At task#5, DescribeDBParameters with Source=user returns that parameter alongside the legitimate one.
2. Replay fixture rds-parameter-group-tag-value-control-characters. At task#2, AddTagsToResource with a tag Value containing C0 control characters (e.g. \x01, \x07, \x1f) — observe HTTP 200 instead of 400 with "The input isn't valid. Input can't contain control characters.". At task#3, ListTagsForResource on the same resource returns a body holding raw control characters that no XML parser accepts.
