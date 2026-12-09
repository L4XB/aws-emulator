Issue-Source: trace-sweep-divergence
Issue-Trace: update-calculated-attribute-definition-applies-conditions-and-display-name
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: update-calculated-attribute-definition-applies-conditions-and-display-name customer-profiles-rule-based-matches-on-a-matching-domain customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|GetCalculatedAttributeDefinition|2xx->2xx|$.Conditions.ObjectCount
Issue-Key: customer-profiles|GetCalculatedAttributeDefinition|2xx->2xx|$.Conditions.Range.Value
Issue-Key: customer-profiles|GetCalculatedAttributeDefinition|2xx->2xx|$.Conditions.Threshold
Issue-Key: customer-profiles|GetCalculatedAttributeDefinition|2xx->2xx|$.Description
Issue-Key: customer-profiles|GetCalculatedAttributeDefinition|2xx->2xx|$.DisplayName
Issue-Key: customer-profiles|CreateDomain|2xx->2xx|$.RuleBasedMatching.AttributeTypesSelector.Address
Issue-Key: customer-profiles|CreateDomain|2xx->2xx|$.RuleBasedMatching.AttributeTypesSelector.PhoneNumber
Issue-Key: customer-profiles|CreateDomain|2xx->2xx|$.RuleBasedMatching.Status
Issue-Key: customer-profiles|GetDomain|2xx->2xx|$.RuleBasedMatching.Status
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].CalculatedAttributeName
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].Description
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].DisplayName
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].Tags
Issue-Related: 20261209T104327Z-customer-profiles-responses-omit-modeled-output-members-aws.md
Issue-Commit: 3efba09b287edd9e77306631dfb3fa9d706149e5

# Customer Profiles domain state ignores updates seeding and matching readiness

> _Note: this issue was identified against the code base at commit `3efba09b287edd9e77306631dfb3fa9d706149e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCalculatedAttributeDefinition

## Description
Five Customer Profiles reads return values that do not reflect the state AWS would hold: an update is not applied, a new domain's rule-based matching never reaches its ready status, and a fresh domain is not seeded with the service's built-in calculated attributes. The shared fault is domain state maintenance behind otherwise-correct read paths. 5 causes.

Cause 1 of 5: UpdateCalculatedAttributeDefinition does not apply DisplayName, Description or Conditions; the following Get returns the created values.
AWS: Smithy: UpdateCalculatedAttributeDefinition takes DisplayName, Description and Conditions (Conditions = {Range, ObjectCount (@range min 1), Threshold}) and GetCalculatedAttributeDefinition returns the definition's current state. AWS applies every supplied member, so the Get after an update returns the updated display name and description, the updated Range.Value and ObjectCount, and a Threshold structure where the update introduced one (recorded: the Get reflects the request's new values, including a Threshold {Operator, Value} that did not exist at create time).
Emulator: 200, but the Get returns the values from the original CreateCalculatedAttributeDefinition - the earlier display name and description, the create-time Range.Value and ObjectCount, and no Threshold at all.
Why: the update is acknowledged but discarded, so a client's edit silently does not take effect; any read-modify-write loop keeps re-applying its change and any consumer of the definition keeps computing over the wrong window, object cap and threshold.
Fix: the UpdateCalculatedAttributeDefinition handler's state mutation - merge the supplied DisplayName/Description/Conditions (including introducing Threshold) into the stored definition that GetCalculatedAttributeDefinition reads.
Traces: update-calculated-attribute-definition-applies-conditions-and-display-name#task#5.

Cause 2 of 5: a second UpdateCalculatedAttributeDefinition is likewise not applied, and the state stays at create-time values across repeated reads.
AWS: as Cause 1 - each successive update replaces the definition's mutable members, so the Get after the second update returns that update's ObjectCount and Range.Value (and retains the previously updated display name and description).
Emulator: the Get again returns the create-time display name, description, ObjectCount and Range.Value, and a later re-read returns the same stale values.
Why: confirms the update path never writes, so even repeated/idempotent retries cannot converge the definition to the client's intent.
Fix: same component as Cause 1; re-replay this fixture's steps as well, since they assert the state after the second update and a later re-read.
Traces: update-calculated-attribute-definition-applies-conditions-and-display-name#task#7.

Cause 3 of 5: CreateDomain returns RuleBasedMatching.Status IN_PROGRESS for a brand-new domain.
AWS: Smithy: RuleBasedMatchingResponse.Status targets RuleBasedMatchingStatus and its documentation states the lifecycle explicitly - PENDING is "the first status after configuring a rule-based matching rule. If it is an existing domain, the rule-based Identity Resolution waits one hour before creating the matching rule. If it is a NEW domain, the system will SKIP the PENDING stage", IN_PROGRESS is while the rule is being created, and ACTIVE means the rule is ready to use. For a newly created domain the recorded CreateDomain response reports Status ACTIVE.
Emulator: 200 with $.RuleBasedMatching.Status 'IN_PROGRESS'.
Why: the status is the readiness contract of rule-based matching: a client that waits for ACTIVE before issuing rule-based match reads (GetSimilarProfiles / ListRuleBasedMatches) blocks forever on a domain the service considers ready, and a client that branches on IN_PROGRESS takes the "configuration frozen" path.
Fix: the CreateDomain handler's rule-based-matching state initialisation - a new domain's rule-based matching must be created in the ready status, not an in-progress one.
Traces: customer-profiles-rule-based-matches-on-a-matching-domain#task#3.

Cause 4 of 5: GetDomain reports the same stale RuleBasedMatching.Status for that domain.
AWS: as Cause 3 - the subsequent GetDomain also reports the ready status for a new domain's rule-based matching.
Emulator: 200 with Status 'IN_PROGRESS' (and, as filed separately, the selector's unconfigured lists missing).
Why: the domain never transitions, so the divergence is not a timing artefact of CreateDomain - it is the persisted state, and no amount of polling GetDomain reaches ACTIVE.
Fix: same state as Cause 3, read by the GetDomain projection.
Traces: customer-profiles-rule-based-matches-on-a-matching-domain#task#4.

Cause 5 of 5: ListCalculatedAttributeDefinitions does not include the service-provided built-in calculated attribute definitions.
AWS: Smithy: ListCalculatedAttributeDefinitions returns Items of ListCalculatedAttributeDefinitionItem {CalculatedAttributeName, DisplayName, Description, CreatedAt, LastUpdatedAt, UseHistoricalData, Status, Tags}. Recorded behavior: a domain is seeded with the service's built-in definitions whose names begin with an underscore (_asset_first_occurrence, _asset_last_occurrence, _assets_count, _assets_name_first_occurrence, _assets_price_average and the rest of that set), each with its own DisplayName, Description, Status COMPLETED and Tags {}; the listing returns those alongside any customer-created definition, ordered with the built-ins first.
Emulator: 200 with a single item - only the definition created by the fixture - so the whole seeded set is absent (the recording's listing carried 52 items where the emulator returned 1).
Why: a client that lists definitions to discover available calculated attributes, or that resolves a built-in name such as _assets_count before using it in a segment or profile read, finds nothing; it also makes the listing's paging behaviour untestable because the page never fills.
Fix: the domain-creation state that must seed the built-in calculated attribute definitions, surfaced by the ListCalculatedAttributeDefinitions handler.
Traces: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds#task#5.

## Evidence
All five clusters replayed 200 as expected and diverged on the values returned.
Cause 1 update-calculated-attribute-definition-applies-conditions-and-display-name#task#5 GetCalculatedAttributeDefinition: 200/200; $.DisplayName expected the updated name, got the create-time name; $.Description expected the updated description, got the create-time one; $.Conditions.ObjectCount expected the updated count (50), got the create-time 10; $.Conditions.Range.Value expected 90, got 30; $.Conditions.Threshold expected {Operator, Value}, got None.
Cause 2 update-calculated-attribute-definition-applies-conditions-and-display-name#task#7 GetCalculatedAttributeDefinition: 200/200; $.Conditions.ObjectCount expected 100, got 10; $.Conditions.Range.Value expected 60, got 30; DisplayName/Description still the create-time values. Also affects task#9 of the same fixture.
Cause 3 customer-profiles-rule-based-matches-on-a-matching-domain#task#3 CreateDomain: 200/200; $.RuleBasedMatching.Status expected 'ACTIVE', got 'IN_PROGRESS'.
Cause 4 customer-profiles-rule-based-matches-on-a-matching-domain#task#4 GetDomain: 200/200; $.RuleBasedMatching.Status expected 'ACTIVE', got 'IN_PROGRESS'.
Cause 5 customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds#task#5 ListCalculatedAttributeDefinitions: 200/200; $.Items[0] expected the built-in '_asset_first_occurrence' (DisplayName 'First asset purchased date', Description "Returns purchase date of the customer's first asset.", Status COMPLETED, Tags {}), got the fixture's own definition; $.Items[1] .. $.Items[51] (the remaining built-ins, e.g. _asset_last_occurrence, _assets_count, _assets_name_first_occurrence, _assets_name_last_occurrence, _assets_price_average) missing entirely.
Model basis: Smithy Conditions {Range, ObjectCount @range min 1, Threshold}; RuleBasedMatchingResponse.Status (RuleBasedMatchingStatus) with the PENDING/IN_PROGRESS/ACTIVE lifecycle documented on the member, including that a new domain skips PENDING; ListCalculatedAttributeDefinitionItem members.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Causes 1-2: CreateCalculatedAttributeDefinition, then PUT the update with a new DisplayName, Description, Conditions.Range.Value, Conditions.ObjectCount and a Threshold; GET the definition - it returns the create-time values and no Threshold. Repeat with a second update and re-read. Fixture update-calculated-attribute-definition-applies-conditions-and-display-name, steps task#5 and task#7 (and task#9).
3. Causes 3-4: POST /domains/{d} with a valid RuleBasedMatching configuration, then GET /domains/{d}; both report RuleBasedMatching.Status 'IN_PROGRESS' where AWS reports 'ACTIVE' for a new domain. Fixture customer-profiles-rule-based-matches-on-a-matching-domain, steps task#3 and task#4.
4. Cause 5: create a domain, create one calculated attribute definition, then GET /domains/{d}/calculated-attributes; only that one definition is listed - none of the service's built-in '_'-prefixed definitions are present. Fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds, step task#5.
