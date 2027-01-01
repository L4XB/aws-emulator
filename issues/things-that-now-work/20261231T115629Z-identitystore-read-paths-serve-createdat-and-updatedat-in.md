Issue-Source: trace-sweep-divergence
Issue-Trace: identitystore-create-group-display-name-space-separators
Issue-Step: task#5
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: identitystore-create-group-display-name-space-separators identitystore-delete-group-revision-length-bounds identitystore-create-user-address-country-control-character-rejected identitystore-create-user-address-locality-character-class identitystore-create-user-address-type-control-character-rejected identitystore-create-user-display-name-format-character-rejected identitystore-create-user-display-name-length-bound-rejected identitystore-create-user-email-value-control-character-rejected identitystore-create-user-email-value-length-limit-refused identitystore-create-user-given-name-character-class identitystore-create-user-honorific-suffix-separators identitystore-create-user-locale-character-class identitystore-create-user-middle-name-em-space-rejected identitystore-create-user-name-formatted-length-limit-refused identitystore-create-user-postal-code-length-bound identitystore-create-user-profile-url-control-character-rejected identitystore-create-user-role-type-control-character-rejected identitystore-create-user-role-value-control-characters identitystore-create-user-street-address-vertical-tab-rejected identitystore-create-user-timezone-length-bounds identitystore-create-user-two-emails-over-limit-rejected identitystore-describe-user-extensions-count-bounds identitystore-describe-user-malformed-user-id-rejected identitystore-create-group-membership-user-id-pattern-refused identitystore-group-membership-group-id-arn-resource-type identitystore-list-groups-filter-attribute-path-digit-rejected identitystore-list-groups-filter-attribute-path-length-bound identitystore-list-groups-filter-attribute-value-length-bound identitystore-list-groups-two-filters-rejected
Issue-Shape-Id: com.amazonaws.identitystore#AWSIdentityStore
Issue-Key: identitystore|DescribeGroup|2xx->2xx|$.CreatedAt
Issue-Key: identitystore|DescribeGroup|2xx->2xx|$.UpdatedAt
Issue-Key: identitystore|DescribeUser|2xx->2xx|$.CreatedAt
Issue-Key: identitystore|DescribeUser|2xx->2xx|$.UpdatedAt
Issue-Key: identitystore|ListGroupMemberships|2xx->2xx|$.GroupMemberships[*].CreatedAt
Issue-Key: identitystore|ListGroupMemberships|2xx->2xx|$.GroupMemberships[*].UpdatedAt
Issue-Key: identitystore|ListGroups|2xx->2xx|$.Groups[*].CreatedAt
Issue-Key: identitystore|ListGroups|2xx->2xx|$.Groups[*].UpdatedAt
Issue-Finder-Service: com.amazonaws.identitystore#AWSIdentityStore
Issue-Trace-Services: com.amazonaws.identitystore#AWSIdentityStore
Issue-Commit: c5e11236a03a5e3f4a2ad3a38d7e90ed3a0a092a

# identitystore read paths serve CreatedAt and UpdatedAt in a form the recorded service never returns

> _Note: this issue was identified against the code base at commit `c5e11236a03a5e3f4a2ad3a38d7e90ed3a0a092a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeGroup

## Description
Four causes, one shared fault: every identitystore read path that returns a resource record renders the modelled DateType members CreatedAt/UpdatedAt as a bare epoch-seconds floating point number with sub-millisecond precision, and that rendering does not satisfy the shape the recorded response carries for those members. The fixtures do not assert a literal timestamp (the value is per-run), so the mismatch is in the FORM of the value, not in a clock difference: a per-run clock difference is exactly what a shaped assertion tolerates. All four causes are the same record-to-modelled-shape conversion reached through four operations.

Cause 1 of 4 — DescribeGroup.
AWS: recorded behavior only. Smithy: DescribeGroup output members CreatedAt and UpdatedAt both target com.amazonaws.identitystore#DateType (type timestamp, no @timestampFormat override; the service protocol is awsJson1_1). The model constrains the member's type but says nothing about its rendering, so the recording is the requirement: it carries CreatedAt and UpdatedAt as a shaped (per-run) timestamp value, recorded as not-literally-asserted, and that shape is what the emulator has to reproduce.
Emulator: DescribeGroup answers HTTP 200 (correct) with "CreatedAt": 1798716936.2465475 and "UpdatedAt": 1798716936.2465475 — an epoch-seconds float carrying seven fractional digits, i.e. sub-millisecond precision, and byte-identical for both members on a freshly created group. The replay reports: $.CreatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1798716936.2465475) and the same for $.UpdatedAt.
Why: a client that deserializes the response with an AWS SDK gets a timestamp the recorded service would not have produced; anything that round-trips, formats or compares those fields (an audit export, a "last changed" display, a diff between two reads) sees a value of the wrong form. Hypothesis: the emulator writes SystemTime::now()'s full duration-since-epoch as f64 instead of rendering DateType the way the recorded service renders it.
Fix: the record-to-modelled-shape conversion in the identitystore crate's state module — the one place that turns a stored group/user/membership record's timestamps into the modelled DateType — together with the awsJson1_1 timestamp serialization it feeds. It is one helper shared by all four causes, so one change closes all four.
Traces: identitystore-create-group-display-name-space-separators#task#5 (also identitystore-delete-group-revision-length-bounds#task#8).

Cause 2 of 4 — DescribeUser, same members, same rendering.
AWS: recorded behavior only; Smithy: DescribeUser output CreatedAt/UpdatedAt target DateType (timestamp).
Emulator: HTTP 200 with $.CreatedAt and $.UpdatedAt both 1798717321.829754, diverging from the recorded shape for those members.
Why / Fix: as Cause 1 — this is the widest-blast-radius cause, 21 fixtures reach it.
Traces: identitystore-create-user-address-country-control-character-rejected#task#6 (21 fixtures in the cluster, e.g. identitystore-create-user-locale-character-class#task#6, identitystore-describe-user-malformed-user-id-rejected#task#5).

Cause 3 of 4 — ListGroupMemberships, on the membership records inside the list.
AWS: recorded behavior only; the GroupMembership records in the recorded page carry shaped CreatedAt/UpdatedAt values.
Emulator: HTTP 200 with $.GroupMemberships[0].CreatedAt and $.GroupMemberships[0].UpdatedAt both 1798717404.3315654.
Why / Fix: as Cause 1, reached through the membership record's conversion on the list path.
Traces: identitystore-create-group-membership-user-id-pattern-refused#task#7 (also identitystore-group-membership-group-id-arn-resource-type#task#8).

Cause 4 of 4 — ListGroups, on the group records inside the list.
AWS: recorded behavior only; the Group records in the recorded page carry shaped CreatedAt/UpdatedAt values.
Emulator: HTTP 200 with $.Groups[0].CreatedAt and $.Groups[0].UpdatedAt both 1798717544.565155.
Why / Fix: as Cause 1, reached through the group record's conversion on the list path — so a fix applied only to DescribeGroup would leave the list paths diverging.
Traces: identitystore-list-groups-filter-attribute-path-digit-rejected#task#4 (also identitystore-list-groups-two-filters-rejected#task#4, identitystore-list-groups-filter-attribute-value-length-bound#task#6).

No open issue covers this: the five open identitystore issues concern extension names on CreateUser, the missing RequestId on refusals, instance CREATE_IN_PROGRESS, the ConflictException HTTP status and an UpdateUser message — none of them touches timestamp rendering on the read paths.

## Evidence
Replay of simparity-wire-aws-v1 (emulator up, /__admin/health 200). Four mismatch clusters, all status 200 -> 200, all on CreatedAt/UpdatedAt:

1. service=identitystore|DescribeGroup|status=200->200|keys=$.CreatedAt,$.UpdatedAt — fixture identitystore-create-group-display-name-space-separators step task#5, 2 fixtures affected.
   $.CreatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1798716936.2465475)
   $.UpdatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1798716936.2465475)

2. service=identitystore|DescribeUser|status=200->200|keys=$.CreatedAt,$.UpdatedAt — fixture identitystore-create-user-address-country-control-character-rejected step task#6, 21 fixtures affected.
   $.CreatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1798717321.829754)
   $.UpdatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1798717321.829754)

3. service=identitystore|ListGroupMemberships|status=200->200|keys=$.GroupMemberships[0].CreatedAt,$.GroupMemberships[0].UpdatedAt — fixture identitystore-create-group-membership-user-id-pattern-refused step task#7, 2 fixtures affected.
   got 1798717404.3315654 for both.

4. service=identitystore|ListGroups|status=200->200|keys=$.Groups[0].CreatedAt,$.Groups[0].UpdatedAt — fixture identitystore-list-groups-filter-attribute-path-digit-rejected step task#4, 4 fixtures affected.
   got 1798717544.565155 for both.

Model reference: smithy_query(query="shape", shape="DateType") on services/service-com-amazonaws-identitystore-awsidentitystore/smithy-model/com-amazonaws-identitystore-awsidentitystore.json reports {"type": "timestamp"} with no @timestampFormat; smithy_query(query="operation", operation="DescribeGroup,DescribeUser") shows CreatedAt/UpdatedAt targeting it on both outputs. The concrete floats above are per-run values of THIS replay and are not themselves the requirement — the requirement is the form the recording shows.

## Steps to Reproduce
1. Resolve the account's IAM Identity Center instance and its IdentityStoreId (sso-admin ListInstances).
2. identitystore CreateGroup(IdentityStoreId=<store>, DisplayName=<name>) and note the GroupId.
3. identitystore DescribeGroup(IdentityStoreId=<store>, GroupId=<id>) and inspect the raw JSON body: CreatedAt and UpdatedAt come back as an epoch-seconds float with sub-millisecond precision (e.g. 1798716936.2465475), identical for both members.
4. Repeat with CreateUser + DescribeUser, with CreateGroupMembership + ListGroupMemberships (inspect GroupMemberships[0]) and with ListGroups (inspect Groups[0]) — the same rendering appears on all four read paths.
5. Compare each against the recorded response for the same step: the recording's value for those members is shaped and is not what the emulator emits.
