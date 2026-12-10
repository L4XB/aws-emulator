Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-delete-user-pool-client-id-length-bounds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-delete-user-pool-client-id-length-bounds cognito-idp-delete-user-pool-client-id-pattern-bounds cognito-idp-describe-branding-by-client-id-length-edges cognito-idp-describe-user-pool-client-id-length-bounds cognito-idp-delete-domain-length-edges cognito-idp-update-domain-length-edges update-user-pool-domain-pattern-edge cognito-idp-delete-terms-user-pool-id-length-edge cognito-idp-describe-terms-user-pool-id-length-edge admin-disable-user-id-pattern-edges list-passkeys-token-and-page-token-pattern-edges
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|DeleteUserPoolDomain|4xx->4xx|$.message
Issue-Key: cognito-idp|UpdateUserPoolDomain|4xx->4xx|$.message
Issue-Key: cognito-idp|UpdateUserPoolDomain|4xx->4xx|$.__type
Issue-Key: cognito-idp|UpdateUserPoolDomain|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|DeleteTerms|4xx->4xx|$.message
Issue-Key: cognito-idp|DescribeTerms|4xx->4xx|$.message
Issue-Key: cognito-idp|AdminDisableUser|4xx->4xx|$.__type
Issue-Key: cognito-idp|AdminDisableUser|4xx->4xx|$.message
Issue-Key: cognito-idp|AdminDisableUser|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|ListWebAuthnCredentials|4xx->4xx|$.message
Issue-Related: 20261210T025848Z-cognito-idp-identifier-syntax-validation-runs-before-resource-lookup-on.md
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f

# Not-found refusals use the wrong error code and wrong message text

> _Note: this issue was identified against the code base at commit `8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteUserPoolClient

## Description
SHARED FAULT (10 causes). When a Cognito operation cannot resolve the resource the request names, the emulator's refusal diverges from AWS in the error it reports: it names the WRONG resource (the parent user pool instead of the child client), uses the WRONG error code, or renders the message with the wrong fixed text (an extra or missing trailing period, or a different sentence altogether). The HTTP status, the error code and the error message are all requirements, so each of these is a defect even where the status already matches.

This is distinct from the identifier-over-validation bundle: here the emulator DOES reach its lookup, and then reports the miss incorrectly.

Cause 1 of 10: DeleteUserPoolClient - refusal names the pool, not the client. AWS: Smithy DeleteUserPoolClient takes both UserPoolId and ClientId and lists ResourceNotFoundException; recorded 400 with fixed text 'User pool client ' <clientId> ' does not exist in user pool ' <userPoolId> '.' Emulator: 400 with 'User pool <userPoolId> does not exist.' - it reports the pool as absent and drops the ClientId entirely. Traces: cognito-idp-delete-user-pool-client-id-length-bounds#task#4, cognito-idp-delete-user-pool-client-id-pattern-bounds#task#4.

Cause 2 of 10: DescribeManagedLoginBrandingByClient - same substitution. Recorded 400 'User pool client <clientId> does not exist in user pool <userPoolId>.'; emulator 400 'User pool <userPoolId> does not exist.' Traces: cognito-idp-describe-branding-by-client-id-length-edges#task#5, #task#7.

Cause 3 of 10: DescribeUserPoolClient - same substitution. Recorded 400 'User pool client <clientId> does not exist in user pool <userPoolId>.'; emulator 400 'User pool <userPoolId> does not exist.' Traces: cognito-idp-describe-user-pool-client-id-length-bounds#task#4.

Cause 4 of 10: DeleteUserPoolDomain - wrong sentence. AWS recorded behavior: deleting a Domain that exists as a string but is not the domain attached to the named user pool is refused 400 with the fixed text 'The domain is not configured for this user pool.' Emulator: 400 'No such domain or user pool exists.' - it conflates "this pool has a different domain" with "nothing by that name exists". Traces: cognito-idp-delete-domain-length-edges#task#6.

Cause 5 of 10: UpdateUserPoolDomain - wrong sentence and wrong subject. Recorded 400 message 'UserPool with ID: <userPoolId>does not exist.' (note AWS emits NO space before "does" - that run-together text is the fixed text, with <userPoolId> the only variable part). Emulator: 400 'User pool domain was not found.' Traces: cognito-idp-update-domain-length-edges#task#6.

Cause 6 of 10: UpdateUserPoolDomain - domain-syntax refusal instead of not-found. AWS: Smithy DomainType @pattern ^[a-z0-9](?:[a-z0-9\-]{0,61}[a-z0-9])?$; recorded 400 __type 'ResourceNotFoundException', message 'User pool domain was not found.' when the Domain contains a character outside that set - AWS treats it as an unresolvable domain, not a malformed member. Emulator: 400 __type 'InvalidParameterException', x-amzn-errortype 'InvalidParameterException:', message 'The domain name contains an invalid character. Domain names can only contain lower-case letters, numbers, and hyphens. Please enter a different name that follows this format: ^[a-z0-9](?:[a-z0-9\-]{0,61}[a-z0-9])?$'. Traces: update-user-pool-domain-pattern-edge#task#4, #task#5.

Cause 7 of 10: DeleteTerms - spurious trailing period. Recorded 400 message 'User pool <userPoolId> does not exist' with NO terminating period; emulator appends one: 'User pool <userPoolId> does not exist.' The fixed text for this operation ends without punctuation. Traces: cognito-idp-delete-terms-user-pool-id-length-edge#task#2.

Cause 8 of 10: DescribeTerms - same spurious trailing period. Recorded 'User pool <userPoolId> does not exist'; emulator 'User pool <userPoolId> does not exist.' Traces: cognito-idp-describe-terms-user-pool-id-length-edge#task#2.

Cause 9 of 10: AdminDisableUser - validation refusal instead of UserNotFoundException. AWS: Smithy AdminDisableUser.Username -> UsernameType @pattern ^[\p{L}\p{M}\p{S}\p{N}\p{P}]+$; UserNotFoundException is modelled. Recorded 400 __type 'UserNotFoundException', message with the fixed text 'User does not exist.' (no variable part) for a Username outside that pattern. Emulator: 400 __type 'InvalidParameterException', x-amzn-errortype 'InvalidParameterException:', message "1 validation error detected: Value at 'username' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{L}\p{M}\p{S}\p{N}\p{P}]+". Traces: admin-disable-user-id-pattern-edges#task#4.

Cause 10 of 10: ListWebAuthnCredentials - wrong sentence for a bad page token. Recorded 400 message with the fixed text 'Invalid code/session provided'; emulator 400 'Invalid pagination token given.' Traces: list-passkeys-token-and-page-token-pattern-edges#task#9.

Why: a client cannot distinguish "the pool is gone" from "this client id is wrong" (causes 1-3), nor "a different domain is attached" from "nothing exists" (cause 4), so remediation logic picks the wrong repair - e.g. recreating a pool that exists. Causes 6 and 9 return a non-retryable InvalidParameterException where AWS returns a resource/user not-found code, so catch-and-continue cleanup aborts. Causes 7, 8 and 10 break assertions and log scrapers that match AWS's exact message text.

Fix: each named operation's handler and its error serializer - make the lookup-miss path raise the modelled error shape (ResourceNotFoundException / UserNotFoundException) and render the operation's own message template, keeping the fixed text byte-for-byte (including the absent trailing period in DeleteTerms/DescribeTerms and the missing space in UpdateUserPoolDomain) and substituting only request/state values.

Traces: see each cause; representative cognito-idp-delete-user-pool-client-id-length-bounds#task#4.

## Evidence
Representative (DeleteUserPoolClient, cognito-idp-delete-user-pool-client-id-length-bounds#task#4):
Expected: 400, $.message = 'User pool client 3693b0eb713f4c629a8f2b71ac does not exist in user pool edge_00000000000000000000000000000000000000000000000000.'
Actual:   400, $.message = 'User pool edge_00000000000000000000000000000000000000000000000000 does not exist.'

Other causes:
- DeleteUserPoolDomain: expected 'The domain is not configured for this user pool.'; actual 'No such domain or user pool exists.'
- UpdateUserPoolDomain: expected 'UserPool with ID: edgepool_...Z9y8x7does not exist.'; actual 'User pool domain was not found.'
- UpdateUserPoolDomain (pattern edge): expected __type 'ResourceNotFoundException' / 'User pool domain was not found.'; actual __type 'InvalidParameterException' / 'The domain name contains an invalid character. ...'
- DeleteTerms & DescribeTerms: expected 'User pool <id> does not exist'; actual 'User pool <id> does not exist.'
- AdminDisableUser: expected __type 'UserNotFoundException' / 'User does not exist.'; actual __type 'InvalidParameterException' / "1 validation error detected: Value at 'username' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{L}\p{M}\p{S}\p{N}\p{P}]+"
- ListWebAuthnCredentials: expected 'Invalid code/session provided'; actual 'Invalid pagination token given.'

Ids and pool names above are the recordings' values; only the surrounding fixed text is the requirement.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus.
2. Representative: fixture cognito-idp-delete-user-pool-client-id-length-bounds, step task#4 - DeleteUserPoolClient naming an existing-shaped UserPoolId and an unknown ClientId; observe the message names the POOL rather than the client.
3. For each other cause, drive the listed fixture#step and diff $.__type, $headers.x-amzn-errortype and $.message against the recorded response character-for-character (the trailing-period and missing-space causes differ only in fixed punctuation).
4. Re-replay all 10 bindings after the fix.
