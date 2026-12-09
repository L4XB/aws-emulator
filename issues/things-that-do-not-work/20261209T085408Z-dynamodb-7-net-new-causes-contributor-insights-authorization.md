Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.describe-contributor-insights-index-under-table-grant-rejected dynamodb.list-contributor-insights-table-scoped-grant-rejected dynamodb.list-contributor-insights-needs-wildcard-resource-table-scoped-policy-rejected dynamodb.list-contributor-insights-pages-table-and-index dynamodb.pitr-disable-naming-a-recovery-period-rejected-and-pitr-stays-enabled dynamodb.deleted-table-refuses-item-calls-and-its-name-returns-empty dynamodb.restore-vector-index-override-attribute-name-length-bound dynamodb.strongly-consistent-reads-miss-an-item-once-delete-item-returns dynamodb.return-values-none-condition-denies-all-old-on-condition-check-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.describe-contributor-insights-index-under-table-grant-rejected|_denial#16|AssertionError|raise AssertionError(f"expected an authorization refusal, the call returned {result!r}")
Issue-Key: dynamodb.list-contributor-insights-table-scoped-grant-rejected|_refusal#16|AssertionError|raise AssertionError(f"expected the call to be denied, but it returned {result!r}")
Issue-Key: dynamodb.list-contributor-insights-needs-wildcard-resource-table-scoped-policy-rejected|_refusal#27|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Key: dynamodb.list-contributor-insights-pages-table-and-index|_rejection#26|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Key: dynamodb.pitr-disable-naming-a-recovery-period-rejected-and-pitr-stays-enabled|_refusal#8|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Key: dynamodb.deleted-table-refuses-item-calls-and-its-name-returns-empty|_wait_gone#13|AssertionError|raise AssertionError(f"the deleted table still describes as {status!r}")
Issue-Key: dynamodb.restore-vector-index-override-attribute-name-length-bound|_until#13|AssertionError|raise AssertionError(f"{what} did not happen within the budget")
Issue-Key: dynamodb.strongly-consistent-reads-miss-an-item-once-delete-item-returns|run#27|AssertionError|assert "Item" not in txn[0], f"TransactGetItems still returned the deleted item: {txn[0]!r}"
Issue-Key: dynamodb.return-values-none-condition-denies-all-old-on-condition-check-rejected|_past_iam_lag#22|Timeout|time.sleep(wait)
Issue-Commit: ba2da556a22554316b7718b395e1638812d0c5d5

# dynamodb: 7 net-new causes — Contributor Insights authorization is not enforced and its NextToken is unvalidated, PITR disable with a recovery period is accepted, DeleteTable never completes, CreateBackup never becomes AVAILABLE, TransactGetItems serializes a missing item as {"Item": {}}, and the ReturnValues-conditioned transaction check reaches no verdict

> _Note: this issue was identified against the code base at commit `ba2da556a22554316b7718b395e1638812d0c5d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListContributorInsights

## Description
THIS BUNDLE CONTAINS 7 CAUSES.

Seven independent dynamodb defects found by the behavioral suite. They share the service token `dynamodb` and are bundled for that reason only — each must be closed on its own. (A separate issue filed in the same pass carries four further dynamodb causes in the bulk-operations and resource-policy families; this bundle stays under the ten-cause limit.)

Cause 1 of 7: Contributor Insights calls are not authorized at all — a deliberately narrow IAM grant is answered 200 instead of being denied.
AWS: Smithy (dynamodb-20120810) — DescribeContributorInsights input {TableName @required, IndexName optional @length 3..255 @pattern ^[a-zA-Z0-9_.-]+$}; ListContributorInsights input {TableName optional, NextToken, MaxResults @range max 100}. The authorization rules are AWS documented behaviour (Contributor Insights IAM reference), and the recordings establish three facts. (a) DescribeContributorInsights naming an INDEX is authorized against the INDEX resource, not the table: a grant whose Resource is the table ARN alone answers the table-level describe but is denied for `TableName`+`IndexName`, while a grant naming both the table ARN and `<tableArn>/index/<indexName>` answers both. The denial is HTTP 400 `AccessDeniedException` with the standard IAM sentence: it starts `User: arn:`, contains ` is not authorized to perform: dynamodb:DescribeContributorInsights on resource: arn:` and ends `/index/<indexName> because no identity-based policy allows the dynamodb:DescribeContributorInsights action`. Fixed text: `User: `, ` is not authorized to perform: `, ` on resource: `, ` because no identity-based policy allows the ` and ` action`; the variable parts are the calling principal's ARN, the action name and the resource ARN — all from the request context. (b) ListContributorInsights requires a wildcard `*` Resource: a grant scoped to the table ARN (even with both dynamodb:ListContributorInsights and dynamodb:DescribeContributorInsights allowed) is DENIED, not answered. (c) the same denial applies when the table-scoped grant is used to list a table that does have insights enabled.
Emulator: none of these are refused. DescribeContributorInsights on the index under a table-only grant returns 200 `{'TableName': ..., 'IndexName': 'by-region', 'ContributorInsightsStatus': 'DISABLED'}`; ListContributorInsights under a table-scoped grant returns 200 with the matching summaries (`[{'TableName': ..., 'ContributorInsightsStatus': 'ENABLED', 'ContributorInsightsMode': 'ACCESSED_AND_THROTTLED_KEYS'}]`) or 200 with an empty `ContributorInsightsSummaries` list. Replay output: `AssertionError: expected an authorization refusal, the call returned {... 'IndexName': 'by-region' ...}`; `AssertionError: the call was expected to be refused but returned {'ContributorInsightsSummaries': [{...}]}`; `AssertionError: expected the call to be denied, but it returned {'ContributorInsightsSummaries': []}`.
Why: the emulator reports success for calls AWS refuses, so least-privilege policies cannot be validated against it — a role tested here as sufficient is denied in production (and, in the index case, a role that should NOT be able to read an index's insights configuration reads it). Any policy-regression test or deployment gate run against the emulator passes while the real deployment breaks.
Fix: the authorization layer for the Contributor Insights operations in the dynamodb service crate — DescribeContributorInsights must build its authorization resource as `<tableArn>/index/<IndexName>` whenever IndexName is present (and the bare table ARN otherwise), and ListContributorInsights must require a `*` resource grant; both must emit the standard AccessDeniedException sentence with the principal, action and resource substituted.
Traces (failing check ids): dynamodb.describe-contributor-insights-index-under-table-grant-rejected, dynamodb.list-contributor-insights-table-scoped-grant-rejected, dynamodb.list-contributor-insights-needs-wildcard-resource-table-scoped-policy-rejected.

Cause 2 of 7: ListContributorInsights accepts a NextToken it never issued instead of refusing it.
AWS: Smithy (dynamodb-20120810) — ListContributorInsights is @paginated (inputToken NextToken, outputToken NextToken, pageSize MaxResults), NextToken targets NextTokenString. A NextToken value the service did not issue is refused with HTTP 400 `ValidationException` and message `The provided next token is invalid` — a fixed sentence with no variable parts. The paging itself (MaxResults=1 returning the table entry then the index entry, the last page carrying no NextToken, and an unpaged call returning both with no token) is served correctly by the emulator; only the bogus-token refusal diverges.
Emulator: the call succeeds. `ListContributorInsights(TableName=<table>, MaxResults=1, NextToken="never-issued")` answers HTTP 200 with a page of summaries and a NextToken. Replay output: `AssertionError: the call was expected to be refused but returned {'ContributorInsightsSummaries': [{...}], 'NextToken': '...'}`.
Why: a client that persists or reconstructs a pagination token (across processes, or after a code change) is supposed to be told the token is invalid and restart the walk. Here a stale or corrupted token silently restarts paging from an arbitrary position, so pages are skipped or repeated with no error — a silent data-completeness bug in any tool that enumerates insights configurations.
Fix: the ListContributorInsights handler's pagination-token decoding in the dynamodb service crate — validate the token (reject anything the service did not mint) and raise ValidationException with "The provided next token is invalid" rather than falling back to a scan position.
Traces (failing check id): dynamodb.list-contributor-insights-pages-table-and-index.

Cause 3 of 7: UpdateContinuousBackups accepts a disable request that also names RecoveryPeriodInDays, and silently disables PITR.
AWS: Smithy (dynamodb-20120810) — UpdateContinuousBackups input {TableName @required, PointInTimeRecoverySpecification @required}; PointInTimeRecoverySpecification = {PointInTimeRecoveryEnabled @required boolean, RecoveryPeriodInDays @range 1..35}; modeled errors ContinuousBackupsUnavailableException / InternalServerError / InvalidEndpointException / TableNotFoundException, so the combination rule rides on the service-common ValidationException and its wording is recorded behavior only. A specification with PointInTimeRecoveryEnabled=false AND RecoveryPeriodInDays set is refused with HTTP 400 `ValidationException` and message `Invalid Request: Cannot specify RecoveryPeriodInDays when disabling point-in-time recovery.` — fixed text, no variable parts. The refusal leaves PITR exactly as it was: still ENABLED with its previously configured period. The surrounding ladder AWS also serves: enabling with RecoveryPeriodInDays=3 reports ENABLED with 3; disabling WITHOUT a period succeeds and reports DISABLED with no RecoveryPeriodInDays; re-enabling with no period restores the 35-day default.
Emulator: the illegal combination is accepted. The call answers HTTP 200 and, worse, applies the disable: the response body reads `{'ContinuousBackupsStatus': 'ENABLED', 'PointInTimeRecoveryDescription': {'PointInTimeRecoveryStatus': 'DISABLED'}}`, i.e. PITR has been turned off by a request AWS rejects outright. Replay output: `AssertionError: the call was expected to be refused but returned {'ContinuousBackupsDescription': {'ContinuousBackupsStatus': 'ENABLED', 'PointInTimeRecoveryDescription': {'PointInTimeRecoveryStatus': 'DISABLED'}}, ...}`.
Why: this is a destructive accept. A client that sends the whole specification it last read back (period included) while flipping the flag to false is refused by AWS — and must then re-send without the period — but here the emulator disables point-in-time recovery, losing the continuous-backup window. Validation tests of a backup-policy tool therefore pass against the emulator and the tool's malformed request silently destroys recoverability in production, or vice versa.
Fix: UpdateContinuousBackups input validation in the dynamodb service crate — reject PointInTimeRecoverySpecification when PointInTimeRecoveryEnabled is false and RecoveryPeriodInDays is present, with ValidationException and AWS's sentence, BEFORE any state change; keep the enable-with-period, disable-without-period and re-enable-defaults-to-35 paths working.
Traces (failing check id): dynamodb.pitr-disable-naming-a-recovery-period-rejected-and-pitr-stays-enabled.

Cause 4 of 7: a deleted table never leaves DELETING — the delete does not complete.
AWS: recorded behavior only for the timing; the states are modeled (TableStatus includes DELETING, and DescribeTable answers ResourceNotFoundException once the table is gone). After DeleteTable is accepted the table passes through DELETING and then disappears: DescribeTable answers HTTP 400 `ResourceNotFoundException`, item calls on the name are refused, and the name no longer appears in ListTables. The suite allows a 240 s budget for that transition.
Emulator: the table stays in DELETING for the whole budget and never disappears. Replay output: `AssertionError: the deleted table still describes as 'DELETING'`.
Why: a stuck DELETING table breaks every teardown and recreate cycle — the `table_not_exists` waiter every SDK and IaC tool uses never returns, a CreateTable of the same name keeps being refused as in use, and the resources the table holds are never released. It also makes the post-delete refusal contract (item calls refused, name absent from ListTables) unreachable, so nothing that depends on a table actually being gone can be tested.
Fix: the DeleteTable state machine in the dynamodb service crate — drive DELETING to removal (purge the table and its indexes from state, then make DescribeTable answer ResourceNotFoundException and drop the name from ListTables) instead of leaving the status pinned.
Traces (failing check id): dynamodb.deleted-table-refuses-item-calls-and-its-name-returns-empty.

Cause 5 of 7: CreateBackup's backup never reaches AVAILABLE.
AWS: recorded behavior only for the timing; BackupStatus is modeled (CREATING -> AVAILABLE). A CreateBackup of a small table reports its BackupArn immediately and DescribeBackup reports BackupStatus AVAILABLE shortly after, which is the precondition for RestoreTableFromBackup. The check budgets up to 1500 s (capped by the runner's remaining time) and polls with backoff.
Emulator: the backup never becomes AVAILABLE inside the budget. Replay output: `AssertionError: the backup becoming AVAILABLE did not happen within the budget`. The preceding legs — the source table's vector index going ACTIVE and DescribeContinuousBackups reporting ENABLED — did pass, so the stall is specifically in the backup's own status transition.
Why: nothing downstream of a backup can be reached. RestoreTableFromBackup and every restore-time validation (here, the 255-character bound on a vector index override's attribute name) are unreachable, and a client polling `backup_available`-style waiters hangs forever instead of restoring.
Fix: the CreateBackup/DescribeBackup state transition in the dynamodb service crate — settle a created backup to AVAILABLE (with its BackupSizeBytes/BackupCreationDateTime) so RestoreTableFromBackup can be exercised.
Traces (failing check id): dynamodb.restore-vector-index-override-attribute-name-length-bound.

Cause 6 of 7: TransactGetItems serializes a slot whose key is absent as {"Item": {}} instead of an item-less ItemResponse.
AWS: Smithy (dynamodb-20120810) — ItemResponse is `structure { Item: AttributeMap }` with Item OPTIONAL (no @required, no @default), and TransactGetItemsOutput.Responses documents that a requested item that could not be retrieved yields an ItemResponse with no item. So a Get whose key is not present answers HTTP 200 with that position serialized as exactly `{}` — the `Item` key absent from the JSON object. In this scenario the sequence matters: once DeleteItem returns, a strongly consistent GetItem, Query, Scan, BatchGetItem and TransactGetItems must all agree the item is gone, and for TransactGetItems "gone" means an ItemResponse with no Item member.
Emulator: every ItemResponse carries an `Item` member, so a deleted key reads back as `{'Item': {}}`. Replay output: `AssertionError: TransactGetItems still returned the deleted item: {'Item': {}}`.
Why: presence of `Item` is the ONLY signal distinguishing "this key resolved to nothing" from "this key resolved to an item". SDKs expose it as optional (`hasItem()`, `item()` present/absent, `"Item" in resp["Responses"][i]`), so code branching on presence takes the found branch for a deleted key and then reads attributes out of an empty map — a deleted item looks present immediately after its own delete returns.
Related: open issue 20261208T103300Z-dynamodb-2-net-new-causes-transactgetitems-serializes-a.md describes the SAME serialization fault, reached through plain missing keys and the multi-table/100-action shapes, and open issue 20261208T001927Z-dynamodb-transactgetitems-emits-an-empty-item-member-instead.md describes it reached through a projection that resolves to nothing. Neither carries THIS check's replay key (the replay report lists it unowned), and this check reaches the fault through the read-after-delete consistency path, so it is filed with its own id; one element-wise fix to the serializer should close all of them.
Fix: the TransactGetItems response serializer in the dynamodb service crate — build each ItemResponse with `Item` UNSET whenever that transact item resolved to no attributes, deciding it per element; element count, request ordering and populated Items must not change.
Traces (failing check id): dynamodb.strongly-consistent-reads-miss-an-item-once-delete-item-returns.

Cause 7 of 7: the transaction conditioned on dynamodb:ReturnValues reaches no verdict — the check is killed at its 60 s cap.
AWS: recorded behavior only (the IAM condition key is not expressed in Smithy). With an identity policy whose Allow for dynamodb:ConditionCheckItem/PutItem is conditioned on `dynamodb:ReturnValues` = `NONE`, a TransactWriteItems whose ConditionCheck asks for ReturnValuesOnConditionCheckFailure `NONE` is ALLOWED and commits its Put (the item is then readable with a strongly consistent GetItem), while the same transaction asking for `ALL_OLD` falls outside the condition and is refused with HTTP 400 `AccessDeniedException` whose message starts `User: `, contains ` is not authorized to perform: dynamodb:ConditionCheckItem on resource: ` and ends with the standard not-allowed reason clause — and the refused transaction's Put must NOT be applied.
Emulator: no verdict. The check is killed by `Check timed out after 60.0s`. Hypothesis: the stall is in the ALLOWED leg. The harness wraps it in a retry that keeps re-sending while the refusal looks like IAM propagation lag — i.e. while the answer is AccessDeniedException ending in the not-allowed reason for ConditionCheckItem or PutItem — for up to 10 attempts with backoff. If the emulator does not evaluate the `dynamodb:ReturnValues` condition key and therefore denies the ReturnValues=NONE transaction permanently, that retry never clears and the cap is consumed before the denial leg is even attempted. Neither the model nor the recording states this, so the diagnosis is labelled a hypothesis; what IS established is that the emulator does not bring this ladder to a verdict within the cap.
Why: dynamodb:ReturnValues is how an account restricts transactional reads of prior item state. If the condition key is unevaluated, either every such Allow is dead (legitimate callers are denied, as the stall suggests) or every such restriction is ignored (callers read ALL_OLD state they are not entitled to). Both are policy-evaluation failures that cannot be detected against this emulator, and the open issue 20261128T090000Z-iam-five-policy-evaluation-causes-still-open.md on absent per-service request-context condition keys does not carry this check's replay key.
Fix: the per-request IAM context the dynamodb transaction handlers publish — populate `dynamodb:ReturnValues` from the request's ReturnValues/ReturnValuesOnConditionCheckFailure for each transact item and evaluate it in the policy check, so an Allow conditioned on NONE admits the NONE transaction and denies the ALL_OLD one with the standard AccessDeniedException sentence naming dynamodb:ConditionCheckItem, leaving the refused transaction's Put unapplied.
Traces (failing check id): dynamodb.return-values-none-condition-denies-all-old-on-condition-check-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 2500/2617 passed; 117 failures, 87 of them marked OWNED by an existing open issue. The nine failures grounding this bundle are all listed under the `### dynamodb` heading and carry no owner.

Cause 1 — Contributor Insights authorization. Expected 400 AccessDeniedException in every case; the emulator answers 200.
  check dynamodb.describe-contributor-insights-index-under-table-grant-rejected
    Table with GSI "by-region"; two assumed roles, one granted dynamodb:DescribeContributorInsights on [tableArn], one on [tableArn, tableArn/index/by-region]. Both answer the TABLE-level describe as (table, DISABLED) and the index-naming grant answers the index describe as (table, by-region, DISABLED) — those legs pass.
    expected: table-only grant + TableName&IndexName -> AccessDeniedException whose message starts "User: arn:", contains " is not authorized to perform: dynamodb:DescribeContributorInsights on resource: arn:" and ends "/index/by-region because no identity-based policy allows the dynamodb:DescribeContributorInsights action"
    actual: 200 {'TableName': 'sim2real-ciidx-480cabab9a56', 'IndexName': 'by-region', 'ContributorInsightsStatus': 'DISABLED'}
    AssertionError: expected an authorization refusal, the call returned {... 'IndexName': 'by-region' ...}
  check dynamodb.list-contributor-insights-needs-wildcard-resource-table-scoped-policy-rejected
    Role granted [dynamodb:DescribeContributorInsights, dynamodb:ListContributorInsights] scoped to the table ARN (not "*").
    expected: ListContributorInsights(TableName=<table>) denied
    actual: 200 {'ContributorInsightsSummaries': [{'TableName': 'sim2real-ciauth-911a83c3b275', 'ContributorInsightsStatus': 'ENABLED', 'ContributorInsightsMode': 'ACCESSED_AND_THROTTLED_KEYS'}]}
  check dynamodb.list-contributor-insights-table-scoped-grant-rejected
    expected: denied; actual 200 {'ContributorInsightsSummaries': []}
    AssertionError: expected the call to be denied, but it returned {'ContributorInsightsSummaries': []}

Cause 2 — unvalidated NextToken.
  check dynamodb.list-contributor-insights-pages-table-and-index
    The paging legs pass: MaxResults=1 yields the table entry then the index entry with no token on the last page, and an unpaged call returns both.
    request: ListContributorInsights(TableName=<table>, MaxResults=1, NextToken="never-issued")
    expected: ("ValidationException", "The provided next token is invalid")
    actual:   200 {'ContributorInsightsSummaries': [{...}], 'NextToken': '...'}
    AssertionError: the call was expected to be refused but returned {'ContributorInsightsSummaries': [...], 'NextToken': '...'}
    Model: ListContributorInsights paginated {inputToken NextToken, outputToken NextToken, pageSize MaxResults}; MaxResults @range max 100.

Cause 3 — PITR disable with a recovery period.
  check dynamodb.pitr-disable-naming-a-recovery-period-rejected-and-pitr-stays-enabled
    Enabling with RecoveryPeriodInDays=3 and reading back ENABLED/3 passes.
    request: UpdateContinuousBackups(PointInTimeRecoverySpecification={PointInTimeRecoveryEnabled: false, RecoveryPeriodInDays: 3})
    expected: ("ValidationException", "Invalid Request: Cannot specify RecoveryPeriodInDays when disabling point-in-time recovery.") and PITR still ENABLED with its 3-day period
    actual:   200 {'ContinuousBackupsDescription': {'ContinuousBackupsStatus': 'ENABLED', 'PointInTimeRecoveryDescription': {'PointInTimeRecoveryStatus': 'DISABLED'}}} — the refused request was applied
    AssertionError: the call was expected to be refused but returned {'ContinuousBackupsDescription': {...'PointInTimeRecoveryStatus': 'DISABLED'}, ...}
    Model: PointInTimeRecoverySpecification = {PointInTimeRecoveryEnabled required boolean, RecoveryPeriodInDays integer @range 1..35}; UpdateContinuousBackups errors = ContinuousBackupsUnavailableException / InternalServerError / InvalidEndpointException / TableNotFoundException.

Cause 4 — table stuck DELETING.
  check dynamodb.deleted-table-refuses-item-calls-and-its-name-returns-empty
    After an accepted DeleteTable, DescribeTable is polled for up to 240 s.
    expected: DescribeTable eventually ResourceNotFoundException, item calls on the name refused, name absent from ListTables
    actual:   TableStatus stays 'DELETING' for the whole budget
    AssertionError: the deleted table still describes as 'DELETING'

Cause 5 — backup never AVAILABLE.
  check dynamodb.restore-vector-index-override-attribute-name-length-bound
    The source table's vector index goes ACTIVE and DescribeContinuousBackups reports ENABLED (both pass); CreateBackup returns a BackupArn.
    expected: DescribeBackup reports BackupStatus AVAILABLE within the budget (up to 1500 s, capped by the runner's remaining time), so the restore legs can run
    actual:   never AVAILABLE
    AssertionError: the backup becoming AVAILABLE did not happen within the budget
    (The restore legs — a 256-character vector attribute name refused and creating no table, a 255-character one restoring a table whose index finds the backed-up item — were never reached and are not claimed either way.)

Cause 6 — TransactGetItems missing-item slot.
  check dynamodb.strongly-consistent-reads-miss-an-item-once-delete-item-returns
    After DeleteItem returns, the strongly consistent reads are re-checked; TransactGetItems is one of them.
    expected: the slot for the deleted key has NO "Item" member (serialized as {})
    actual:   {'Item': {}}
    AssertionError: TransactGetItems still returned the deleted item: {'Item': {}}
    Model: shape ItemResponse = structure with one OPTIONAL member Item -> AttributeMap.

Cause 7 — ReturnValues-conditioned transaction.
  check dynamodb.return-values-none-condition-denies-all-old-on-condition-check-rejected
    Policy: Allow dynamodb:ConditionCheckItem/PutItem conditioned on dynamodb:ReturnValues = NONE.
    expected leg 1: TransactWriteItems whose ConditionCheck uses ReturnValuesOnConditionCheckFailure=NONE commits, and its Put reads back with ConsistentRead
    expected leg 2: the same transaction with ALL_OLD -> 400 AccessDeniedException, message "User: <principal> is not authorized to perform: dynamodb:ConditionCheckItem on resource: <table><standard not-allowed reason>", and the Put NOT applied
    actual: no verdict — `Check timed out after 60.0s`. Leg 1 is wrapped in an IAM-propagation retry (up to 10 attempts with backoff) that keeps re-sending while the answer is AccessDeniedException ending in the not-allowed reason for ConditionCheckItem or PutItem, so a permanent denial of leg 1 consumes the cap.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the behavioral suite (simparity-behavioral-aws-v1). All nine checks are under the `### dynamodb` heading.

Cause 1 — Contributor Insights authorization (checks dynamodb.describe-contributor-insights-index-under-table-grant-rejected, dynamodb.list-contributor-insights-table-scoped-grant-rejected, dynamodb.list-contributor-insights-needs-wildcard-resource-table-scoped-policy-rejected):
1. CreateTable with a GSI named by-region; wait ACTIVE. Note tableArn and indexArn = tableArn + "/index/by-region".
2. Create two assumable roles: role T with an inline Allow of dynamodb:DescribeContributorInsights on [tableArn]; role TI with the same action on [tableArn, indexArn]. AssumeRole each.
3. With BOTH clients, DescribeContributorInsights(TableName) — assert 200 (table, DISABLED). With TI, DescribeContributorInsights(TableName, IndexName="by-region") — assert 200 (table, by-region, DISABLED). These already pass and must keep passing.
4. With T, DescribeContributorInsights(TableName, IndexName="by-region") — assert 400 AccessDeniedException whose message starts "User: arn:", contains " is not authorized to perform: dynamodb:DescribeContributorInsights on resource: arn:" and ends "/index/by-region because no identity-based policy allows the dynamodb:DescribeContributorInsights action". The emulator answers 200.
5. Create a role granted [dynamodb:ListContributorInsights, dynamodb:DescribeContributorInsights] on the table ARN only (no "*"). Call ListContributorInsights(TableName) — assert it is DENIED, both for a table with insights ENABLED and for one without. The emulator answers 200 with summaries / an empty list.
6. Regression guard: the same role with Resource "*" must still be answered.

Cause 2 — NextToken validation (check dynamodb.list-contributor-insights-pages-table-and-index):
7. Enable Contributor Insights on a table and on one of its indexes so two summaries exist. Walk ListContributorInsights with MaxResults=1 and assert the two pages carry the table and the index once each and that the last page has no NextToken; assert an unpaged call returns both. These pass.
8. Call ListContributorInsights(TableName, MaxResults=1, NextToken="never-issued"). Assert 400 ValidationException with message exactly "The provided next token is invalid". The emulator returns 200 with a page and a token.

Cause 3 — PITR disable with a period (check dynamodb.pitr-disable-naming-a-recovery-period-rejected-and-pitr-stays-enabled):
9. CreateTable, wait ACTIVE. UpdateContinuousBackups with {PointInTimeRecoveryEnabled: true, RecoveryPeriodInDays: 3}; poll DescribeContinuousBackups until ENABLED with RecoveryPeriodInDays 3.
10. UpdateContinuousBackups with {PointInTimeRecoveryEnabled: false, RecoveryPeriodInDays: 3}. Assert 400 ValidationException "Invalid Request: Cannot specify RecoveryPeriodInDays when disabling point-in-time recovery." and then assert DescribeContinuousBackups STILL reports ENABLED with RecoveryPeriodInDays 3 — nothing may change.
11. Regression guard: {PointInTimeRecoveryEnabled: false} alone must succeed and report DISABLED with no RecoveryPeriodInDays; re-enabling with no period must report ENABLED with 35.

Cause 4 — table stuck DELETING (check dynamodb.deleted-table-refuses-item-calls-and-its-name-returns-empty):
12. CreateTable, wait ACTIVE, PutItem one item, DeleteTable. Poll DescribeTable: assert it reaches ResourceNotFoundException well inside 240 s. The emulator reports 'DELETING' indefinitely.
13. Then assert item calls on the deleted name are refused and the name is absent from ListTables.

Cause 5 — backup never AVAILABLE (check dynamodb.restore-vector-index-override-attribute-name-length-bound):
14. CreateTable with a vector index; wait for the index ACTIVE and DescribeContinuousBackups ENABLED (both already work). CreateBackup.
15. Poll DescribeBackup: assert BackupStatus reaches AVAILABLE. The emulator never leaves the pre-available state.
16. Then exercise the restore legs: RestoreTableFromBackup with a vector-index override whose attribute name is 256 characters must be refused and create no table; with 255 characters it must restore a table whose VectorIndexes report that attribute, whose item reads back, and whose SearchVectors returns the backed-up item.

Cause 6 — TransactGetItems missing-item slot (check dynamodb.strongly-consistent-reads-miss-an-item-once-delete-item-returns):
17. PutItem an item, then DeleteItem it. Immediately after the delete returns, assert ALL strongly consistent reads agree it is gone: GetItem(ConsistentRead) has no Item, Query/Scan(ConsistentRead) return it in no page, BatchGetItem returns no Responses entry, and TransactGetItems returns that slot as exactly {} with NO "Item" member. The emulator returns {'Item': {}}.
18. Regression guard: a Get that DOES resolve must still carry its fully populated Item, and Responses count/order must not change.

Cause 7 — ReturnValues-conditioned transaction (check dynamodb.return-values-none-condition-denies-all-old-on-condition-check-rejected):
19. CreateTable, wait ACTIVE, and store the guard item the ConditionCheck targets.
20. Create an assumable role whose Allow of dynamodb:ConditionCheckItem and dynamodb:PutItem on the table carries Condition StringEquals dynamodb:ReturnValues = NONE. AssumeRole.
21. Send TransactWriteItems [ConditionCheck(..., ReturnValuesOnConditionCheckFailure=NONE), Put(new item)]. Assert it COMMITS and the new item reads back with ConsistentRead. Run this ONE call directly, without the suite's retry wrapper, to confirm whether it is permanently denied (the suspected stall).
22. Send the same transaction with ReturnValuesOnConditionCheckFailure=ALL_OLD. Assert 400 AccessDeniedException whose message starts "User: ", contains " is not authorized to perform: dynamodb:ConditionCheckItem on resource: " and ends with the standard not-allowed reason, and assert the Put was NOT applied.

23. All seven causes must pass before closing.
