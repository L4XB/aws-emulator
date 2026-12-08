Issue-Source: trace-sweep-divergence
Issue-Trace: fis-catalog-list-actions
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: fis-catalog-list-actions
Issue-Shape-Id: com.amazonaws.fis#FaultInjectionSimulator
Issue-Key: fis|ListActions|2xx->2xx|$.actions[arn="arn:aws:fis:us-west-2:000000000000:action/aws:network:transit-gateway-disrupt-cross-region-connectivity"].description
Issue-Key: fis|ListActions|2xx->2xx|$.actions[arn="arn:aws:fis:us-west-2:000000000000:action/aws:rds:failover-db-cluster"].description
Issue-Key: fis|ListActions|2xx->2xx|$.actions[arn="arn:aws:fis:us-west-2:000000000000:action/aws:s3:bucket-pause-replication"].description
Issue-Commit: 6da0ef0b8c77178036428bdb6cf4e593c4292aad

# FIS ListActions still serves emulator-authored description text for three built-in actions, whose published strings no report quotes yet

## Operation
ListActions

## Description
This is the remainder of the ten-key cluster filed as
`20261207T211343Z-fis-listactions-serves-wrong-description-text-for-built.md`, which quoted
AWS's published text for seven of its ten action ids. Those seven rows now serve the
published string; these three still serve a sentence this emulator wrote, so `ListActions`
(and `GetAction`, which reports the same record) still diverge on them:

- `aws:network:transit-gateway-disrupt-cross-region-connectivity`
- `aws:rds:failover-db-cluster`
- `aws:s3:bucket-pause-replication`

AWS: GET /actions returns 200 with `ListActionsResponse.actions`, a list of `ActionSummary`
whose `description` targets `ActionDescription` (`@length(min: 0, max: 512)`, pattern
`^[\s\S]+$`, documented only as "The description for the action."). The text itself is
catalog data the service owns and the Smithy model does not enumerate it, so the recorded
`ListActions` page is the only authority for it: it gives, per action id, the exact string
AWS publishes for that built-in action. The string is fixed text per id — it carries nothing
from the request, the account or the Region (only the `arn` does) — so it is a requirement
and is reproducible verbatim.

Emulator: status, ids, ARNs, targets, tags and list membership all match; only these three
`description` values diverge, each carrying the paraphrase the catalog table was seeded with
(`services/service-com-amazonaws-fis-faultinjectionsimulator/src/state/catalog.rs`, the
`ACTION_CATALOG` rows for the three ids above).

What this issue needs that its predecessor did not supply: the recorded `description` string
for each of these three ids. The predecessor report quotes the expected text for its first
seven pointers only and says of these three merely that they "diverge the same way"; the
replay harness reports which pointer diverges but not the expected value, and nothing in the
checkout records the published catalog text. Until the recorded strings are quoted (or read
from the corpus), the rows are deliberately left as they are rather than rewritten into
another invented paraphrase — the table states that convention in its own documentation ("a
row whose published string is not established keeps the text it has rather than being
restated to look published"), because a second guess would be the very defect this cluster
reports.

Fix: read the three recorded strings from the `fis-catalog-list-actions#task#1` response and
set them, character for character, as the `description` of those rows in `ACTION_CATALOG`;
then add each as a row of the published-text table in
`services/service-com-amazonaws-fis-faultinjectionsimulator/tests/all/action_description_text.rs`,
which already asserts the rule for every established row. Both readers report from that one
table, so no handler changes.

## Evidence
Fixture `fis-catalog-list-actions` step `task#1`, operation ListActions, verdict mismatch,
expected_status 200 / actual_status 200. Replay after the predecessor's fix reports the seven
quoted keys as fixed and exactly these three as still failing, with no other divergence on
the step:

- `$.actions[arn=".../action/aws:network:transit-gateway-disrupt-cross-region-connectivity"].description`
- `$.actions[arn=".../action/aws:rds:failover-db-cluster"].description`
- `$.actions[arn=".../action/aws:s3:bucket-pause-replication"].description`

The ARNs are environment-specific only in their account/Region prefix
(`arn:aws:fis:<region>:<account>:action/<id>`); the requirement is keyed by the action id,
and the description strings are fixed text with no per-run values.

Smithy citation: fis#ListActions GET /actions -> 200, `ListActionsResponse.actions:
ActionSummaryList`; `ActionSummary.description -> ActionDescription` `@length(0..512)`,
pattern `^[\s\S]+$`. The model carries no catalog text, so the recorded response is the
authority.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Call ListActions: GET /actions on the fis endpoint (`aws fis list-actions`).
3. Read the `description` of the entries whose arn ends in
   `action/aws:network:transit-gateway-disrupt-cross-region-connectivity`,
   `action/aws:rds:failover-db-cluster` and `action/aws:s3:bucket-pause-replication`, and
   compare each against the recorded response's text for that id.
4. Call GetAction on any of those three ids to confirm the same seeded text is served there
   too.
5. Replay fixture `fis-catalog-list-actions` step `task#1`: the step still reports a
   value_mismatch on these three pointers and on no others.
