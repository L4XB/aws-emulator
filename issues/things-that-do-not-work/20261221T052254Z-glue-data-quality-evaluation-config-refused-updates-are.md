Issue-Source: trace-sweep-divergence
Issue-Trace: glue-data-quality-evaluation-config-lifecycle
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-data-quality-evaluation-config-lifecycle glue-data-quality-evaluation-config-partial-update-lifecycle
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|UpdateDataQualityEvaluationConfig|4xx->2xx|$.Message
Issue-Key: glue|UpdateDataQualityEvaluationConfig|4xx->2xx|$.__type
Issue-Key: glue|UpdateDataQualityEvaluationConfig|4xx->2xx|status
Issue-Key: glue|GetDataQualityEvaluationConfig|2xx->2xx|$.ScheduleExpressionTimezone
Issue-Key: glue|GetDataQualityEvaluationConfig|2xx->2xx|$.PauseRuns
Issue-Key: glue|GetDataQualityEvaluationConfig|2xx->2xx|$.ScheduleExpression
Issue-Key: glue|UpdateDataQualityEvaluationConfig|2xx->2xx|$.ScheduleExpressionTimezone
Issue-Key: glue|UpdateDataQualityEvaluationConfig|2xx->2xx|$.ManagedRulesetName
Issue-Key: glue|UpdateDataQualityEvaluationConfig|2xx->2xx|$.Timeout
Issue-Key: glue|GetDataQualityEvaluationConfig|2xx->2xx|$.ManagedRulesetName
Issue-Key: glue|GetDataQualityEvaluationConfig|2xx->2xx|$.Timeout
Issue-Key: glue|UpdateDataQualityEvaluationConfig|4xx->4xx|$.Message
Issue-Key: glue|GetDataQualityEvaluationConfig|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 69d9db06ae0575dfe5327f57bce73d250b912407

# glue data-quality evaluation config: refused updates are applied, ScheduleExpressionTimezone is dropped and not-found wording diverges

> _Note: this issue was identified against the code base at commit `69d9db06ae0575dfe5327f57bce73d250b912407`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDataQualityEvaluationConfig

## Description
Eight net-new divergence clusters on Glue's DataQualityEvaluationConfig surface (GetDataQualityEvaluationConfig / UpdateDataQualityEvaluationConfig). They share one root area: the update path has no Role precondition, so an update AWS refuses is accepted and committed, every later read of that configuration reports the mutated state; and both the read and the write path lose ScheduleExpressionTimezone and re-word the not-found refusal. All eight must be closed before this issue is submitted.

Cause 1 of 8 - glue-data-quality-evaluation-config-lifecycle#task#8 (also glue-data-quality-evaluation-config-partial-update-lifecycle#task#7): UpdateDataQualityEvaluationConfig called WITHOUT Role on a configuration whose update does more than set PauseRuns.
  AWS: Smithy - UpdateDataQualityEvaluationConfig input Name is @required, Role (RoleString) is optional in the model, and the operation models InvalidInputException (client, HTTP 400). The recording shows AWS enforcing a conditional requirement the model does not express: HTTP 400 with __type 'InvalidInputException' and Message 'Role is required unless the Update only sets PauseRuns'. That whole sentence is fixed text - it has no variable part.
  Emulator: HTTP 200 and no error body at all (__type and Message both missing); the update is accepted and committed.
  Why: a client that omits Role on a non-PauseRuns-only update gets a success it should never have had, and the configuration is silently rewritten; code that handles InvalidInputException for this case never runs, and every later read drifts from AWS.
  Fix: UpdateDataQualityEvaluationConfig's request validation in the glue service crate - gate the update on Role being present unless the only member the request changes is PauseRuns, and answer InvalidInputException (400) with AWS's sentence.
  Traces: glue-data-quality-evaluation-config-lifecycle#task#8, glue-data-quality-evaluation-config-partial-update-lifecycle#task#7.

Cause 2 of 8 - glue-data-quality-evaluation-config-lifecycle#task#9: GetDataQualityEvaluationConfig after that refused update reports the mutated configuration.
  AWS: recorded behavior only - because the preceding update is refused (Cause 1), the configuration is unchanged, so the read answers the values it was created/last legally updated with: PauseRuns false and the previously stored ScheduleExpression.
  Emulator: the read reports PauseRuns true and the ScheduleExpression carried by the refused update (recorded run: 'cron(30 5 1 1 ? *)' where AWS still reports 'cron(0 4 1 1 ? *)'; those cron strings are the run's values filling the template, the requirement is that the refused request's values are NOT visible). ScheduleExpressionTimezone is also absent - see Cause 5.
  Why: a client reading the configuration back to confirm its schedule sees a schedule and a paused state AWS never accepted, so scheduling decisions are made on state that does not exist in AWS.
  Fix: consequence of Cause 1 - the update handler must reject before it writes state; no separate change in the read path beyond Cause 5.
  Traces: glue-data-quality-evaluation-config-lifecycle#task#9.

Cause 3 of 8 - glue-data-quality-evaluation-config-partial-update-lifecycle#task#8: the UpdateDataQualityEvaluationConfig response that follows the refused update echoes the mutated members.
  AWS: recorded behavior only - the configuration still carries its stored ManagedRulesetName and Timeout (recorded run: 'SIMPLE' and 30), because the earlier Role-less update never landed.
  Emulator: the response reports the refused update's members instead (recorded run: 'ADVANCED' and 45). ManagedRulesetName is DataQualityEvaluationConfigManagedRuleset (enum) and Timeout is Timeout (@range min 1) per Smithy; the values themselves are per-run, the defect is that the refused request's values are served.
  Why: a client treating the update response as the authoritative post-state records a ruleset and timeout AWS does not hold.
  Fix: consequence of Cause 1, in UpdateDataQualityEvaluationConfig's handler/state write.
  Traces: glue-data-quality-evaluation-config-partial-update-lifecycle#task#8.

Cause 4 of 8 - glue-data-quality-evaluation-config-partial-update-lifecycle#task#9: GetDataQualityEvaluationConfig reports the same mutated ManagedRulesetName and Timeout.
  AWS: recorded behavior only - reads the stored (unmutated) ManagedRulesetName and Timeout.
  Emulator: serves the refused update's ManagedRulesetName and Timeout.
  Why: as Cause 3, on the read path the client is most likely to trust.
  Fix: consequence of Cause 1.
  Traces: glue-data-quality-evaluation-config-partial-update-lifecycle#task#9.

Cause 5 of 8 - glue-data-quality-evaluation-config-lifecycle#task#7 (also glue-data-quality-evaluation-config-lifecycle#task#11): GetDataQualityEvaluationConfig omits ScheduleExpressionTimezone entirely.
  AWS: recorded behavior only - the checked-out Smithy model's GetDataQualityEvaluationConfigResponse does not declare ScheduleExpressionTimezone, so the model is behind the recorded API; the recording shows the response carrying ScheduleExpressionTimezone whose value is the timezone the schedule is interpreted in (default 'UTC' when the create/update did not name one).
  Emulator: the member is absent from the response (got None).
  Why: a client rendering or re-submitting the schedule has no timezone, so it must guess, and a round-trip of Get-then-Update loses the field.
  Fix: GetDataQualityEvaluationConfig's serializer plus the stored configuration in the glue crate's state - persist the schedule timezone and emit it, defaulting to UTC.
  Traces: glue-data-quality-evaluation-config-lifecycle#task#7, glue-data-quality-evaluation-config-lifecycle#task#11.

Cause 6 of 8 - glue-data-quality-evaluation-config-lifecycle#task#10: UpdateDataQualityEvaluationConfig's own 200 response also omits ScheduleExpressionTimezone.
  AWS: recorded behavior only - the update response mirrors the read and carries ScheduleExpressionTimezone ('UTC' in the recording).
  Emulator: the member is absent (got None).
  Why: same as Cause 5, on the write path - the caller cannot learn the timezone its own update settled on.
  Fix: UpdateDataQualityEvaluationConfig's serializer, same stored field as Cause 5.
  Traces: glue-data-quality-evaluation-config-lifecycle#task#10.

Cause 7 of 8 - glue-data-quality-evaluation-config-partial-update-lifecycle#task#13: UpdateDataQualityEvaluationConfig's not-found refusal is re-worded.
  AWS: Smithy - the operation models EntityNotFoundException (client, HTTP 400). Message text is recorded behavior only: the fixed text is 'Cannot find data quality evaluation configuration in account ' ... ' with name ' ..., with the account id (from the caller's account) and the configuration name (from the request's Name) as its only variable parts.
  Emulator: HTTP 400 with the right class but the sentence 'Cannot find Data Quality Evaluation Config in account <account> with name <name>' - a different fixed text that substitutes the title-cased API noun 'Data Quality Evaluation Config' for AWS's 'data quality evaluation configuration'.
  Why: a client matching or surfacing AWS's refusal text sees wording AWS never emits, so message-keyed handling and operator-facing reports diverge even though the status and error class are right.
  Fix: the not-found branch of UpdateDataQualityEvaluationConfig's handler in the glue crate - format AWS's sentence from the account id and the requested Name.
  Traces: glue-data-quality-evaluation-config-partial-update-lifecycle#task#13.

Cause 8 of 8 - glue-data-quality-evaluation-config-partial-update-lifecycle#task#15: GetDataQualityEvaluationConfig's not-found refusal carries the same re-worded sentence.
  AWS: as Cause 7 - EntityNotFoundException (client, HTTP 400) with 'Cannot find data quality evaluation configuration in account <account> with name <name>'.
  Emulator: 'Cannot find Data Quality Evaluation Config in account <account> with name <name>'.
  Why: as Cause 7, on the read path.
  Fix: the not-found branch of GetDataQualityEvaluationConfig's handler; both branches should share one message formatter.
  Traces: glue-data-quality-evaluation-config-partial-update-lifecycle#task#15.

No open issue owns any of these eight replay keys (owned_by empty, stub_path empty on every cluster); the only other DataQualityEvaluationConfig issue in the tracker is the resolved stub issue 20261216T225108Z-glue-createdataqualityevaluationconfig-stub.md, which does not cover them.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, bootstrap_signal false). Eight mismatch clusters, service glue, all with owned_by [] and stub_path "":

1. service=glue|UpdateDataQualityEvaluationConfig|status=400->200|keys=$.Message,$.__type,status - glue-data-quality-evaluation-config-lifecycle#task#8 (affected also glue-data-quality-evaluation-config-partial-update-lifecycle#task#7): status: expected 400, got 200; $.__type: missing (expected 'InvalidInputException', got None); $.Message: missing (expected 'Role is required unless the Update only sets PauseRuns', got None). The whole Message is fixed text.

2. service=glue|GetDataQualityEvaluationConfig|status=200->200|keys=$.PauseRuns,$.ScheduleExpression,$.ScheduleExpressionTimezone - glue-data-quality-evaluation-config-lifecycle#task#9: $.PauseRuns: value_mismatch (expected False, got True); $.ScheduleExpression: value_mismatch (expected 'cron(0 4 1 1 ? *)', got 'cron(30 5 1 1 ? *)'); $.ScheduleExpressionTimezone: missing (expected 'UTC', got None). The cron strings are this run's values; the requirement is that the refused update's values are not observable.

3. service=glue|UpdateDataQualityEvaluationConfig|status=200->200|keys=$.ManagedRulesetName,$.Timeout - glue-data-quality-evaluation-config-partial-update-lifecycle#task#8: $.ManagedRulesetName: value_mismatch (expected 'SIMPLE', got 'ADVANCED'); $.Timeout: value_mismatch (expected 30, got 45).

4. service=glue|GetDataQualityEvaluationConfig|status=200->200|keys=$.ManagedRulesetName,$.Timeout - glue-data-quality-evaluation-config-partial-update-lifecycle#task#9: same two diffs.

5. service=glue|GetDataQualityEvaluationConfig|status=200->200|keys=$.ScheduleExpressionTimezone - glue-data-quality-evaluation-config-lifecycle#task#7 (affected also #task#11): $.ScheduleExpressionTimezone: missing (expected 'UTC', got None).

6. service=glue|UpdateDataQualityEvaluationConfig|status=200->200|keys=$.ScheduleExpressionTimezone - glue-data-quality-evaluation-config-lifecycle#task#10: $.ScheduleExpressionTimezone: missing (expected 'UTC', got None).

7. service=glue|UpdateDataQualityEvaluationConfig|status=400->400|keys=$.Message - glue-data-quality-evaluation-config-partial-update-lifecycle#task#13: $.Message: value_mismatch (expected 'Cannot find data quality evaluation configuration in account <account> with name <name>', got 'Cannot find Data Quality Evaluation Config in account <account> with name <name>'). Fixed text: 'Cannot find data quality evaluation configuration in account ' / ' with name '; variable parts: the account id and the request's Name (recorded run used account 000000000000 and name sim2real-probe-glue-dqec-missing-ff1271a7).

8. service=glue|GetDataQualityEvaluationConfig|status=400->400|keys=$.Message - glue-data-quality-evaluation-config-partial-update-lifecycle#task#15: same wording divergence (recorded run's name sim2real-probe-glue-dqec-d4cf2833).

Model consulted: smithy_query operation=UpdateDataQualityEvaluationConfig,GetDataQualityEvaluationConfig on services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json - Name @required; ManagedRulesetName enum DataQualityEvaluationConfigManagedRuleset; Timeout @range min 1; PauseRuns NullableBoolean; errors include InvalidInputException and EntityNotFoundException, both client/HTTP 400; ScheduleExpressionTimezone is NOT declared in either response shape.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateDataQualityEvaluationConfig for a ruleset, with a ScheduleExpression and no explicit timezone.
3. Call GetDataQualityEvaluationConfig on it: the response omits ScheduleExpressionTimezone (AWS answers 'UTC').
4. Call UpdateDataQualityEvaluationConfig with NO Role and a change beyond PauseRuns (for example a new ScheduleExpression, ManagedRulesetName and Timeout). The emulator answers HTTP 200; AWS answers HTTP 400 InvalidInputException with Message 'Role is required unless the Update only sets PauseRuns'. The update response also omits ScheduleExpressionTimezone.
5. Call GetDataQualityEvaluationConfig again: the emulator reports the refused update's PauseRuns, ScheduleExpression, ManagedRulesetName and Timeout; AWS still reports the pre-update values.
6. Call GetDataQualityEvaluationConfig and UpdateDataQualityEvaluationConfig with a Name that does not exist: both answer HTTP 400 EntityNotFoundException but with 'Cannot find Data Quality Evaluation Config in account <account> with name <name>' instead of AWS's 'Cannot find data quality evaluation configuration in account <account> with name <name>'.
7. Equivalent replay: replay_wire_corpus and inspect glue-data-quality-evaluation-config-lifecycle#task#7,#task#8,#task#9,#task#10 and glue-data-quality-evaluation-config-partial-update-lifecycle#task#7,#task#8,#task#9,#task#13,#task#15.
