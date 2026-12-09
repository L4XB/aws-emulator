Issue-Source: trace-sweep-divergence
Issue-Trace: cfn-resource-drifts-status-filter-count-edge
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cfn-resource-drifts-status-filter-count-edge cloudformation-start-resource-scan-request-length-edges cloudformation-delete-stack-deletion-mode-values cloudformation-describe-publisher-id-length-edge cfn-describe-stack-instance-account-region-pattern cloudformation-stack-set-operations-paged-one-per-page list-stack-set-operations-page-input-bounds
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|DescribeStackResourceDrifts|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|StartResourceScan|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|DeleteStack|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|DescribePublisher|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|DescribeStackInstance|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|ListStackSetOperations|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Commit: 4acdbe645af2eef20638a40e0fb2b2afa27ad3ec

# ValidationError message rendering diverges on list values, enum sets, reported patterns and error count (6 causes)

> _Note: this issue was identified against the code base at commit `4acdbe645af2eef20638a40e0fb2b2afa27ad3ec`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStackResourceDrifts

## Description
This bundle carries SIX causes, all in how the constraint-refusal message is rendered (status 400 and Error.Code 'ValidationError' already match in every one). All six must be closed before submitting.

Cause 1 of 6 — a rejected list value is rendered as a count instead of its elements.
AWS: Smithy models DescribeStackResourceDrifts.StackResourceDriftStatusFilters as a list with @length min 1 max 4. The recorded refusal renders the offending list itself: "1 validation error detected: Value '[IN_SYNC, MODIFIED, DELETED, NOT_CHECKED, UNKNOWN]' at 'stackResourceDriftStatusFilters' failed to satisfy constraint: Member must have length less than or equal to 4" — fixed text as above, with the variable part being the submitted elements in request order, comma-and-space separated inside square brackets.
Emulator: substitutes a cardinality for the value — "Value '5 items' at 'stackResourceDriftStatusFilters' ...".
Why: the caller cannot see which filters it sent were rejected, and '5 items' is wording no AWS message uses.
Fix: the ValidationError message builder's rendering of list-typed members. Traces: cfn-resource-drifts-status-filter-count-edge#task#5 (cluster also covers task#6).

Cause 2 of 6 — the same list-rendering defect on StartResourceScan.
AWS: the recorded refusal quotes the full submitted list, '[AWS::NoSuchService::Type1, AWS::NoSuchService::Type2, … ]', in the same bracketed, comma-separated form.
Emulator: the list is not rendered as AWS renders it.
Why/Fix: as Cause 1. Traces: cloudformation-start-resource-scan-request-length-edges#task#2.

Cause 3 of 6 — enum value sets are listed in model-declaration order instead of AWS's order.
AWS: DeleteStack.DeletionMode is Smithy enum DeletionMode (declared STANDARD, FORCE_DELETE_STACK). The recorded refusal is "1 validation error detected: Value 'FORCE' at 'deletionMode' failed to satisfy constraint: Member must satisfy enum value set: [FORCE_DELETE_STACK, STANDARD]" — AWS renders the permitted set sorted, not in declaration order.
Emulator: '[STANDARD, FORCE_DELETE_STACK]'.
Why: clients and operators asserting on or parsing the permitted-value list see a different set ordering than AWS emits for every enum member.
Fix: the enum-set rendering in the ValidationError message builder. Traces: cloudformation-delete-stack-deletion-mode-values#task#3 (cluster also covers task#4).

Cause 4 of 6 — the reported regular expression is the model @pattern with its anchors stripped, not the pattern AWS reports.
AWS: DescribePublisher.PublisherId is modeled @pattern ^[0-9a-zA-Z]{12,40}$, but the recorded refusal reports the service's own pattern: '… failed to satisfy constraint: Member must satisfy regular expression pattern: [0-9a-zA-Z-]{6,40}'. The reported pattern is per-member service text, not a transformation of the model trait.
Emulator: reports '[0-9a-zA-Z]{12,40}' — the model pattern with ^ and $ removed.
Why: a client that validates locally against the pattern the service reports builds the wrong rule (it would reject the hyphenated 6-character publisher ids AWS accepts).
Fix: the per-member reported-pattern table used by the ValidationError message builder. Traces: cloudformation-describe-publisher-id-length-edge#task#1 (cluster also covers task#2).

Cause 5 of 6 — co-occurring length and pattern violations are collapsed into one error, and the pattern is reported unanchored.
AWS: for DescribeStackInstance.StackInstanceAccount (Smithy: Account @pattern ^[0-9]{12}$) with an 11-digit value, the recorded refusal reports BOTH violations, count-prefixed and semicolon-separated: "2 validation errors detected: Value '<value>' at 'stackInstanceAccount' failed to satisfy constraint: Member must have length greater than or equal to 12; Value '<value>' at 'stackInstanceAccount' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9]{12}$" — note the plural 'validation errors detected' and the anchored pattern.
Emulator: '1 validation error detected: …Member must satisfy regular expression pattern: [0-9]{12}' — the minimum-length violation is dropped and the anchors are stripped.
Why: the caller is told one rule failed when two did, and gets a pattern that is not the one AWS reports.
Fix: constraint-violation accumulation (collect all violations per member before formatting) plus the reported-pattern rendering. Traces: cfn-describe-stack-instance-account-region-pattern#task#1 (cluster also covers task#2 and task#3).

Cause 6 of 6 — the invalid-NextToken refusal uses the wrong wording on ListStackSetOperations.
AWS: 400 ValidationError with the fixed message 'NextToken is not valid' — this operation's wording does not quote the token.
Emulator: '<token> is not a valid NextToken' (the wording AWS uses on other list paths), i.e. the right refusal with the wrong per-operation text.
Why: message assertions and log scraping on this operation see foreign text; the emulator leaks the submitted token into a message AWS keeps token-free.
Fix: the per-operation invalid-token message for ListStackSetOperations (see also the bundle 'nextToken is refused as a modeled length violation instead of AWS's invalid-token refusal', which owns the related length-precheck defect). Traces: cloudformation-stack-set-operations-paged-one-per-page#task#8 (cluster also covers list-stack-set-operations-page-input-bounds#task#4).

## Evidence
Cause 1 (cfn-resource-drifts-status-filter-count-edge#task#5, 400->400): expected "Value '[IN_SYNC, MODIFIED, DELETED, NOT_CHECKED, UNKNOWN]' at 'stackResourceDriftStatusFilters' failed to satisfy constraint: Member must have length less than or equal to 4"; actual "Value '5 items' at 'stackResourceDriftStatusFilters' failed to satisfy constraint: Member must have length less than or equal to 4".
Cause 2 (cloudformation-start-resource-scan-request-length-edges#task#2, 400->400): expected message quotes '[AWS::NoSuchService::Type1, AWS::NoSuchService::Type2, …]'.
Cause 3 (cloudformation-delete-stack-deletion-mode-values#task#3, 400->400): expected '… enum value set: [FORCE_DELETE_STACK, STANDARD]'; actual '… enum value set: [STANDARD, FORCE_DELETE_STACK]'. Smithy DeletionMode values: [STANDARD, FORCE_DELETE_STACK].
Cause 4 (cloudformation-describe-publisher-id-length-edge#task#1, 400->400): expected '…regular expression pattern: [0-9a-zA-Z-]{6,40}'; actual '…regular expression pattern: [0-9a-zA-Z]{12,40}'. Smithy PublisherId @pattern ^[0-9a-zA-Z]{12,40}$, @length 1..40.
Cause 5 (cfn-describe-stack-instance-account-region-pattern#task#1, 400->400): expected "2 validation errors detected: Value '12345678901' at 'stackInstanceAccount' failed to satisfy constraint: Member must have length greater than or equal to 12; Value '12345678901' at 'stackInstanceAccount' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9]{12}$"; actual "1 validation error detected: Value '12345678901' at 'stackInstanceAccount' failed to satisfy constraint: Member must satisfy regular expression pattern: [0-9]{12}". Smithy StackInstance.Account @pattern ^[0-9]{12}$.
Cause 6 (cloudformation-stack-set-operations-paged-one-per-page#task#8, 400->400): expected 'NextToken is not valid'; actual '<token> is not a valid NextToken'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. cfn-resource-drifts-status-filter-count-edge#task#5 — DescribeStackResourceDrifts with 5 StackResourceDriftStatusFilters; compare the rendered value ('5 items' vs the bracketed element list).
3. cloudformation-delete-stack-deletion-mode-values#task#3 — DeleteStack with DeletionMode=FORCE; compare the enum value set ordering.
4. cloudformation-describe-publisher-id-length-edge#task#1 — DescribePublisher with a 41-character PublisherId; compare the reported regular expression.
5. cfn-describe-stack-instance-account-region-pattern#task#1 — DescribeStackInstance with an 11-digit StackInstanceAccount; the recorded response reports two violations, the emulator one.
6. cloudformation-start-resource-scan-request-length-edges#task#2 and cloudformation-stack-set-operations-paged-one-per-page#task#8 for the remaining two causes.
