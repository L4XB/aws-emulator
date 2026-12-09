Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-create-domain-layout-input-refusals
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-create-domain-layout-input-refusals customer-profiles-list-workflows-on-a-domain-without-integrations customer-profiles-object-types-and-recommenders-list-what-the-domain-holds recommender-schemas-list-a-fresh-domain-empty update-calculated-attribute-definition-applies-conditions-and-display-name
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|CreateDomainLayout|4xx->4xx|$.Message
Issue-Key: customer-profiles|ListWorkflows|4xx->4xx|$.Message
Issue-Key: customer-profiles|ListRecommenders|4xx->4xx|$.message
Issue-Key: customer-profiles|ListRecommenderSchemas|4xx->4xx|$.message
Issue-Key: customer-profiles|UpdateCalculatedAttributeDefinition|4xx->4xx|$.Message
Issue-Commit: 3efba09b287edd9e77306631dfb3fa9d706149e5

# Customer Profiles constraint-violation messages misrender values patterns and enum sets

> _Note: this issue was identified against the code base at commit `3efba09b287edd9e77306631dfb3fa9d706149e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomainLayout

## Description
Five Customer Profiles input refusals return the correct 400 but a constraint-violation message whose text is not what AWS emits. The shared fault is the validation-message formatter: it interpolates the wrong pieces into the "N validation error detected: ..." template - the offending value where AWS omits it, the modeled regex without its anchors, and an enum value set narrower than the service's. 5 causes.

Cause 1 of 5: CreateDomainLayout layoutType enum message lists an incomplete value set.
AWS: Smithy: CreateDomainLayout input member LayoutType targets the LayoutType enum and rejection is reported by BadRequestException (httpError 400). The constraint message's FIXED text is "<n> validation error detected: Value '<value>' at '<memberName>' failed to satisfy constraint: Member must satisfy enum value set: [<members, comma-separated>]"; its VARIABLE parts are the error count, the rejected value from the request, the member name, and the service's full member list. Recorded behavior: the live service's set for layoutType is [PROFILE_EXPLORER, INSIGHTS] - the on-disk Smithy LayoutType enum lists only PROFILE_EXPLORER, i.e. the bundled model is behind the service.
Emulator: 400 with the right template but only [PROFILE_EXPLORER] in the set, because it renders the stale modeled enum.
Why: two failures. A client reading the message to learn the legal values is told INSIGHTS does not exist, and - since the same enum set drives acceptance - a legitimate CreateDomainLayout with layoutType INSIGHTS is refused by the emulator although AWS accepts it.
Fix: the customer-profiles CreateDomainLayout input validation and the enum value set it validates/renders against (add the service's missing member), not just the message text.
Traces: customer-profiles-create-domain-layout-input-refusals#task#2.

Cause 2 of 5: ListWorkflows workflowType enum message lists an incomplete value set.
AWS: Smithy: ListWorkflows input member WorkflowType targets the WorkflowType enum; refusal is a 400 with the same enum-value-set template as Cause 1. Recorded behavior: the live service's set is [APPFLOW_INTEGRATION, GLUE_INTEGRATION, REPLACE]; the on-disk WorkflowType enum lists only APPFLOW_INTEGRATION.
Emulator: 400 with the set rendered as [APPFLOW_INTEGRATION].
Why: as Cause 1 - the advertised legal values are wrong, and a caller filtering workflows by GLUE_INTEGRATION or REPLACE is refused where AWS would list them.
Fix: the ListWorkflows input validation / the WorkflowType value set used for both acceptance and the message.
Traces: customer-profiles-list-workflows-on-a-domain-without-integrations#task#4.

Cause 3 of 5: ListRecommenders maxResults range message interpolates the offending value, which AWS's range template does not carry.
AWS: Smithy: the maxResults query parameter is range-constrained (max 100); a violation is a 400 whose FIXED text is "<n> validation error detected: Value at '<memberName>' failed to satisfy constraint: Member must have value less than or equal to <max>" - the range form of the template has NO quoted value, and its VARIABLE parts are the error count, the member name and the modeled bound (recorded 400 with exactly that sentence for maxResults).
Emulator: 400, but the message is "... Value '<value>' at 'maxResults' ...", i.e. it reuses the value-quoting form that AWS only uses for pattern/enum/length violations.
Why: a client or test asserting the documented range-violation sentence does not match, so a correctly-rejected request reads as an unclassified 400.
Fix: the shared constraint-violation message formatter - the @range branch must omit the rejected value; the branch is reached from ListRecommenders' maxResults validation.
Traces: customer-profiles-object-types-and-recommenders-list-what-the-domain-holds#task#7.

Cause 4 of 5: ListRecommenderSchemas maxResults range message has the same spurious value.
AWS: same range template as Cause 3 ("Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100").
Emulator: 400 with "Value '<value>' at 'maxResults' ...".
Why: same as Cause 3, on the recommender-schema listing.
Fix: same formatter branch as Cause 3, reached from ListRecommenderSchemas' maxResults validation - fixing one should close both, but both fixtures must be re-replayed.
Traces: recommender-schemas-list-a-fresh-domain-empty#task#4.

Cause 5 of 5: UpdateCalculatedAttributeDefinition pattern message strips the regex anchors.
AWS: Smithy: the calculated-attribute displayName target carries @pattern "^[a-zA-Z_][a-zA-Z_0-9-\\s]*$"; a violation is a 400 whose FIXED text is "<n> validation error detected: Value '<value>' at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>", and for this member AWS quotes the pattern exactly as modeled, WITH the leading ^ and trailing $ (recorded message ends "...: ^[a-zA-Z_][a-zA-Z_0-9-\\s]*$"). Variable parts: count, rejected value, member name, pattern.
Emulator: 400 with the same template but the pattern rendered anchor-stripped, "[a-zA-Z_][a-zA-Z_0-9-\\s]*".
Why: a client that lifts the pattern out of the message to re-validate input client-side gets an unanchored regex that accepts strings the service rejects (e.g. a leading digit anywhere but position 0 of a match), so the client's pre-validation disagrees with the service.
Fix: the constraint-violation message formatter's @pattern branch as reached from UpdateCalculatedAttributeDefinition's displayName validation - render the modeled pattern verbatim. Note the open issue "AppFlow error message text diverges from AWS wording" (20261029T192701Z-appflow-error-message-text-diverges-from-aws-wording) records the OPPOSITE requirement for appflow connectorProfileName, so this must not be fixed as a global strip/keep flag: the rendering is per-service.
Traces: update-calculated-attribute-definition-applies-conditions-and-display-name#task#8.

## Evidence
All five clusters replayed 400 as expected and diverged only in the message body.
Cause 1 customer-profiles-create-domain-layout-input-refusals#task#2 CreateDomainLayout: 400/400; $.Message expected "1 validation error detected: Value 'PROFILE_VIEWER' at 'layoutType' failed to satisfy constraint: Member must satisfy enum value set: [PROFILE_EXPLORER, INSIGHTS]", got the same sentence ending "[PROFILE_EXPLORER]". Also affects task#3 of the same fixture.
Cause 2 customer-profiles-list-workflows-on-a-domain-without-integrations#task#4 ListWorkflows: 400/400; expected "... at 'workflowType' failed to satisfy constraint: Member must satisfy enum value set: [APPFLOW_INTEGRATION, GLUE_INTEGRATION, REPLACE]", got "[APPFLOW_INTEGRATION]".
Cause 3 customer-profiles-object-types-and-recommenders-list-what-the-domain-holds#task#7 ListRecommenders: 400/400; $.message expected "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100", got "... Value '101' at 'maxResults' ...".
Cause 4 recommender-schemas-list-a-fresh-domain-empty#task#4 ListRecommenderSchemas: 400/400; identical expected/actual pair to Cause 3.
Cause 5 update-calculated-attribute-definition-applies-conditions-and-display-name#task#8 UpdateCalculatedAttributeDefinition: 400/400; $.Message expected "... Member must satisfy regular expression pattern: ^[a-zA-Z_][a-zA-Z_0-9-\\s]*$", got "... pattern: [a-zA-Z_][a-zA-Z_0-9-\\s]*".
Model basis: Smithy enums LayoutType (on-disk values [PROFILE_EXPLORER]) and WorkflowType (on-disk values [APPFLOW_INTEGRATION]) - both narrower than the recorded service sets; displayName @pattern ^[a-zA-Z_][a-zA-Z_0-9-\\s]*$; BadRequestException httpError 400 on all five operations.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Cause 1: POST a CreateDomainLayout with layoutType 'PROFILE_VIEWER'; the 400 message's enum set omits INSIGHTS. Then POST one with layoutType 'INSIGHTS' and observe it is refused although AWS accepts it. Fixture customer-profiles-create-domain-layout-input-refusals, step task#2.
3. Cause 2: GET /domains/{d}/workflows?workflowType=S3_INTEGRATION; the 400 message's enum set omits GLUE_INTEGRATION and REPLACE. Fixture customer-profiles-list-workflows-on-a-domain-without-integrations, step task#4.
4. Causes 3-4: list recommenders and recommender schemas with maxResults=101; both 400 messages quote the rejected value, which AWS's range template omits. Fixtures customer-profiles-object-types-and-recommenders-list-what-the-domain-holds#task#7 and recommender-schemas-list-a-fresh-domain-empty#task#4.
5. Cause 5: UpdateCalculatedAttributeDefinition with displayName '9 lives'; the 400 message quotes the displayName pattern without its ^ and $ anchors. Fixture update-calculated-attribute-definition-applies-conditions-and-display-name, step task#8.
