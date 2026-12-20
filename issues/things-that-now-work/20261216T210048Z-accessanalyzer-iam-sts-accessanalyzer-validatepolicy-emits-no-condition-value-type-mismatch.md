Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: accessanalyzer__iam__sts.session-policy-date-condition-given-a-word-warned-and-never-matches-rejected accessanalyzer__iam__sts.session-policy-deny-bool-given-an-integer-warned-and-fires-rejected accessanalyzer__iam__sts.trust-policy-epoch-bound-given-a-word-warned-and-assume-role-rejected
Issue-Key: accessanalyzer__iam__sts.session-policy-date-condition-given-a-word-warned-and-never-matches-rejected|run#14|AssertionError|assert warned == [(
Issue-Key: accessanalyzer__iam__sts.session-policy-deny-bool-given-an-integer-warned-and-fires-rejected|run#14|AssertionError|assert warned == [(
Issue-Key: accessanalyzer__iam__sts.trust-policy-epoch-bound-given-a-word-warned-and-assume-role-rejected|run#8|AssertionError|assert warned == [(
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.accessanalyzer#AccessAnalyzer com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# accessanalyzer ValidatePolicy emits no condition-value type-mismatch findings (3 causes): TYPE_MISMATCH_DATE, TYPE_MISMATCH_BOOLEAN and TYPE_MISMATCH_NUMBER are all missing

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ValidatePolicy

## Description
ValidatePolicy answers 200 with an empty `findings` list for three documents whose condition value does not match the type its condition operator requires. The three findings differ only in operator family, but each is a separate generator (date, boolean, numeric) and each has its own issueCode and fixed findingDetails sentence; the operator name inside the boolean/number sentences is taken from the request's condition block.

Cause 1 of 3 — a date operator given a word.
AWS: an IDENTITY_POLICY statement with Condition DateLessThan aws:CurrentTime = "someday" draws exactly (WARNING, TYPE_MISMATCH_DATE, "The date condition operator is used with an invalid value. Specify a valid date using YYYY-MM-DD or other ISO 8601 date/time format."); the same Allow bounded by an ISO 8601 instant draws nothing. Recorded behavior only for the finding list; finding shape is modelled (ValidatePolicyFinding).
Emulator: findings == [].
Why: a session policy whose date bound can never match is reported clean, so the author ships a grant that matches no request.
Fix: accessanalyzer ValidatePolicy handler — condition-value type checks.
Traces: accessanalyzer__iam__sts.session-policy-date-condition-given-a-word-warned-and-never-matches-rejected

Cause 2 of 3 — a Bool operator given an integer.
AWS: Condition Bool aws:ViaAWSService = 7 draws exactly (WARNING, TYPE_MISMATCH_BOOLEAN, "Add a valid Boolean value (true or false) for the condition operator <operator>."), with <operator> = Bool from the request; the same Deny with the string "true" draws nothing.
Emulator: findings == [].
Why: a Deny whose Bool value is not a boolean is reported clean, though IAM then grades it as false and the Deny fires where the author did not expect it.
Fix: same generator path as cause 1.
Traces: accessanalyzer__iam__sts.session-policy-deny-bool-given-an-integer-warned-and-fires-rejected

Cause 3 of 3 — a numeric operator given a word, in a trust policy.
AWS: ValidatePolicy with policyType=RESOURCE_POLICY and validatePolicyResourceType=AWS::IAM::AssumeRolePolicyDocument over a trust policy bounding aws:EpochTime with NumericLessThan "next-century" draws exactly (WARNING, TYPE_MISMATCH_NUMBER, "Add a valid numeric value for the condition operator <operator>."), with <operator> = NumericLessThan from the request; the numeric bound draws nothing.
Emulator: findings == [].
Why: a trust policy that STS will then refuse every AssumeRole against is reported as clean.
Fix: accessanalyzer ValidatePolicy resource-policy path (AWS::IAM::AssumeRolePolicyDocument).
Traces: accessanalyzer__iam__sts.trust-policy-epoch-bound-given-a-word-warned-and-assume-role-rejected

## Evidence
- session-policy-date-condition-given-a-word...: AssertionError: a date condition given a word should draw only the date type warning; got []
- session-policy-deny-bool-given-an-integer...: AssertionError: a Bool condition given an integer should draw only the Boolean type warning; got []
- trust-policy-epoch-bound-given-a-word...: AssertionError: a numeric bound given a word should draw only the number type warning; got []
All three answered HTTP 200 with findings == []; the well-typed control document in each check also validated clean, so the operation is reachable.

## Steps to Reproduce
1. Call ValidatePolicy(policyType=IDENTITY_POLICY) with {"Effect":"Allow","Action":"iam:GetRole","Resource":<role arn>,"Condition":{"DateLessThan":{"aws:CurrentTime":"someday"}}} — expect one WARNING/TYPE_MISMATCH_DATE finding, observe [].
2. Call ValidatePolicy(policyType=IDENTITY_POLICY) with a Deny carrying {"Bool":{"aws:ViaAWSService":7}} — expect WARNING/TYPE_MISMATCH_BOOLEAN, observe [].
3. Call ValidatePolicy(policyType=RESOURCE_POLICY, validatePolicyResourceType=AWS::IAM::AssumeRolePolicyDocument) with a trust policy using {"NumericLessThan":{"aws:EpochTime":"next-century"}} — expect WARNING/TYPE_MISMATCH_NUMBER, observe [].
