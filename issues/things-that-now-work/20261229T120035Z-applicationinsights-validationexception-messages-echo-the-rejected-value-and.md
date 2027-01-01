Issue-Source: trace-sweep-divergence
Issue-Trace: application-insights-add-workload-configuration-pattern
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: application-insights-add-workload-configuration-pattern application-insights-workload-group-name-pattern-validation application-insights-application-opsitem-topic-arn-length-bounds application-insights-application-tag-value-pattern application-insights-component-configuration-pattern application-insights-component-name-pattern-validation application-insights-list-components-next-token-length application-insights-list-components-page-size-bounds application-insights-log-pattern-name-length-bounds application-insights-log-pattern-set-name-length-bound application-insights-observation-id-length-bounds application-insights-ops-item-topic-stored-and-removed application-insights-recommendation-workload-name-length-bounds application-insights-recommendation-workload-name-pattern
Issue-Shape-Id: com.amazonaws.applicationinsights#EC2WindowsBarleyService
Issue-Key: applicationinsights|AddWorkload|4xx->4xx|$.message
Issue-Key: applicationinsights|CreateApplication|4xx->4xx|$.message
Issue-Key: applicationinsights|UpdateComponentConfiguration|4xx->4xx|$.message
Issue-Key: applicationinsights|CreateComponent|4xx->4xx|$.message
Issue-Key: applicationinsights|ListComponents|4xx->4xx|$.message
Issue-Key: applicationinsights|CreateLogPattern|4xx->4xx|$.message
Issue-Key: applicationinsights|DescribeObservation|4xx->4xx|$.message
Issue-Key: applicationinsights|UpdateApplication|4xx->4xx|$.message
Issue-Key: applicationinsights|DescribeComponentConfigurationRecommendation|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.applicationinsights#EC2WindowsBarleyService
Issue-Trace-Services: com.amazonaws.applicationinsights#EC2WindowsBarleyService
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# applicationinsights ValidationException messages echo the rejected value and re-anchor the pattern

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddWorkload

## Description
Every input-constraint refusal this service serves carries HTTP 400 / ValidationException with the right error count and the right per-member clauses, but the emulator renders two parts of the sentence differently from AWS, in the one shared message formatter. The two faults are:

  (F1) AWS writes the clause as "Value at '<member>' failed to satisfy constraint: ..." — it does NOT echo the rejected value. The emulator writes "Value '<the rejected value>' at '<member>' ...", inserting a quoted copy of the caller's input. Fixed text: "<N> validation error(s) detected: ", "Value at '", "' failed to satisfy constraint: Member must have length greater than or equal to ", "Member must have length less than or equal to ", "Member must satisfy regular expression pattern: ". Variable parts: N (the number of clauses), the member path from the request, and the bound/pattern from the model. The rejected value is NOT part of the template at all.

  (F2) For four members AWS renders the pattern clause WITHOUT the ^...$ anchors, while the emulator always prints the anchored form from its own trait. Which form AWS uses is per-member (recorded behavior only): 'configuration' and 'componentConfiguration' -> [\S\s]+ ; 'nextToken' -> .+ ; 'observationId' -> o-[0-9a-fA-F]{8}\-[0-9a-fA-F]{4}\-[0-9a-fA-F]{4}\-[0-9a-fA-F]{4}\-[0-9a-fA-F]{12} ; whereas 'componentName' -> ^[\d\w\-_\.+]*$ and 'opsItemSNSTopicArn' -> ^arn:aws(-\w+)*:[\w\d-]+:([\w\d-]*)?:[\w\d_-]*([:/].+)*$ keep their anchors.

Why (all causes): a client or SDK test that asserts on the refusal text never matches, and the emulator additionally reflects the caller's submitted value back into an error body where AWS never does — so a value that a client treats as sensitive appears in logs/telemetry that AWS would not have produced. Status (400) and error code (ValidationException) are correct throughout; only the message diverges.

Fix (all causes): the applicationinsights crate's shared constraint-violation message builder (the ValidationException renderer used by every operation's input validation) must drop the "'<value>' " fragment, and must source the pattern clause's text per member rather than reprinting its own anchored regex.

Cause 1 of 9: AddWorkload, member workloadConfiguration.configuration (empty string). Smithy: WorkloadConfiguration.Configuration @length min 1, @pattern ^[\S\s]+$; error ValidationException (client, httpError 400). AWS: "2 validation errors detected: Value at 'workloadConfiguration.configuration' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'workloadConfiguration.configuration' failed to satisfy constraint: Member must satisfy regular expression pattern: [\S\s]+". Emulator: "...Value '' at 'workloadConfiguration.configuration' ... pattern: ^[\S\s]+$" — both F1 and F2. Trace: application-insights-add-workload-configuration-pattern#task#6 (also application-insights-workload-group-name-pattern-validation#task#1).

Cause 2 of 9: CreateApplication, member opsItemSNSTopicArn (too short). Smithy: CreateApplication.OpsItemSNSTopicArn @length min 20 max 300. AWS: "1 validation error detected: Value at 'opsItemSNSTopicArn' failed to satisfy constraint: Member must have length greater than or equal to 20". Emulator inserts "'<arn>' " after "Value" (F1). Trace: application-insights-application-opsitem-topic-arn-length-bounds#task#1 (also #task#4, application-insights-application-tag-value-pattern#task#2).

Cause 3 of 9: UpdateComponentConfiguration, member componentConfiguration (empty string). Smithy: ComponentConfiguration @length min 1 max 10000, @pattern ^[\S\s]+$. AWS clause pattern text is [\S\s]+ and no value echo; emulator echoes '' and prints ^[\S\s]+$ — F1 and F2. Trace: application-insights-component-configuration-pattern#task#6.

Cause 4 of 9: CreateComponent, member componentName (contains a space). Smithy: CustomComponentName @pattern ^[\d\w\-_\.+]*$ @length 1..128. AWS: "1 validation error detected: Value at 'componentName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[\d\w\-_\.+]*$" — anchors kept here. Emulator echoes the value (F1 only). Trace: application-insights-component-name-pattern-validation#task#1.

Cause 5 of 9: ListComponents, member nextToken (empty string). Smithy: PaginationToken @length min 1 max 1024, @pattern ^.+$. AWS prints the pattern as .+ and no value; emulator echoes '' and prints ^.+$ — F1 and F2. Trace: application-insights-list-components-next-token-length#task#11 (also #task#12, application-insights-list-components-page-size-bounds#task#11, #task#12).

Cause 6 of 9: CreateLogPattern, member patternName (over the maximum). Smithy: LogPatternName @length min 1 max 50. AWS: "1 validation error detected: Value at 'patternName' failed to satisfy constraint: Member must have length less than or equal to 50". Emulator echoes the submitted name (F1). Trace: application-insights-log-pattern-name-length-bounds#task#5 (also #task#6, application-insights-log-pattern-set-name-length-bound#task#4, #task#5).

Cause 7 of 9: DescribeObservation, member observationId (37 chars, malformed). Smithy: ObservationId @length min 38 max 38, @pattern ^o-[0-9a-fA-F]{8}\-[0-9a-fA-F]{4}\-[0-9a-fA-F]{4}\-[0-9a-fA-F]{4}\-[0-9a-fA-F]{12}$. AWS emits both clauses with no value echo and with the UNANCHORED pattern; emulator echoes the id twice and prints the anchored pattern — F1 and F2. Trace: application-insights-observation-id-length-bounds#task#1 (also #task#2).

Cause 8 of 9: UpdateApplication, member opsItemSNSTopicArn (not ARN-shaped). Smithy: UpdateApplication.OpsItemSNSTopicArn @pattern ^arn:aws(-\w+)*:[\w\d-]+:([\w\d-]*)?:[\w\d_-]*([:/].+)*$. AWS keeps the anchors and omits the value; emulator echoes the value (F1 only). Trace: application-insights-ops-item-topic-stored-and-removed#task#4.

Cause 9 of 9: DescribeComponentConfigurationRecommendation, member workloadName (over the maximum). Smithy: WorkloadName @length min 1 max 12. AWS: "1 validation error detected: Value at 'workloadName' failed to satisfy constraint: Member must have length less than or equal to 12". Emulator echoes the submitted name (F1). Trace: application-insights-recommendation-workload-name-length-bounds#task#7 (also #task#8, application-insights-recommendation-workload-name-pattern#task#6).

Related but NOT covering: open issues 20261229T112424Z-personalize-2-net-new-causes-an-off-list and 20261229T074721Z-firehose-2-net-new-causes-in-input-constraint describe the same value-echo fault in other services' crates; neither touches applicationinsights.

## Evidence
All nine causes replay with expected_status 400 and actual_status 400 and diverge only on $.message.

Cause 1 — expected "2 validation errors detected: Value at 'workloadConfiguration.configuration' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'workloadConfiguration.configuration' failed to satisfy constraint: Member must satisfy regular expression pattern: [\S\s]+"; actual "2 validation errors detected: Value '' at 'workloadConfiguration.configuration' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'workloadConfiguration.configuration' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[\S\s]+$".

Cause 2 — expected "1 validation error detected: Value at 'opsItemSNSTopicArn' failed to satisfy constraint: Member must have length greater than or equal to 20"; actual "1 validation error detected: Value 'arn:aws:sns::tttttt' at 'opsItemSNSTopicArn' failed to satisfy constraint: Member must have length greater than or equal to 20".

Cause 3 — expected "...Value at 'componentConfiguration' ... pattern: [\S\s]+"; actual "...Value '' at 'componentConfiguration' ... pattern: ^[\S\s]+$".

Cause 4 — expected "1 validation error detected: Value at 'componentName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[\d\w\-_\.+]*$"; actual "...Value 'web tier' at 'componentName' ..." (same pattern text).

Cause 5 — expected "...Value at 'nextToken' ... pattern: .+"; actual "...Value '' at 'nextToken' ... pattern: ^.+$".

Cause 6 — expected "1 validation error detected: Value at 'patternName' failed to satisfy constraint: Member must have length less than or equal to 50"; actual "...Value 'Pattern.name_at-the-documented-upper-bound-of-50chX' at 'patternName' ...".

Cause 7 — expected "2 validation errors detected: Value at 'observationId' ... greater than or equal to 38; Value at 'observationId' ... pattern: o-[0-9a-fA-F]{8}\-[0-9a-fA-F]{4}\-[0-9a-fA-F]{4}\-[0-9a-fA-F]{4}\-[0-9a-fA-F]{12}"; actual echoes the id in both clauses and prints ^...$.

Cause 8 — expected "1 validation error detected: Value at 'opsItemSNSTopicArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws(-\w+)*:[\w\d-]+:([\w\d-]*)?:[\w\d_-]*([:/].+)*$"; actual "...Value 'sns-topic-without-an-arn-form' at 'opsItemSNSTopicArn' ...".

Cause 9 — expected "1 validation error detected: Value at 'workloadName' failed to satisfy constraint: Member must have length less than or equal to 12"; actual "...Value 'bucket_wl.13x' at 'workloadName' ...".

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Representative: fixture application-insights-add-workload-configuration-pattern, step task#6 — call AddWorkload with WorkloadConfiguration.Configuration set to the empty string and compare $.message against the recorded 400 body.
3. Repeat for each listed fixture#step: send the named operation with the named member violating the named constraint and diff $.message. In every case the status is 400 and the code is ValidationException; the message gains a quoted copy of the submitted value, and for workloadConfiguration.configuration / componentConfiguration / nextToken / observationId it also gains the ^...$ anchors AWS does not print.
