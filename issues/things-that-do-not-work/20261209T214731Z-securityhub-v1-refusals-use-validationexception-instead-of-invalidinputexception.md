Issue-Source: trace-sweep-divergence
Issue-Trace: securityhub-describe-products-page-size-bounds
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityhub-describe-products-page-size-bounds securityhub-listing-page-size-above-maximum securityhub-finding-reads-input-validation securityhub-get-configuration-policy-association-missing-target-refused securityhub-get-enabled-standards-max-results-out-of-range securityhub-list-configuration-policies-max-results-above-bound-refused securityhub-list-configuration-policy-associations-max-results-above-bound-refused
Issue-Shape-Id: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Key: securityhub|DescribeProducts|4xx->4xx|$.Code
Issue-Key: securityhub|DescribeProducts|4xx->4xx|$.Message
Issue-Key: securityhub|DescribeProducts|4xx->4xx|$.RequestId
Issue-Key: securityhub|DescribeProducts|4xx->4xx|$.Type
Issue-Key: securityhub|DescribeProducts|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: securityhub|GetFindings|4xx->4xx|$.Code
Issue-Key: securityhub|GetFindings|4xx->4xx|$.Message
Issue-Key: securityhub|GetFindings|4xx->4xx|$.RequestId
Issue-Key: securityhub|GetFindings|4xx->4xx|$.Type
Issue-Key: securityhub|GetFindings|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: securityhub|GetFindingHistory|4xx->4xx|$.Code
Issue-Key: securityhub|GetFindingHistory|4xx->4xx|$.Message
Issue-Key: securityhub|GetFindingHistory|4xx->4xx|$.RequestId
Issue-Key: securityhub|GetFindingHistory|4xx->4xx|$.Type
Issue-Key: securityhub|GetFindingHistory|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: securityhub|GetConfigurationPolicyAssociation|4xx->4xx|$.Code
Issue-Key: securityhub|GetConfigurationPolicyAssociation|4xx->4xx|$.Message
Issue-Key: securityhub|GetConfigurationPolicyAssociation|4xx->4xx|$.RequestId
Issue-Key: securityhub|GetConfigurationPolicyAssociation|4xx->4xx|$.Type
Issue-Key: securityhub|GetConfigurationPolicyAssociation|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: securityhub|GetEnabledStandards|4xx->4xx|$.Code
Issue-Key: securityhub|GetEnabledStandards|4xx->4xx|$.Message
Issue-Key: securityhub|GetEnabledStandards|4xx->4xx|$.RequestId
Issue-Key: securityhub|GetEnabledStandards|4xx->4xx|$.Type
Issue-Key: securityhub|GetEnabledStandards|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: securityhub|ListConfigurationPolicies|4xx->4xx|$.Code
Issue-Key: securityhub|ListConfigurationPolicies|4xx->4xx|$.Message
Issue-Key: securityhub|ListConfigurationPolicies|4xx->4xx|$.RequestId
Issue-Key: securityhub|ListConfigurationPolicies|4xx->4xx|$.Type
Issue-Key: securityhub|ListConfigurationPolicies|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: securityhub|ListConfigurationPolicyAssociations|4xx->4xx|$.Code
Issue-Key: securityhub|ListConfigurationPolicyAssociations|4xx->4xx|$.Message
Issue-Key: securityhub|ListConfigurationPolicyAssociations|4xx->4xx|$.RequestId
Issue-Key: securityhub|ListConfigurationPolicyAssociations|4xx->4xx|$.Type
Issue-Key: securityhub|ListConfigurationPolicyAssociations|4xx->4xx|$headers.x-amzn-errortype
Issue-Commit: 10a0108f33a542c71a7b8058b06b381a8c3e956a

# securityhub v1 refusals use ValidationException instead of InvalidInputException and serve no error body

> _Note: this issue was identified against the code base at commit `10a0108f33a542c71a7b8058b06b381a8c3e956a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeProducts

## Description
This issue bundles 7 causes that share one root fault: on the classic (v1) Security Hub operations, a rejected input is answered with the wrong error TYPE and with no error body at all. The emulator returns HTTP 400 carrying x-amzn-errortype: ValidationException, but these operations do not model ValidationException - they model InvalidInputException - and the response body omits all of $.Code, $.Type, $.Message and $.RequestId.

Cause 1 of 7: DescribeProducts with MaxResults=0.
AWS: Smithy (com-amazonaws-securityhub-securityhubapiservice) DescribeProducts, GET /products, MaxResults @httpQuery @range min 1 max 100; modeled errors are InternalException (500), InvalidAccessException (401), InvalidInputException (400, "The request was rejected because you supplied an invalid or out-of-range value for an input parameter", members Message and Code) and LimitExceededException (429) - ValidationException is NOT among them. Status 400, error code InvalidInputException, Message "Invalid parameter 'MaxResults'. '0' is less than minimum value: '1'." Fixed text: "Invalid parameter '", "'. '", "' is less than minimum value: '", "'." Variable: the member name ('MaxResults') and rejected value ('0') from the request, and the bound ('1') from the member's @range min. The recorded body also carries Type and RequestId (recorded behavior only; RequestId is per-run and not asserted).
Emulator: status 400 is right, but x-amzn-errortype is 'ValidationException' instead of the operation's modeled InvalidInputException, and the body has no Code, Type, Message or RequestId.
Why: an SDK matches the error against the operation's modeled error set. ValidationException is not in that set for DescribeProducts, so the client falls through to a generic/unmodeled service error instead of InvalidInputException, and client code that catches InvalidInputException (the documented way to detect a bad input parameter) never fires. With no Message the user is told nothing about which parameter was out of range.
Fix: the DescribeProducts input validation path and the securityhub error serializer - the validation must raise the operation's modeled InvalidInputException, and the serializer must render the full error envelope (Code, Type, Message, RequestId) plus the matching x-amzn-errortype header.
Traces: fixture securityhub-describe-products-page-size-bounds, steps task#1 and task#2; also securityhub-listing-page-size-above-maximum step task#1.

Cause 2 of 7: GetFindings with MaxResults=101.
AWS: Smithy GetFindings, POST /findings, MaxResults @range min 1 max 100; modeled errors InternalException (500), InvalidAccessException (401), InvalidInputException (400), LimitExceededException (429). Status 400, code InvalidInputException, Message "Invalid parameter 'MaxResults'. '101' is greater than maximum value: 100." Fixed text: "Invalid parameter '", "'. '", "' is greater than maximum value: ", "." Variable: member name and value from the request, 100 from @range max.
Emulator: 400 with x-amzn-errortype 'ValidationException' (unmodeled for this op) and an empty error body.
Why: as cause 1.
Fix: same - GetFindings validation + error serializer.
Traces: fixture securityhub-finding-reads-input-validation, steps task#1 and task#2.

Cause 3 of 7: GetFindingHistory with MaxResults=101.
AWS: Smithy GetFindingHistory, POST /findingHistory/get, MaxResults @range min 1 max 100; same modeled error set with InvalidInputException (400). Status 400, code InvalidInputException, Message "Invalid parameter 'MaxResults'. '101' is greater than maximum value: 100."
Emulator: 400, x-amzn-errortype 'ValidationException', no error body.
Why: as cause 1.
Fix: same.
Traces: fixture securityhub-finding-reads-input-validation, step task#3.

Cause 4 of 7: GetConfigurationPolicyAssociation with Target omitted.
AWS: Smithy GetConfigurationPolicyAssociation, POST /configurationPolicyAssociation/get, input member Target @required; modeled errors AccessDeniedException (403), InternalException (500), InvalidAccessException (401), InvalidInputException (400), LimitExceededException (429), ResourceNotFoundException (404). A missing required member is refused with status 400, code InvalidInputException, Message "Missing required parameter: 'Target'." Fixed text: "Missing required parameter: '", "'." Variable: the missing member's name, taken from the request shape.
Emulator: 400 with x-amzn-errortype 'ValidationException' and no Code/Type/Message/RequestId in the body.
Why: as cause 1 - and here the caller also loses the name of the parameter it forgot.
Fix: the GetConfigurationPolicyAssociation required-member check + error serializer.
Traces: fixture securityhub-get-configuration-policy-association-missing-target-refused, step task#1.

Cause 5 of 7: GetEnabledStandards with MaxResults=0.
AWS: Smithy GetEnabledStandards, POST /standards/get, MaxResults @range min 1 max 100; modeled InvalidInputException (400). Status 400, code InvalidInputException, Message "Invalid parameter 'MaxResults'. '0' is less than minimum value: '1'."
Emulator: 400, x-amzn-errortype 'ValidationException', no error body.
Why: as cause 1.
Fix: same.
Traces: fixture securityhub-get-enabled-standards-max-results-out-of-range, steps task#1 and task#2.

Cause 6 of 7: ListConfigurationPolicies with MaxResults=101.
AWS: Smithy ListConfigurationPolicies, GET /configurationPolicy/list, MaxResults @httpQuery @range min 1 max 100; modeled errors include InvalidInputException (400) and AccessDeniedException (403) - not ValidationException. Status 400, code InvalidInputException, Message "Invalid parameter 'MaxResults'. '101' is greater than maximum value: 100."
Emulator: 400, x-amzn-errortype 'ValidationException', no error body.
Why: as cause 1.
Fix: same.
Traces: fixture securityhub-list-configuration-policies-max-results-above-bound-refused, step task#1.

Cause 7 of 7: ListConfigurationPolicyAssociations with MaxResults=101.
AWS: Smithy ListConfigurationPolicyAssociations; MaxResults @range min 1 max 100; modeled InvalidInputException (400). Status 400, code InvalidInputException, Message "Invalid parameter 'MaxResults'. '101' is greater than maximum value: 100."
Emulator: 400, x-amzn-errortype 'ValidationException', no error body.
Why: as cause 1.
Fix: same.
Traces: fixture securityhub-list-configuration-policy-associations-max-results-above-bound-refused, step task#1.

Note: the same missing-error-body fault on the v2/connector surface, where the error TYPE is already correct, is filed separately as the 'securityhub ValidationException refusals omit the error body' issue from this sweep. Neither of the open securityhub issues (mutation read-back 20261029T180317Z, ListSecurityControlDefinitions catalog 20261119T005715Z) covers error typing or the error envelope.

## Evidence
Cluster service=securityhub|DescribeProducts|status=400->400|keys=$.Code,$.Message,$.RequestId,$.Type,$headers.x-amzn-errortype - fixture securityhub-describe-products-page-size-bounds, step task#1, verdict mismatch, expected_status 400, actual_status 400. Detail: "$.Code: missing (expected 'InvalidInputException', got None); $.Type: missing (expected 'InvalidInputException', got None); $.RequestId: missing (expected '<shaped-not-asserted>', got None); $.Message: missing (expected \"Invalid parameter 'MaxResults'. '0' is less than minimum value: '1'.\", got None); $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')". Affected: #task#1, #task#2, securityhub-listing-page-size-above-maximum#task#1.

Cluster service=securityhub|GetFindings|status=400->400 - fixture securityhub-finding-reads-input-validation#task#1: expected Code/Type 'InvalidInputException' and Message "Invalid parameter 'MaxResults'. '101' is greater than maximum value: 100."; all four members got None, x-amzn-errortype got 'ValidationException'. Affected: #task#1, #task#2.

Cluster service=securityhub|GetFindingHistory|status=400->400 - fixture securityhub-finding-reads-input-validation#task#3: same expected code and Message; members None, errortype 'ValidationException'.

Cluster service=securityhub|GetConfigurationPolicyAssociation|status=400->400 - fixture securityhub-get-configuration-policy-association-missing-target-refused#task#1: expected Code/Type 'InvalidInputException', Message "Missing required parameter: 'Target'."; members None, errortype 'ValidationException'.

Cluster service=securityhub|GetEnabledStandards|status=400->400 - fixture securityhub-get-enabled-standards-max-results-out-of-range#task#1: expected Message "Invalid parameter 'MaxResults'. '0' is less than minimum value: '1'."; members None, errortype 'ValidationException'. Affected: #task#1, #task#2.

Cluster service=securityhub|ListConfigurationPolicies|status=400->400 - fixture securityhub-list-configuration-policies-max-results-above-bound-refused#task#1: expected Message "Invalid parameter 'MaxResults'. '101' is greater than maximum value: 100."; members None, errortype 'ValidationException'.

Cluster service=securityhub|ListConfigurationPolicyAssociations|status=400->400 - fixture securityhub-list-configuration-policy-associations-max-results-above-bound-refused#task#1: identical expectation and identical divergence.

Smithy evidence that ValidationException is wrong here: DescribeProducts, GetFindings, GetFindingHistory, GetEnabledStandards all declare errors [InternalException 500, InvalidAccessException 401, InvalidInputException 400, LimitExceededException 429]; ListConfigurationPolicies and GetConfigurationPolicyAssociation add AccessDeniedException 403 (and ResourceNotFoundException 404) - none of the six lists ValidationException. The 'shaped-not-asserted' expectation on the header means its value is not pinned to the recording, but a header naming an error the operation does not model is still a divergence from the recorded InvalidInputException body.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture securityhub-describe-products-page-size-bounds.
2. At step task#1 the fixture issues GET /products?MaxResults=0 (DescribeProducts).
3. Observe HTTP 400 with header x-amzn-errortype: ValidationException and an error body with no Code, Type, Message or RequestId; the recording has Code=Type='InvalidInputException' and Message "Invalid parameter 'MaxResults'. '0' is less than minimum value: '1'."
4. Repeat for securityhub-finding-reads-input-validation task#1 (POST /findings, MaxResults=101) and task#3 (POST /findingHistory/get, MaxResults=101), securityhub-get-enabled-standards-max-results-out-of-range task#1 (POST /standards/get, MaxResults=0), securityhub-list-configuration-policies-max-results-above-bound-refused task#1 (GET /configurationPolicy/list?MaxResults=101), securityhub-list-configuration-policy-associations-max-results-above-bound-refused task#1, and securityhub-get-configuration-policy-association-missing-target-refused task#1 (POST /configurationPolicyAssociation/get with no Target).
5. Each returns the same shape of refusal: 400, x-amzn-errortype ValidationException, empty error body - instead of a serialized InvalidInputException with the parameter-specific Message.
