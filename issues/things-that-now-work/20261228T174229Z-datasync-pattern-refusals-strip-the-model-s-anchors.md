Issue-Source: trace-sweep-divergence
Issue-Trace: datasync-agent-dependent-location-validation
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datasync-agent-dependent-location-validation datasync-azure-blob-location-update datasync-efs-create-location-validation
Issue-Shape-Id: com.amazonaws.datasync#FmrsService
Issue-Key: datasync|CreateLocationNfs|4xx->4xx|$.message
Issue-Key: datasync|UpdateLocationAzureBlob|4xx->4xx|$.message
Issue-Key: datasync|CreateLocationEfs|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.datasync#FmrsService
Issue-Trace-Services: com.amazonaws.datasync#FmrsService
Issue-Commit: 375f61c7347964652fbeaf0f50427a30ce1a21dd

# datasync: pattern refusals strip the model's ^/$ anchors from the quoted expression (3 causes)

> _Note: this issue was identified against the code base at commit `375f61c7347964652fbeaf0f50427a30ce1a21dd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLocationNfs

## Description
Three net-new root causes on the DataSync surface, all one shared fault seen on three different operations: when the pre-handler validation layer refuses a value for a @pattern constraint, the clause 'Member must satisfy regular expression pattern: <expression>' quotes the expression with the model's leading '^' and trailing '$' REMOVED, while AWS quotes it as the member's @pattern trait declares it, anchors included. Status (400) and error code match on all three; the only diverging key is $.message, and only the expression inside it. Each operation/member is a separate cause because each is a separate member whose recorded expression the emulator renders wrongly, and a fixer must re-replay all three.

The rendering is a deliberate, documented global strip: services/service-com-amazonaws-datasync-fmrsservice/src/service/refusal.rs module doc lines 53-57 states that the expression is quoted 'without the `^`/`$` pair the model wraps around it', via service_common::validation::unanchored (imported at refusal.rs line 84). That unconditional strip is what these three causes expose: the corpus records AWS quoting these three members' expressions WITH the anchors, so the quoted text must reproduce the member's declared expression, not a globally de-anchored form.

=== Cause 1 of 3: CreateLocationNfs refuses an empty Subdirectory with the anchors stripped off NfsSubdirectory's expression (fixture datasync-agent-dependent-location-validation, step task#5) ===
AWS: Smithy: CreateLocationNfs input member Subdirectory is @required and targets com.amazonaws.datasync#NfsSubdirectory with @length min 0 max 4096 and @pattern ^[a-zA-Z0-9_\-\+\./\(\)\p{Zs}]+$ (model services/service-com-amazonaws-datasync-fmrsservice/smithy-model/com-amazonaws-datasync-fmrsservice.json); the operation models InvalidRequestException (400) and InternalException (500). A Subdirectory that does not match is refused before the handler runs with HTTP 400 and the validation envelope AWS words as "<N> validation error(s) detected: Value '<value>' at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <expression>". Fixed text is that whole sentence; the variable slots are the violation count, the value the request carried, the wire member name as the request spells it (lower-camel 'subdirectory'), and the expression. Recorded behavior shows AWS filling the last slot with the member's declared expression VERBATIM, anchors included: ^[a-zA-Z0-9_\-\+\./\(\)\p{Zs}]+$.
Emulator: same 400, same code, but the clause ends '...regular expression pattern: [a-zA-Z0-9_\-\+\./\(\)\p{Zs}]+' — the leading ^ and trailing $ removed.
Why: the refusal message is part of the contract. A client or SDK fixture asserting on the text sees a sentence AWS never sent, and tooling that lifts the expression out of the message to re-validate client-side compiles a FIND expression where AWS published a whole-value match — so a value such as 'bad\u0000/dir' that matches only a substring is accepted client-side and then refused by AWS.
Fix: the pattern-requirement clause rendering in this service's refusal wording (services/service-com-amazonaws-datasync-fmrsservice/src/service/refusal.rs, the in_pattern_first_order clause and its use of service_common::validation::unanchored) must quote the member's declared expression as the model states it rather than de-anchoring it. Not the check itself, which already runs the anchored expression.
Traces: datasync-agent-dependent-location-validation#task#5.

=== Cause 2 of 3: UpdateLocationAzureBlob refuses an empty sasConfiguration.token with the anchors stripped off AzureBlobSasToken's expression (fixture datasync-azure-blob-location-update, step task#6) ===
AWS: Smithy: UpdateLocationAzureBlob input member SasConfiguration targets com.amazonaws.datasync#AzureBlobSasConfiguration, whose @required member Token targets com.amazonaws.datasync#AzureBlobSasToken with @length min 1 max 255, @pattern ^.+$ and @sensitive; errors InvalidRequestException (400), InternalException (500). An empty token breaks BOTH requirements, so AWS answers 400 with a two-clause envelope: "2 validation errors detected: Value at 'sasConfiguration.token' failed to satisfy constraint: Member must satisfy regular expression pattern: ^.+$; Value at 'sasConfiguration.token' failed to satisfy constraint: Member must have length greater than or equal to 1". Fixed text is that sentence pair (note the value itself is elided because the member is @sensitive, and the pattern clause is stated first); variable slots are the violation count, the nested wire path ('sasConfiguration.token'), the expression and the length bound (1, the member's @length min). Recorded behavior: the expression slot carries ^.+$ with anchors.
Emulator: same 400, same code, same clause order and same length clause, but the first clause ends '...regular expression pattern: .+' instead of '^.+$'.
Why: as cause 1 — and here the de-anchored form is semantically empty: '.+' as a find expression matches any string containing any character, which is what the anchored form already means, so a client re-deriving the rule learns nothing it can enforce, while the asserted text still differs from AWS's.
Fix: same component as cause 1.
Traces: datasync-azure-blob-location-update#task#6.

=== Cause 3 of 3: CreateLocationEfs refuses a malformed ec2Config.subnetArn with the anchors stripped off Ec2SubnetArn's expression (fixture datasync-efs-create-location-validation, step task#2) ===
AWS: Smithy: CreateLocationEfs input member Ec2Config is @required and targets com.amazonaws.datasync#Ec2Config, whose @required member SubnetArn targets com.amazonaws.datasync#Ec2SubnetArn with @length min 0 max 128 and @pattern ^arn:(aws|aws-cn|aws-us-gov|aws-eusc|aws-iso|aws-iso-b):ec2:[a-z\-0-9]*:[0-9]{12}:subnet/subnet-[a-f0-9]+$; errors InvalidRequestException (400), InternalException (500). A value that is not such an ARN is refused with HTTP 400 and the same envelope, with the nested wire path 'ec2Config.subnetArn' in the member slot, the submitted value quoted (this member is not sensitive) and the declared expression in the expression slot, anchors included. Note this is an EC2 subnet ARN, not one of this service's own DataSync ARNs, so it correctly keeps the framework's constraint clause rather than this service's 'Invalid parameter: DataSync ARN ...' sentence — only the quoted expression diverges.
Emulator: same 400, same code, but the clause ends '...regular expression pattern: arn:(aws|aws-cn|aws-us-gov|aws-eusc|aws-iso|aws-iso-b):ec2:[a-z\-0-9]*:[0-9]{12}:subnet/subnet-[a-f0-9]+' with the anchors removed.
Why: as cause 1, and most damaging here: de-anchored, the ARN expression matches any string merely CONTAINING a subnet ARN, so a client re-validating with the published expression accepts values AWS refuses.
Fix: same component as cause 1.
Traces: datasync-efs-create-location-validation#task#2.

Relation to open issues: open issue 20261227T050628Z-datasync-2-causes-pattern-constraint-refusals-quote-the.md covers the SAME clause from the opposite direction — its cause 1 records ListTaskExecutions' nextToken message quoting [a-zA-Z0-9=_-]+ WITHOUT anchors where the emulator then sent them, and asked for a strip. The replay reports that cluster as passing now and reports these three as owned_by [], i.e. not covered by it. Taken together the two issues say the rendering cannot be a global policy in either direction: the quoted text must reproduce what AWS sends for each member (anchors kept for NfsSubdirectory, AzureBlobSasToken and Ec2SubnetArn; absent for the ListTaskExecutions NextToken clause that issue describes), so whoever fixes this must satisfy both without re-breaking the other. The other open DataSync issue 20261029T180920Z-datasync-task-reads-never-settle-to-available-omit.md owns the task-read surface (it owns this replay's DescribeTask $.Name cluster) and the cloudformation__datasync issues concern CloudFormation resource types; none covers any cause here.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout (emulator_up=true, /__admin/health 200 and the :38035 data listener accepting; 18 fixtures replayed, 220 steps, 211 passed, 9 mismatched, 0 errored, 0 blocked, score 95.9%). Five verdict=mismatch clusters; two carry owned_by and are skipped. The three below carry stub_path "" and owned_by [], affected_count 1 each:

1) Cause 1 — fixture datasync-agent-dependent-location-validation, step task#5, operation CreateLocationNfs, expected_status 400 / actual_status 400, divergence_key service=datasync|CreateLocationNfs|status=400->400|keys=$.message:
   $.message: value_mismatch
   expected: "1 validation error detected: Value '' at 'subdirectory' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9_\\-\\+\\./\\(\\)\\p{Zs}]+$"
   actual:   "1 validation error detected: Value '' at 'subdirectory' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_\\-\\+\\./\\(\\)\\p{Zs}]+"
   Message anatomy: fixed text = "1 validation error detected: Value '" … "' at '" … "' failed to satisfy constraint: Member must satisfy regular expression pattern: " …; variable = violation count (1), submitted value (here the empty string, from the request), wire member name ('subdirectory', from the request/model), expression (from the member's @pattern). ONLY the expression diverges: the ^ prefix and $ suffix are missing.

2) Cause 2 — fixture datasync-azure-blob-location-update, step task#6, operation UpdateLocationAzureBlob, expected_status 400 / actual_status 400, divergence_key service=datasync|UpdateLocationAzureBlob|status=400->400|keys=$.message:
   expected: "2 validation errors detected: Value at 'sasConfiguration.token' failed to satisfy constraint: Member must satisfy regular expression pattern: ^.+$; Value at 'sasConfiguration.token' failed to satisfy constraint: Member must have length greater than or equal to 1"
   actual:   same sentence pair with the first clause ending "pattern: .+".
   The length clause, the clause ORDER (pattern first), the elision of the @sensitive value and the status/code all match.

3) Cause 3 — fixture datasync-efs-create-location-validation, step task#2, operation CreateLocationEfs, expected_status 400 / actual_status 400, divergence_key service=datasync|CreateLocationEfs|status=400->400|keys=$.message:
   expected: "1 validation error detected: Value 'not-an-arn' at 'ec2Config.subnetArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:(aws|aws-cn|aws-us-gov|aws-eusc|aws-iso|aws-iso-b):ec2:[a-z\\-0-9]*:[0-9]{12}:subnet/subnet-[a-f0-9]+$"
   actual:   the same sentence with the expression de-anchored (no leading ^, no trailing $).
   'not-an-arn' is the value the request carried and is a slot, not a requirement.

Code grounding: services/service-com-amazonaws-datasync-fmrsservice/src/service/refusal.rs — module doc lines 49-57 declares the pattern clause is stated first and that the expression is quoted 'without the `^`/`$` pair the model wraps around it', naming service_common::validation::unanchored as the single home of that rendering; the import is at line 84 (service_common::validation::{..., unanchored, ...}) alongside in_pattern_first_order from service_common::validation_message (lines 86-88). The strip is applied to every patterned member this layer refuses, so every non-ARN and non-DataSync-ARN @pattern member of the service renders the same way — these three are the members the corpus exercises.

Model grounding (services/service-com-amazonaws-datasync-fmrsservice/smithy-model/com-amazonaws-datasync-fmrsservice.json, via smithy_query): NfsSubdirectory = string @length 0..4096 @pattern ^[a-zA-Z0-9_\-\+\./\(\)\p{Zs}]+$ (CreateLocationNfs.Subdirectory, @required); AzureBlobSasConfiguration.Token -> AzureBlobSasToken = string @length 1..255 @pattern ^.+$ @sensitive, @required; Ec2Config.SubnetArn -> Ec2SubnetArn = string @length 0..128 @pattern ^arn:(aws|aws-cn|aws-us-gov|aws-eusc|aws-iso|aws-iso-b):ec2:[a-z\-0-9]*:[0-9]{12}:subnet/subnet-[a-f0-9]+$, @required. All three operations model InvalidRequestException (client, httpError 400) and InternalException (server, httpError 500). In every case the expression the recording quotes is byte-for-byte the model's @pattern trait, which is the requirement; the emulator's de-anchored rendering is not.

## Steps to Reproduce
Boot the emulator from this checkout (cargo run -p aws-emulator-router) and point a DataSync client at the data listener.

Cause 1: call CreateLocationNfs with Subdirectory="" (the fixture also supplies ServerHostname and OnPremConfig). Observe HTTP 400 / InvalidRequestException whose message ends 'Member must satisfy regular expression pattern: [a-zA-Z0-9_\-\+\./\(\)\p{Zs}]+' where AWS ends it with the anchored '^[a-zA-Z0-9_\-\+\./\(\)\p{Zs}]+$'. Replay: datasync-agent-dependent-location-validation#task#5

Cause 2: create an Azure Blob location, then call UpdateLocationAzureBlob on its LocationArn with SasConfiguration={"Token": ""}. Observe HTTP 400 with two clauses whose first ends 'pattern: .+' where AWS sends 'pattern: ^.+$'. Replay: datasync-azure-blob-location-update#task#6

Cause 3: call CreateLocationEfs with a valid EfsFilesystemArn and Ec2Config={"SubnetArn": "not-an-arn", "SecurityGroupArns": [<one valid sg arn>]}. Observe HTTP 400 whose message quotes the subnet-ARN expression without its leading ^ and trailing $. Replay: datasync-efs-create-location-validation#task#2

After fixing, re-replay all three fixture steps AND datasync-list-task-executions-page-token-refusals#task#3 (owned by open issue 20261227T050628Z), since that step asserts the opposite rendering for ListTaskExecutions' nextToken clause.
