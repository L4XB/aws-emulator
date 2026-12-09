Issue-Source: trace-sweep-divergence
Issue-Trace: es-describe-inbound-connections-filter-values-min-one
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-describe-inbound-connections-filter-values-min-one es-inbound-connection-filter-name-length es-inbound-cross-cluster-connection-filter-value-count-bounds es-describe-packages-filter-value-list-min-one es-package-filter-and-commit-message-bounds es-upgrade-cloned-retention-action-enum es-reads-naming-absent-endpoints-domains-and-reservations
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es|DescribeInboundCrossClusterSearchConnections|4xx->4xx|$.message
Issue-Key: es|DescribePackages|4xx->4xx|$.message
Issue-Key: es|UpgradeElasticsearchDomain|4xx->4xx|$.message
Issue-Key: es|UpgradeElasticsearchDomain|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: es|UpgradeElasticsearchDomain|4xx->4xx|status
Issue-Key: es|DescribeDomainChangeProgress|4xx->4xx|$.message
Issue-Key: es|DescribeDomainChangeProgress|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: es|DescribeDomainChangeProgress|4xx->4xx|status
Issue-Commit: 3af908dbdabb8d6365f130de9a8c9dcadd634cc4

# es refusal responses carry the wrong status, error class and message text (5 causes)

> _Note: this issue was identified against the code base at commit `3af908dbdabb8d6365f130de9a8c9dcadd634cc4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInboundCrossClusterSearchConnections

## Description
Five net-new divergences on the elasticsearchservice (es) refusal paths. In every one the emulator does answer, but the refusal it serves differs from AWS in the rendered validation message, in the constraint it checks at all, in the order it checks input against resource existence, or in the status/error class it answers with. All five live in the same place: the es request-validation layer and the per-operation error mapping that follows it. FIVE separate causes must be closed before this issue is fixed.

Cause 1 of 5: DescribeInboundCrossClusterSearchConnections — ValidationException message omits the rendered offending value (fixture es-describe-inbound-connections-filter-values-min-one, step task#1).
AWS: Smithy: DescribeInboundCrossClusterSearchConnections.Filters -> Filter.Values is a list with @length min 1; the modeled refusal is ValidationException (httpError 400). The recording shows AWS's constraint message for a list member that violates a length minimum, status 400, body member $.message: "1 validation error detected: Value '[]' at 'filters.1.member.values' failed to satisfy constraint: Member must have length greater than or equal to 1". Fixed text of the template: "<n> validation error(s) detected: Value '", "' at '", "' failed to satisfy constraint: Member must have length greater than or equal to ". Variable parts taken from the request and the model: the rendered offending value (an empty list renders as []), the member path built from the request's own shape path and 1-based list index (filters.<i>.member.values), and the minimum from the @length trait (1).
Emulator: answers status 400 as expected, but $.message is "1 validation error detected: Value at 'filters.1.member.values' failed to satisfy constraint: Member must have length greater than or equal to 1" — the "Value '<rendered>'" clause head is collapsed to a bare "Value", dropping the rendered value entirely.
Why: a client (or an SDK/CLI error renderer, or a log-scraping test) that parses AWS's constraint message to recover which value was rejected finds no value there; the message no longer identifies the offending input, so client-side diagnostics and any assertion on AWS's documented message text fail.
Fix: the es shared request-validation message builder (the constraint-violation clause formatter) must render the offending value into the clause head for collection members, not only the member path.
Traces: es-describe-inbound-connections-filter-values-min-one#task#1; also es-inbound-connection-filter-name-length#task#4, es-inbound-cross-cluster-connection-filter-value-count-bounds#task#1.

Cause 2 of 5: DescribePackages — same clause head omitted for a filter value list (fixture es-describe-packages-filter-value-list-min-one, step task#6).
AWS: Smithy: DescribePackages.Filters -> DescribePackagesFilter.Value is a list with @length min 1; modeled error ValidationException (400). Recorded response: status 400, $.message "1 validation error detected: Value '[]' at 'filters.1.member.value' failed to satisfy constraint: Member must have length greater than or equal to 1" — same template as Cause 1, with the path member 'value' (singular, as DescribePackagesFilter names it) and the index taken from the request.
Emulator: status 400 with $.message "1 validation error detected: Value at 'filters.1.member.value' failed to satisfy constraint: Member must have length greater than or equal to 1" — the rendered value is again missing from the clause head.
Why: identical client impact to Cause 1 on a different operation; it confirms the defect is in the shared formatter rather than one handler, so a per-operation patch would leave the rest of the surface wrong.
Fix: same shared constraint-message formatter in the es validation layer; fixing it must cover both the plural 'values' and singular 'value' list members.
Traces: es-describe-packages-filter-value-list-min-one#task#6; also es-package-filter-and-commit-message-bounds#task#6.

Cause 3 of 5: UpgradeElasticsearchDomain — the retentionAction enum constraint is never validated; a semantic refusal is served in place of the enum ValidationException (fixture es-upgrade-cloned-retention-action-enum, step task#1).
AWS: Smithy: UpgradeElasticsearchDomain.DeploymentStrategyOptions -> DeploymentStrategyOverrideOptions.ClonedBlueGreenOptions -> ClonedBlueGreenOptions.RetentionOptions is the union RetentionOptions, whose RetentionAction member targets enum RetentionAction with values RollbackToPrimaryCluster and DeletePrimaryCluster; modeled error ValidationException (400). Recorded response: status 400, $.message "1 validation error detected: Value 'KeepPrimaryCluster' at 'deploymentStrategyOptions.clonedBlueGreenOptions.retentionOptions.retentionAction' failed to satisfy constraint: Member must satisfy enum value set: [DeletePrimaryCluster, RollbackToPrimaryCluster]". Fixed text: "<n> validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy enum value set: [", "]". Variable parts: the rejected value as sent in the request, the member path, and the enum's permitted values rendered comma-space separated in lexicographic order. The input-shape enum check precedes the operation's own 'only RetentionInHours when an upgrade is started' rule, so an out-of-enum value never reaches that rule.
Emulator: status 400 (right status, wrong body) with $.message "DeploymentStrategyOptions.ClonedBlueGreenOptions.RetentionOptions accepts only RetentionInHours when an upgrade is started" — emulator-authored text with no "validation error detected" clause, no rejected value, no member path and no enum value set.
Why: a client cannot tell that the value it sent is not a member of the enum, nor which values are permitted; retry logic that reads the permitted set out of AWS's message has nothing to read, and the message is not AWS's for this error class at all.
Fix: UpgradeElasticsearchDomain's input validation must run the modeled enum/shape constraint checks on DeploymentStrategyOptions before the operation's semantic retention rule, and emit the enum constraint message from the shared formatter.
Traces: es-upgrade-cloned-retention-action-enum#task#1.

Cause 4 of 5: UpgradeElasticsearchDomain — the semantic retention refusal is checked before the domain lookup, so an absent domain is reported as a validation failure (fixture es-upgrade-cloned-retention-action-enum, steps task#2 and task#3).
AWS: Smithy: UpgradeElasticsearchDomain.DomainName is required and the operation models ResourceNotFoundException; recorded behavior for an UpgradeElasticsearchDomain naming a domain that does not exist is status 404 with $.message "Domain not found: <DomainName>" (x-amzn-errortype not asserted in the recording). Fixed text "Domain not found: " followed by the DomainName taken verbatim from the request; the recorded run's own name is only a filler for that slot. The recording shows the domain-existence check reached before the RetentionOptions semantic rule.
Emulator: status 400 with $.message "DeploymentStrategyOptions.ClonedBlueGreenOptions.RetentionOptions accepts only RetentionInHours when an upgrade is started" and x-amzn-errortype ValidationException — the absent domain is never reported.
Why: a client upgrading a domain that was deleted or mistyped is told its deployment-strategy payload is wrong instead of that the domain does not exist, so it retries with an edited payload against a domain that will never exist; any not-found branch keyed on the 404/ResourceNotFound classification never runs.
Fix: UpgradeElasticsearchDomain's handler must resolve DomainName against domain state and raise the not-found refusal before applying the RetentionOptions start-time rule.
Traces: es-upgrade-cloned-retention-action-enum#task#2; also es-upgrade-cloned-retention-action-enum#task#3.

Cause 5 of 5: DescribeDomainChangeProgress — a progress read with no progress information answers 404 ResourceNotFoundException instead of AWS's 400 (fixture es-reads-naming-absent-endpoints-domains-and-reservations, step task#4).
AWS: Smithy: DescribeDomainChangeProgress (GET /2015-01-01/es/domain/{DomainName}/progress) models BaseException (400, defaulted), ValidationException (400) and ResourceNotFoundException. Recorded behavior for a progress read that resolves to no change-progress record is status 400 with $.message "No progress information found" — a constant string with no variable parts, and x-amzn-errortype not asserted in the recording.
Emulator: status 404 with $.message "Domain not found: <DomainName>" and x-amzn-errortype ResourceNotFoundException — wrong status, wrong error class and an emulator-authored message for this condition.
Why: a client distinguishing 'this domain has no change in progress' (a 400 client condition it should surface or ignore) from 'this domain does not exist' gets the latter, so polling loops that treat not-found as a terminal missing-resource condition abort a domain that exists, and 4xx-class branching on 400 vs 404 takes the wrong arm.
Fix: DescribeDomainChangeProgress's handler/error mapping must answer the no-progress condition as the modeled 400 refusal carrying AWS's constant message, keeping ResourceNotFound for the genuinely absent-domain case only.
Traces: es-reads-naming-absent-endpoints-domains-and-reservations#task#4.

None of these five is covered by an open issue: the replay marked them with no owning issue and no blocking stub. Nearby open es issues cover other faults (20261209T121148Z-es-epoch-second-timestamps-carry-host-clock-microsecond.md covers timestamp precision, 20261207T025200Z-es-published-package-catalog-diverges-describepackages-serves-emulator.md covers the published package catalog, 20261209T121148Z-es-package-version-metadata-omits-availablepackageversion-reports-deleting.md covers package version metadata) and do not carry any of the five replay keys above.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 280 steps, 97 passed, score 34.6%).

Cause 1 — es-describe-inbound-connections-filter-values-min-one#task#1, DescribeInboundCrossClusterSearchConnections, status 400 expected and 400 actual:
  expected $.message: "1 validation error detected: Value '[]' at 'filters.1.member.values' failed to satisfy constraint: Member must have length greater than or equal to 1"
  actual   $.message: "1 validation error detected: Value at 'filters.1.member.values' failed to satisfy constraint: Member must have length greater than or equal to 1"
  cluster also affects es-inbound-connection-filter-name-length#task#4, es-inbound-cross-cluster-connection-filter-value-count-bounds#task#1 (3 steps).

Cause 2 — es-describe-packages-filter-value-list-min-one#task#6, DescribePackages, 400 expected and 400 actual:
  expected $.message: "1 validation error detected: Value '[]' at 'filters.1.member.value' failed to satisfy constraint: Member must have length greater than or equal to 1"
  actual   $.message: "1 validation error detected: Value at 'filters.1.member.value' failed to satisfy constraint: Member must have length greater than or equal to 1"
  cluster also affects es-package-filter-and-commit-message-bounds#task#6 (2 steps).

Cause 3 — es-upgrade-cloned-retention-action-enum#task#1, UpgradeElasticsearchDomain, 400 expected and 400 actual:
  expected $.message: "1 validation error detected: Value 'KeepPrimaryCluster' at 'deploymentStrategyOptions.clonedBlueGreenOptions.retentionOptions.retentionAction' failed to satisfy constraint: Member must satisfy enum value set: [DeletePrimaryCluster, RollbackToPrimaryCluster]"
  actual   $.message: "DeploymentStrategyOptions.ClonedBlueGreenOptions.RetentionOptions accepts only RetentionInHours when an upgrade is started"

Cause 4 — es-upgrade-cloned-retention-action-enum#task#2 (and #task#3), UpgradeElasticsearchDomain:
  expected status 404, actual 400
  expected $.message: "Domain not found: <DomainName from the request>"
  actual   $.message: "DeploymentStrategyOptions.ClonedBlueGreenOptions.RetentionOptions accepts only RetentionInHours when an upgrade is started"
  actual   $headers.x-amzn-errortype: ValidationException (expected errortype not asserted by the fixture)

Cause 5 — es-reads-naming-absent-endpoints-domains-and-reservations#task#4, DescribeDomainChangeProgress:
  expected status 400, actual 404
  expected $.message: "No progress information found"
  actual   $.message: "Domain not found: <DomainName from the request>"
  actual   $headers.x-amzn-errortype: ResourceNotFoundException (expected errortype not asserted by the fixture)

Model evidence (services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json): Filter.Values @length min 1; DescribePackagesFilter.Value @length min 1; RetentionAction enum = [RollbackToPrimaryCluster, DeletePrimaryCluster]; ClonedBlueGreenOptions.RetentionOptions doc "When you start the upgrade, only RetentionInHours is accepted"; UpgradeElasticsearchDomain errors include ValidationException and ResourceNotFoundException; DescribeDomainChangeProgress errors include BaseException (400, defaulted) and ValidationException (400).

## Steps to Reproduce
1. Clone this checkout and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1 and compare each step below.
3. Cause 1: POST /2015-01-01/es/ccs/inboundConnection/search (DescribeInboundCrossClusterSearchConnections) with Filters whose second entry has an empty Values list -> observe the 400 body's $.message lacks the "Value '[]'" clause head. Fixture es-describe-inbound-connections-filter-values-min-one, step task#1.
4. Cause 2: POST /2015-01-01/packages/describe (DescribePackages) with Filters whose second entry has an empty Value list -> same missing clause head. Fixture es-describe-packages-filter-value-list-min-one, step task#6.
5. Cause 3: POST /2015-01-01/es/upgradeDomain (UpgradeElasticsearchDomain) with DeploymentStrategyOptions.ClonedBlueGreenOptions.RetentionOptions.RetentionAction set to a value outside the RetentionAction enum -> observe the emulator's own retention message instead of the enum validation message. Fixture es-upgrade-cloned-retention-action-enum, step task#1.
6. Cause 4: same UpgradeElasticsearchDomain request shape naming a DomainName that was never created -> observe 400 ValidationException instead of 404 "Domain not found: <DomainName>". Fixture es-upgrade-cloned-retention-action-enum, steps task#2 and task#3.
7. Cause 5: GET /2015-01-01/es/domain/{DomainName}/progress (DescribeDomainChangeProgress) for a name with no change-progress record -> observe 404 ResourceNotFoundException instead of 400 "No progress information found". Fixture es-reads-naming-absent-endpoints-domains-and-reservations, step task#4.
