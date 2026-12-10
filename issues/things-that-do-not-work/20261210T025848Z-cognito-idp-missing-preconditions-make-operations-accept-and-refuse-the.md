Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-create-user-pool-tag-content-rules
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-create-user-pool-tag-content-rules cognito-idp-create-user-pool-tag-count-bound cognito-idp-ui-customization-requires-domain cognito-idp-list-user-pool-replicas-next-token-bounds cognito-idp-provisioned-limit-round-trip cognito-idp-associate-software-token-session-length-edge
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|CreateUserPool|4xx->2xx|$.__type
Issue-Key: cognito-idp|CreateUserPool|4xx->2xx|$.message
Issue-Key: cognito-idp|CreateUserPool|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|CreateUserPool|4xx->2xx|status
Issue-Key: cognito-idp|GetUICustomization|4xx->2xx|$.__type
Issue-Key: cognito-idp|GetUICustomization|4xx->2xx|$.message
Issue-Key: cognito-idp|GetUICustomization|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|GetUICustomization|4xx->2xx|status
Issue-Key: cognito-idp|SetUICustomization|4xx->2xx|$.__type
Issue-Key: cognito-idp|SetUICustomization|4xx->2xx|$.message
Issue-Key: cognito-idp|SetUICustomization|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|SetUICustomization|4xx->2xx|status
Issue-Key: cognito-idp|ListUserPoolReplicas|2xx->4xx|$.UserPoolReplicas
Issue-Key: cognito-idp|ListUserPoolReplicas|2xx->4xx|status
Issue-Key: cognito-idp|UpdateProvisionedLimit|2xx->4xx|$.Limit
Issue-Key: cognito-idp|UpdateProvisionedLimit|2xx->4xx|status
Issue-Key: cognito-idp|AssociateSoftwareToken|4xx->4xx|$.__type
Issue-Key: cognito-idp|AssociateSoftwareToken|4xx->4xx|$.message
Issue-Key: cognito-idp|AssociateSoftwareToken|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f

# Missing preconditions make operations accept and refuse the wrong requests

> _Note: this issue was identified against the code base at commit `8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUserPool

## Description
SHARED FAULT (6 causes). Several Cognito operations in the emulator take the wrong admission decision: three accept a request AWS refuses (no precondition check at all), two refuse a request AWS accepts, and one refuses with the wrong error class. In each case the emulator's status, error code and message all diverge from the recorded response.

Cause 1 of 6: CreateUserPool accepts reserved system tags. AWS: Smithy CreateUserPool.UserPoolTags -> UserPoolTagsType map; the operation models InvalidParameterException (400) and UserPoolTaggingException (400). Recorded response: 400, __type 'InvalidParameterException', message with the fixed text 'Caller is an end user and not allowed to mutate system tags' (no variable part), when the request supplies a tag key in the AWS-reserved 'aws:' namespace. Emulator: 200 - the pool is created with the reserved tag. The rule is that a caller may not set a reserved/system tag key; the refusal is not tied to any one tag value. Traces: cognito-idp-create-user-pool-tag-content-rules#task#1, #task#4, cognito-idp-create-user-pool-tag-count-bound#task#1.

Cause 2 of 6: GetUICustomization does not require a user pool domain. AWS: Smithy GetUICustomization models InvalidParameterException (400). Recorded response: 400, __type 'InvalidParameterException', message with the fixed text 'There has to be an existing domain associated with this user pool.' when the pool has no domain attached. Emulator: 200 with a UICustomization body. Traces: cognito-idp-ui-customization-requires-domain#task#3.

Cause 3 of 6: SetUICustomization does not require a user pool domain either, and its refusal text differs from GetUICustomization's. Recorded response: 400, __type 'InvalidParameterException', message with the fixed text 'A domain must be associated with this user pool.' Emulator: 200 and the customization is stored. Note the two operations use DIFFERENT fixed sentences; both must be reproduced as worded. Traces: cognito-idp-ui-customization-requires-domain#task#4.

Cause 4 of 6: ListUserPoolReplicas refuses a valid call. AWS: Smithy ListUserPoolReplicas output UserPoolReplicas -> UserPoolReplicaListType. Recorded response: 200 with one replica entry for the pool itself - RegionName the pool's region, Role 'PRIMARY', Status 'ACTIVE', UserPoolArn arn:aws:cognito-idp:<region>:<accountId>:userpool/<userPoolId>. Emulator: 400 and no UserPoolReplicas member - it has no primary-replica record for a pool that exists, so a client cannot enumerate replicas at all. Traces: cognito-idp-list-user-pool-replicas-next-token-bounds#task#3.

Cause 5 of 6: UpdateProvisionedLimit refuses a valid call. AWS: Smithy UpdateProvisionedLimit input is LimitDefinition (required) + RequestedLimitValue (required integer), output Limit -> LimitType (required); errors are InvalidParameterException, NotAuthorized, ResourceNotFound, ServiceQuotaExceeded, TooManyRequests. Recorded response: 200 with a Limit echoing the requested definition - LimitDefinition (Attributes.Category and LimitClass as supplied), FreeLimitValue and ProvisionedLimitValue set to the requested value. Emulator: 400 with no Limit member, so the provisioned-limit round trip is impossible. Traces: cognito-idp-provisioned-limit-round-trip#task#2.

Cause 6 of 6: AssociateSoftwareToken refuses with the wrong error class for an unusable Session. AWS: Smithy AssociateSoftwareToken.Session -> SessionType @length 20..4096 @sensitive; the operation models InvalidParameterException (400) and NotAuthorizedException (403). Recorded response: 400, __type 'InvalidParameterException', message with the fixed text 'Invalid code/session provided' (no variable part). Emulator: 400, __type 'NotAuthorizedException', x-amzn-errortype 'NotAuthorizedException:', message 'Invalid session for the user.' Traces: cognito-idp-associate-software-token-session-length-edge#task#2.

Why: causes 1-3 let the emulator accept requests AWS rejects, so code is validated against a permissive mock and then fails in production - a Terraform/CDK plan that sets a reserved tag or configures managed-login UI before attaching a domain succeeds locally and breaks on deploy. Causes 4 and 5 make a supported read/write path unusable against the emulator, so clients that enumerate replicas or manage provisioned limits cannot be exercised at all. Cause 6 flips an InvalidParameterException into NotAuthorizedException: SDK retry/auth-refresh logic treats the latter as a credential problem and re-authenticates instead of surfacing the bad session to the caller.

Fix: add the missing precondition checks in the CreateUserPool tag-validation path (reject reserved tag-key namespaces) and in the GetUICustomization / SetUICustomization handlers (require an attached pool domain, each with its own message); seed the primary replica record in the user-pool state so ListUserPoolReplicas can answer; implement UpdateProvisionedLimit's handler to persist and echo LimitType; and correct AssociateSoftwareToken's session-failure path to raise InvalidParameterException with AWS's wording.

Traces: see each cause; representative cognito-idp-create-user-pool-tag-content-rules#task#1.

## Evidence
Representative (CreateUserPool, cognito-idp-create-user-pool-tag-content-rules#task#1):
Expected: 400, $.__type = 'InvalidParameterException', $.message = 'Caller is an end user and not allowed to mutate system tags', x-amzn-errortype shaped as InvalidParameterException.
Actual:   200, no error members at all.

- GetUICustomization (cognito-idp-ui-customization-requires-domain#task#3): expected 400 InvalidParameterException 'There has to be an existing domain associated with this user pool.'; actual 200.
- SetUICustomization (same fixture, task#4): expected 400 InvalidParameterException 'A domain must be associated with this user pool.'; actual 200.
- ListUserPoolReplicas (cognito-idp-list-user-pool-replicas-next-token-bounds#task#3): expected 200 with $.UserPoolReplicas = [{RegionName, Role 'PRIMARY', Status 'ACTIVE', UserPoolArn arn:aws:cognito-idp:<region>:<accountId>:userpool/<userPoolId>}]; actual 400, member absent.
- UpdateProvisionedLimit (cognito-idp-provisioned-limit-round-trip#task#2): expected 200 with $.Limit = {FreeLimitValue, LimitDefinition{Attributes{Category}, LimitClass}, ProvisionedLimitValue}; actual 400, member absent.
- AssociateSoftwareToken (cognito-idp-associate-software-token-session-length-edge#task#2): expected __type 'InvalidParameterException' / 'Invalid code/session provided'; actual __type 'NotAuthorizedException' / 'Invalid session for the user.'

The region, account id, pool id and the 120 limit value in the recordings are per-run values; the requirements are the admission decisions, the error codes and the fixed message sentences.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus.
2. Representative: fixture cognito-idp-create-user-pool-tag-content-rules, step task#1 - CreateUserPool with a UserPoolTags key in the reserved 'aws:' namespace; observe 200 instead of 400 InvalidParameterException 'Caller is an end user and not allowed to mutate system tags'.
3. cognito-idp-ui-customization-requires-domain#task#3 and #task#4 - against a pool with NO domain attached, call GetUICustomization then SetUICustomization; both must be refused 400 with their own message.
4. cognito-idp-list-user-pool-replicas-next-token-bounds#task#3 - ListUserPoolReplicas for an existing pool; expect 200 with the PRIMARY/ACTIVE self replica.
5. cognito-idp-provisioned-limit-round-trip#task#2 - UpdateProvisionedLimit with a LimitDefinition and RequestedLimitValue; expect 200 echoing Limit.
6. cognito-idp-associate-software-token-session-length-edge#task#2 - AssociateSoftwareToken with a Session that cannot be resolved; expect InvalidParameterException 'Invalid code/session provided'.
7. Re-replay all 6 bindings after the fix.
