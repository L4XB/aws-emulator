Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: accessanalyzer__dynamodb__iam__sts.deny-all-dynamodb-on-resource-tag-warned-list-tables-escapes-split-deny-rejected accessanalyzer__dynamodb__iam__sts.lambda-service-principal-table-policy-unflagged-but-refused-by-dynamodb-rejected accessanalyzer__dynamodb__iam__sts.return-consumed-capacity-indexes-flagged-invalid-yet-admits-indexes-read-total-read-rejected accessanalyzer__dynamodb__iam__sts.scan-beside-leading-keys-warned-reads-every-partition-query-only-grant-scan-rejected accessanalyzer__dynamodb__iam__sts.table-arn-without-account-flagged-and-its-grant-matches-no-write-denied accessanalyzer__dynamodb__iam__sts.unprefixed-table-arn-flagged-and-its-grant-matches-no-read-denied accessanalyzer__dynamodb__iam__sts.wildcard-leading-keys-condition-flagged-redundant-and-grants-every-partition-narrowed-denied
Issue-Key: accessanalyzer__dynamodb__iam__sts.deny-all-dynamodb-on-resource-tag-warned-list-tables-escapes-split-deny-rejected|run#14|AssertionError|assert warned == [(
Issue-Key: accessanalyzer__dynamodb__iam__sts.lambda-service-principal-table-policy-unflagged-but-refused-by-dynamodb-rejected|run#17|AssertionError|assert warned == [("SECURITY_WARNING", "RESTRICT_ACCESS_TO_SERVICE_PRINCIPAL"),
Issue-Key: accessanalyzer__dynamodb__iam__sts.return-consumed-capacity-indexes-flagged-invalid-yet-admits-indexes-read-total-read-rejected|run#14|AssertionError|assert flagged == [(
Issue-Key: accessanalyzer__dynamodb__iam__sts.scan-beside-leading-keys-warned-reads-every-partition-query-only-grant-scan-rejected|run#17|AssertionError|assert warned == [("WARNING", "DYNAMODB_SCAN_BYPASSES_LEADING_KEYS", _SCAN_ADVICE)], (
Issue-Key: accessanalyzer__dynamodb__iam__sts.table-arn-without-account-flagged-and-its-grant-matches-no-write-denied|run#15|AssertionError|assert flagged == [(
Issue-Key: accessanalyzer__dynamodb__iam__sts.unprefixed-table-arn-flagged-and-its-grant-matches-no-read-denied|run#17|AssertionError|assert flagged == [("ERROR", "INVALID_ARN_PREFIX",
Issue-Key: accessanalyzer__dynamodb__iam__sts.wildcard-leading-keys-condition-flagged-redundant-and-grants-every-partition-narrowed-denied|run#17|AssertionError|assert flagged == [(
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.accessanalyzer#AccessAnalyzer com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# accessanalyzer ValidatePolicy emits no DynamoDB-specific policy findings (7 causes): six checks produce no finding at all and INVALID_ARN_PREFIX is reported as INVALID_ARN

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ValidatePolicy

## Description
ValidatePolicy answers 200 with an empty `findings` list for seven policy documents that AWS flags, so policy-validation tooling reports a document as clean when AWS reports an ERROR, WARNING, SECURITY_WARNING or SUGGESTION. Each finding is identified by (findingType, issueCode, findingDetails); the fixed sentence of each findingDetails is quoted below and its variable parts (table name, condition key, tag key, condition operator) come from the policy document under validation. This is NOT the already-open 20261127T121250Z-accessanalyzer-validatepolicy-dynamodb-finding-details-wording.md (that one covers the wording of two findings the emulator DOES emit); every cause below is a finding the emulator does not emit at all, or emits under the wrong issueCode.

Cause 1 of 7 — tag-conditioned Deny on dynamodb:* draws no SECURITY_WARNING.
AWS: an IDENTITY_POLICY whose Deny on dynamodb:* carries Condition aws:ResourceTag/<key> draws findingType SECURITY_WARNING, issueCode DENY_WITH_UNSUPPORTED_TAG_CONDITION_KEY_FOR_SERVICE, findingDetails "Using the effect Deny with the condition key aws:ResourceTag/<key> and actions for services with the following prefixes can be overly permissive: dynamodb. The actions for the listed services are not denied by this statement. We recommend that you move these actions to a different statement without this condition key." (<key> is the tag key in the request's condition block). Recorded behavior only for the finding list; the finding shape is modelled (ValidatePolicyFinding.findingType/issueCode/findingDetails).
Emulator: `findings` is [].
Why: a client validating a policy before deploying it is told a Deny that DynamoDB will not honour is safe, and ships a policy that denies nothing.
Fix: accessanalyzer's ValidatePolicy handler — the service-specific finding generators.
Traces: accessanalyzer__dynamodb__iam__sts.deny-all-dynamodb-on-resource-tag-warned-list-tables-escapes-split-deny-rejected

Cause 2 of 7 — aws:Referer-scoped service grant in a table resource policy draws neither SECURITY_WARNING.
AWS: ValidatePolicy with policyType=RESOURCE_POLICY and validatePolicyResourceType=AWS::DynamoDB::Table, over a statement granting a service principal with Condition StringEquals aws:Referer, returns exactly two findings: (SECURITY_WARNING, RESTRICT_ACCESS_TO_SERVICE_PRINCIPAL) and (SECURITY_WARNING, UNTRUSTWORTHY_CONDITION_KEY).
Emulator: `findings` is [].
Why: a resource policy whose only guard is a forgeable header is reported clean, hiding a cross-account exposure.
Fix: accessanalyzer ValidatePolicy resource-policy path (AWS::DynamoDB::Table resource type).
Traces: accessanalyzer__dynamodb__iam__sts.lambda-service-principal-table-policy-unflagged-but-refused-by-dynamodb-rejected

Cause 3 of 7 — an invalid dynamodb:ReturnConsumedCapacity condition value draws no ERROR.
AWS: a condition value of INDEXES for dynamodb:ReturnConsumedCapacity draws (ERROR, DYNAMODB_INVALID_RETURN_CONSUMED_CAPACITY, "The value for dynamodb:ReturnConsumedCapacity is not valid. Update <value> to either TOTAL or NONE."), where <value> is the condition value from the request; a value of TOTAL draws nothing.
Emulator: `findings` is [].
Why: an invalid condition value that makes the grant unmatchable is reported as a valid policy.
Fix: accessanalyzer ValidatePolicy — dynamodb condition-key value validation.
Traces: accessanalyzer__dynamodb__iam__sts.return-consumed-capacity-indexes-flagged-invalid-yet-admits-indexes-read-total-read-rejected

Cause 4 of 7 — Scan beside a dynamodb:LeadingKeys condition draws no WARNING.
AWS: a statement allowing dynamodb:Query and dynamodb:Scan under ForAllValues:StringEquals dynamodb:LeadingKeys draws exactly (WARNING, DYNAMODB_SCAN_BYPASSES_LEADING_KEYS, the scan-bypass advice sentence); the Query-only twin draws nothing.
Emulator: `findings` is [].
Why: the one finding that tells a tenant-isolation author their Scan grant reads every partition is missing.
Fix: accessanalyzer ValidatePolicy — dynamodb action/condition-key cross checks.
Traces: accessanalyzer__dynamodb__iam__sts.scan-beside-leading-keys-warned-reads-every-partition-query-only-grant-scan-rejected

Cause 5 of 7 — a table ARN with an empty account field draws no ERROR.
AWS: Resource "arn:aws:dynamodb:<region>::table/<table>" draws (ERROR, MISSING_ARN_ACCOUNT, "The resource table/<table> in the arn is missing an account id. Please provide a 12 digit account id."), where <table> is the table name from the ARN; the same ARN carrying its account draws nothing.
Emulator: `findings` is [].
Why: a grant that matches no request is reported as valid.
Fix: accessanalyzer ValidatePolicy — ARN-field validation.
Traces: accessanalyzer__dynamodb__iam__sts.table-arn-without-account-flagged-and-its-grant-matches-no-write-denied

Cause 6 of 7 — a wrong ARN prefix is reported under the wrong issueCode and wording.
AWS: Resource "arnx:aws:dynamodb:..." draws exactly (ERROR, INVALID_ARN_PREFIX, "Add the required prefix (arn) to the resource ARN.").
Emulator: returns (ERROR, INVALID_ARN, "<resource> is not a resource. A resource is an ARN, such as arn:aws:s3:::bucket/*, or the wildcard *.") — right severity, wrong issueCode and wrong remediation sentence (the generic not-a-resource text instead of the prefix-specific one).
Why: a client keying remediation off issueCode never sees INVALID_ARN_PREFIX and is given advice that does not name the missing `arn` prefix.
Fix: accessanalyzer ValidatePolicy — ARN-prefix classification in the finding generator.
Traces: accessanalyzer__dynamodb__iam__sts.unprefixed-table-arn-flagged-and-its-grant-matches-no-read-denied

Cause 7 of 7 — a lone '*' pattern in a dynamodb:LeadingKeys condition draws no SUGGESTION.
AWS: ForAllValues:StringLike dynamodb:LeadingKeys ["*"] draws exactly (SUGGESTION, REDUNDANT_KEY_DUE_TO_WILDCARD_IN_CONDITION, "The key <key> in the condition block of <operator> is redundant because it is always matched. Remove this key to simplify the condition."), where <key> is the condition key and <operator> the condition operator from the request; the narrowed pattern ["north#*"] draws nothing.
Emulator: `findings` is [].
Why: an always-true condition that grants every partition is reported as a scoped grant.
Fix: accessanalyzer ValidatePolicy — redundant-condition detection.
Traces: accessanalyzer__dynamodb__iam__sts.wildcard-leading-keys-condition-flagged-redundant-and-grants-every-partition-narrowed-denied

## Evidence
Replay output, one line per cause:
- deny-all-dynamodb-on-resource-tag...: AssertionError: a tag-conditioned Deny on dynamodb:* should draw exactly that warning; got []
- lambda-service-principal-table-policy...: AssertionError: an aws:Referer-scoped service grant should draw the two warnings; got []
- return-consumed-capacity-indexes...: AssertionError: an INDEXES condition value should draw exactly the invalid-value error; got []
- scan-beside-leading-keys...: AssertionError: Scan beside a LeadingKeys condition should draw exactly the scan-bypass warning; got []
- table-arn-without-account...: AssertionError: an empty account field should draw exactly the missing-account error; got []
- unprefixed-table-arn...: expected [('ERROR','INVALID_ARN_PREFIX','Add the required prefix (arn) to the resource ARN.')]; got [('ERROR', 'INVALID_ARN', '<resource> is not a resource. A resource is an ARN, such as arn:aws:s3:::bucket/*, or the wildcard *.')]
- wildcard-leading-keys-condition...: AssertionError: a lone '*' pattern should draw exactly the redundant-key suggestion; got []
In every '[]' case the emulator answered HTTP 200 with an empty findings list, and the control document in the same check (the already-valid twin) also validated clean, so the checks agree the operation is reachable and answering.

## Steps to Reproduce
1. Boot the emulator and call accessanalyzer ValidatePolicy (paginated) with policyType=IDENTITY_POLICY and a document containing, in turn: a Deny on dynamodb:* with an aws:ResourceTag condition; an Allow on dynamodb:GetItem with Condition StringEquals dynamodb:ReturnConsumedCapacity=INDEXES; an Allow on dynamodb:Query+dynamodb:Scan under ForAllValues:StringEquals dynamodb:LeadingKeys; a Resource ARN with an empty account field; a Resource ARN whose prefix is 'arnx'; a ForAllValues:StringLike dynamodb:LeadingKeys ['*'] condition.
2. Call ValidatePolicy with policyType=RESOURCE_POLICY, validatePolicyResourceType=AWS::DynamoDB::Table and a service-principal grant conditioned on aws:Referer.
3. Observe findings == [] for six of them, and (ERROR, INVALID_ARN, ...) instead of (ERROR, INVALID_ARN_PREFIX, 'Add the required prefix (arn) to the resource ARN.') for the 'arnx' document.
