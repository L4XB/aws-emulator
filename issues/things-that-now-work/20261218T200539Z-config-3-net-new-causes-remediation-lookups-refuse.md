Issue-Source: trace-sweep-divergence
Issue-Trace: config-aggregate-query-surface
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: config-aggregate-query-surface config-start-remediation-execution-rule-and-type-lookup remediation-configuration-delete-rule-name-whitespace-pattern
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config|GetAggregateConformancePackComplianceSummary|2xx->2xx|$.AggregateConformancePackComplianceSummaries[*]
Issue-Key: config|StartRemediationExecution|4xx->4xx|$.__type
Issue-Key: config|DeleteRemediationConfiguration|4xx->4xx|$.__type
Issue-Related: 20261216T214057Z-config-configrulename-length-bound-is-64-instead-of-128.md
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 9e78e0ff5b59b92bd9bd2cf563dd7308bc317b9e

# config: 3 net-new causes — remediation lookups refuse rule names the wire accepts, and the ungrouped aggregate conformance-pack summary row is omitted

> _Note: this issue was identified against the code base at commit `9e78e0ff5b59b92bd9bd2cf563dd7308bc317b9e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAggregateConformancePackComplianceSummary

## Description
Three net-new root causes in the AWS Config emulator, found by replaying the wire corpus (trace set simparity-wire-aws-v1, 171 fixtures / 774 steps, score 92.4%). Each is independent and must be closed separately; Causes 2 and 3 share one helper but diverge on different operations and need both refusal paths to answer correctly.

Cause 1 of 3: GetAggregateConformancePackComplianceSummary drops the UNGROUPED whole-scope summary row when the aggregated scope holds no conformance packs (fixture config-aggregate-query-surface, step task#6).

  AWS: Smithy: GetAggregateConformancePackComplianceSummary output member AggregateConformancePackComplianceSummaries -> AggregateConformancePackComplianceSummaryList of AggregateConformancePackComplianceSummary, whose members are GroupName (StringWithCharLimit256, @length 1..256, "Groups the result based on Amazon Web Services account ID or Amazon Web Services Region") and ComplianceSummary (AggregateConformancePackComplianceCount with CompliantConformancePackCount / NonCompliantConformancePackCount, both @default 0); input GroupByKey targets the enum AggregateConformancePackComplianceSummaryGroupKey [ACCOUNT_ID, AWS_REGION] and is OPTIONAL. The model states no empty-scope projection rule, so this is recorded behavior only: the recording answers HTTP 200 with exactly ONE element in AggregateConformancePackComplianceSummaries carrying ComplianceSummary with CompliantConformancePackCount 0 and NonCompliantConformancePackCount 0 and NO GroupName member at all. Hypothesis: the absent GroupName is what marks this as the roll-up of the aggregated scope as a whole (the request asked for no grouping), and that whole-scope row is reported whether or not anything is aggregated under it — which is why it is reported here with both counts at zero, while a GROUPED request over the same empty scope reports no row (that grouped-and-empty case is the already-resolved issue 20261214T130121Z-config-getaggregateconformancepackcompliancesummary-synthesizes-an-all-zero-group-for.md).

  Emulator: HTTP 200 with AggregateConformancePackComplianceSummaries EMPTY. The handler builds its group list behind a `contributes` predicate that includes `!store.conformance_packs.is_empty()`, so a scope holding no conformance pack contributes no row — grouped or not. The row's GroupName is already correctly left unset for an ungrouped request (`grouping_requested.then(...)`), so the only thing standing between the emulator and the recorded response is the empty-packs suppression being applied to the ungrouped roll-up as well as to a named group. Replay verdict: mismatch, status 200 -> 200, detail "$.AggregateConformancePackComplianceSummaries[0]: missing (expected {'ComplianceSummary': {'CompliantConformancePackCount': 0, 'NonCompliantConformancePackCount': 0}}, got None)".

  Why: a client that reads this API to render an aggregator's conformance-pack posture gets NO row where AWS gives it one with zero/zero counts. Anything that indexes element 0, or that reads CompliantConformancePackCount+NonCompliantConformancePackCount as the aggregated total, fails or reports "no data" for an aggregator AWS reports as having zero compliant and zero non-compliant packs; the ungrouped form of the call becomes indistinguishable from a call against a non-existent scope.

  Fix: the projection step of the GetAggregateConformancePackComplianceSummary handler (services/service-com-amazonaws-configservice-starlingdoveservice/src/ops/get_aggregate_conformance_pack_compliance_summary.rs — the `contributes` predicate and the group-list build) — the whole-scope (no GroupByKey) row must be emitted for an aggregated scope even when it holds no conformance packs, while the grouped projection keeps emitting only groups that have at least one pack.

  Traces: config-aggregate-query-surface#task#6.

Cause 2 of 3: StartRemediationExecution refuses a ConfigRuleName the wire accepts with ValidationException, so the NoSuchRemediationConfigurationException lookup refusal is unreachable (fixture config-start-remediation-execution-rule-and-type-lookup, step task#10).

  AWS: Smithy: StartRemediationExecution.ConfigRuleName targets ConfigRuleName, @length(min: 1, max: 128) with @pattern "\\S" — the only character requirement is that the value contain a non-whitespace character; no charset is modelled. A value containing ':' and '/' (the recorded step sends a Config rule ARN as the rule name) therefore passes validation, the lookup runs, and because no remediation configuration is held for it AWS answers HTTP 400 with __type NoSuchRemediationConfigurationException ("You specified an Config rule without a remediation configuration") and message "There is no applicable RemediationConfiguration setup for AWS Config rule <configRuleName>". Fixed text: "There is no applicable RemediationConfiguration setup for AWS Config rule "; the single variable part is the ConfigRuleName copied verbatim from the request.

  Emulator: HTTP 400 with __type ValidationException and message "1 validation error detected: Value '<configRuleName>' at 'configRuleName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9_-]+". The handler calls crate::state::config_rule_name_refusal(&input.config_rule_name) as its first act (src/ops/start_remediation_execution.rs:187) and that helper enforces an alphanumeric/underscore/hyphen charset the model does not state, so the value is rejected before the remediation-configuration lookup below it ever runs. The handler's own refusal wording for the lookup (no_remediation_configuration_message, src/ops/start_remediation_execution.rs:387) already matches AWS — it is simply never reached for any name carrying a character outside that invented charset.

  Why: the two errors mean opposite things. A client gets "your request is malformed" for a request AWS accepts, so logic keyed on NoSuchRemediationConfigurationException (attach a remediation configuration, then retry) never fires, and every caller that identifies a rule by its ARN — which is a legal ConfigRuleName value on the wire — can never start a remediation at all.

  Fix: the shared rule-name validation crate::state::config_rule_name_refusal, as called from StartRemediationExecution's handler — it must enforce only @length 1..128 and the non-blank @pattern "\\S", not a charset, so that an accepted-but-unknown rule name falls through to the handler's existing NoSuchRemediationConfigurationException path. The open issue 20261216T214057Z-config-configrulename-length-bound-is-64-instead-of-128.md touches the same helper but covers only the LENGTH bound and the regex QUOTED in a blank-name ValidationException message; it does not carry this replay key and leaves this wrong-error-class refusal in place.

  Traces: config-start-remediation-execution-rule-and-type-lookup#task#10.

Cause 3 of 3: DeleteRemediationConfiguration refuses a ConfigRuleName with interior whitespace with ValidationException instead of resolving it, and its lookup refusal trims the name AWS echoes verbatim (fixture remediation-configuration-delete-rule-name-whitespace-pattern, step task#2).

  AWS: Smithy: DeleteRemediationConfiguration.ConfigRuleName targets ConfigRuleName, @length(min: 1, max: 128), @pattern "\\S"; the operation models NoSuchRemediationConfigurationException (httpError 400). A name that contains a non-whitespace character but also leading/trailing spaces satisfies the pattern, so AWS accepts it, finds no remediation configuration under it, and answers HTTP 400 with __type NoSuchRemediationConfigurationException and message "No RemediationConfiguration for rule <configRuleName> exists". Fixed text: "No RemediationConfiguration for rule " and " exists"; the variable part is the ConfigRuleName taken from the request EXACTLY as sent, including its surrounding whitespace (the recording shows the doubled spaces around the name that the untrimmed value produces).

  Emulator: HTTP 400 with __type ValidationException and message "1 validation error detected: Value '<configRuleName>' at 'configRuleName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9_-]+" — the same invented charset as Cause 2, applied at src/ops/delete_remediation_configuration.rs:152 before any state is read. A second divergence hides behind it: once the name is admitted, the handler does `let name = input.config_rule_name.trim()` (src/ops/delete_remediation_configuration.rs:159) and both the lookup and the NoSuchRemediationConfigurationException message are built from the TRIMMED name, so even with the charset rule removed the refusal would name a different string than the request carried.

  Why: a client that deletes a remediation configuration by a name AWS accepts is told its request is malformed, so not-found handling never runs; and a client that matches the refusal text against the rule name it sent (or re-sends the echoed name) is handed a silently rewritten value, which makes the refusal non-idempotent with respect to the request.

  Fix: crate::state::config_rule_name_refusal as called from DeleteRemediationConfiguration (length + non-blank only, no charset), and the handler's own name handling — resolve and report the ConfigRuleName as sent rather than trimming it before the lookup and before crate::state::no_such_remediation_configuration_message.

  Traces: remediation-configuration-delete-rule-name-whitespace-pattern#task#2.

None of the three is owned by an open issue: the replay reports an empty owned_by for all three clusters. The nearest open issues are 20261216T214057Z-config-configrulename-length-bound-is-64-instead-of-128.md (configRuleName length bound and the regex quoted in blank-name messages, four other operations/steps) and 20261216T214057Z-config-aggregator-reads-and-remediation-failure-lists-are-served.md (aggregator reads and FailedItems contents); neither carries any of the three replay keys above, and the resolved 20261214T130121Z issue covers the inverse, GROUPED, projection of Cause 1's operation.

## Evidence
Replay of trace set simparity-wire-aws-v1: emulator up (/__admin/health 200, data listener accepting), 171 fixtures replayed, 774 steps, 715 passed, 58 mismatched, score 92.4%, 25 divergence clusters. The three clusters below are the only config clusters with neither a blocking stub nor an owning open issue.

Cause 1 — fixture config-aggregate-query-surface, step task#6, operation GetAggregateConformancePackComplianceSummary, verdict mismatch, expected 200 / actual 200,
divergence_key service=config|GetAggregateConformancePackComplianceSummary|status=200->200|keys=$.AggregateConformancePackComplianceSummaries[0]:
  detail: "$.AggregateConformancePackComplianceSummaries[0]: missing (expected {'ComplianceSummary': {'CompliantConformancePackCount': 0, 'NonCompliantConformancePackCount': 0}}, got None)"
  expected body: exactly one summary element, carrying ComplianceSummary (both counts 0) and NO GroupName member.
  actual body: AggregateConformancePackComplianceSummaries empty.
  Requirement: the single whole-scope element must be serialized (counts may legitimately be 0); the account id/region of the scope are environment values, not requirements.
  Source: services/service-com-amazonaws-configservice-starlingdoveservice/src/ops/get_aggregate_conformance_pack_compliance_summary.rs:354-360 (`contributes` includes `!store.conformance_packs.is_empty()`), :375-388 (the row build, GroupName already conditional on grouping).

Cause 2 — fixture config-start-remediation-execution-rule-and-type-lookup, step task#10, operation StartRemediationExecution, verdict mismatch, expected 400 / actual 400,
divergence_key service=config|StartRemediationExecution|status=400->400|keys=$.__type,$.message:
  $.__type: expected 'NoSuchRemediationConfigurationException', got 'ValidationException'
  $.message: expected "There is no applicable RemediationConfiguration setup for AWS Config rule <configRuleName>" (the recorded run's value was a Config rule ARN), got "1 validation error detected: Value '<configRuleName>' at 'configRuleName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9_-]+".
  Fixed vs variable: the expected sentence is fixed except for the ConfigRuleName echoed from the request; the particular ARN (account, region, rule id) in the recording is a per-run value.
  Model: ConfigRuleName = string @length 1..128 @pattern "\\S"; StartRemediationExecution models NoSuchRemediationConfigurationException (httpError 400).
  Source: src/ops/start_remediation_execution.rs:187 (config_rule_name_refusal gate), :230-239 (the unreached lookup), :387 (correct message builder).

Cause 3 — fixture remediation-configuration-delete-rule-name-whitespace-pattern, step task#2, operation DeleteRemediationConfiguration, verdict mismatch, expected 400 / actual 400,
divergence_key service=config|DeleteRemediationConfiguration|status=400->400|keys=$.__type,$.message:
  $.__type: expected 'NoSuchRemediationConfigurationException', got 'ValidationException'
  $.message: expected "No RemediationConfiguration for rule <configRuleName> exists" with the name inserted exactly as sent (the recording's value has leading and trailing spaces, which is why the recorded sentence reads with doubled spaces around it), got "1 validation error detected: Value '<configRuleName>' at 'configRuleName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9_-]+".
  Source: src/ops/delete_remediation_configuration.rs:152 (config_rule_name_refusal gate), :159 (`input.config_rule_name.trim()`), :171-192 (lookup and refusal built from the trimmed name).
  Note: step task#1 of the same fixture (a whitespace-ONLY name, where the diverging field is only the regex quoted in the ValidationException message) is owned by 20261216T214057Z-config-configrulename-length-bound-is-64-instead-of-128.md; task#2 is a different cluster and is unowned.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).

Cause 1: replay fixture config-aggregate-query-surface and inspect step task#6. By hand: PutConfigurationAggregator for an aggregator whose account aggregation source names this account and Region, create no conformance pack, then call GetAggregateConformancePackComplianceSummary with only ConfigurationAggregatorName (no GroupByKey). The emulator answers 200 with AggregateConformancePackComplianceSummaries empty; the recording requires one element carrying ComplianceSummary (CompliantConformancePackCount 0, NonCompliantConformancePackCount 0) and no GroupName.

Cause 2: replay fixture config-start-remediation-execution-rule-and-type-lookup, step task#10. By hand: call StartRemediationExecution with ConfigRuleName set to a Config rule ARN (any value containing ':' or '/', length <= 128) and one ResourceKey. The emulator answers 400 ValidationException quoting the pattern [A-Za-z0-9_-]+; AWS answers 400 NoSuchRemediationConfigurationException with "There is no applicable RemediationConfiguration setup for AWS Config rule <the value sent>".

Cause 3: replay fixture remediation-configuration-delete-rule-name-whitespace-pattern, step task#2. By hand: call DeleteRemediationConfiguration with ConfigRuleName = " q " (a non-blank value with leading and trailing spaces). The emulator answers 400 ValidationException quoting the pattern [A-Za-z0-9_-]+; AWS answers 400 NoSuchRemediationConfigurationException with "No RemediationConfiguration for rule  q  exists", i.e. the name echoed untrimmed. After removing the charset rule, re-check that the refusal message is built from the untrimmed request value.
