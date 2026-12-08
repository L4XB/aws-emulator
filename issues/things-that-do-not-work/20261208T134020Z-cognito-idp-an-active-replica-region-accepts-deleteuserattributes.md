Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.delete-user-attributes-in-replica-region-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.delete-user-attributes-in-replica-region-rejected|_refusal#33|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Commit: b7832fce450f77d5dfccf53054e249ec3feea9ec

# cognito-idp: an ACTIVE replica Region accepts DeleteUserAttributes instead of refusing it with OperationNotEnabledException

> _Note: this issue was identified against the code base at commit `b7832fce450f77d5dfccf53054e249ec3feea9ec`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteUserAttributes

## Description
One net-new root cause in the cognito-idp emulator, grounded in a failing behavioral check that the replay report marks neither ALREADY FILED nor OWNED.

=== Cause 1 of 1: a Region that holds only a replica of a multi-Region user pool accepts DeleteUserAttributes (and mutates attribute state) where AWS refuses the call (1 check) ===

AWS: Smithy — DeleteUserAttributes{AccessToken (required, TokenModelType, @pattern ^[A-Za-z0-9-_=.]+$, sensitive), UserAttributeNames (required, AttributeNameListType)} -> empty output; modeled errors ForbiddenException(403), InternalErrorException(500), InvalidParameterException(400), NotAuthorizedException(403), OperationNotEnabledException(400), PasswordResetRequiredException(400), ResourceNotFoundException(404), TooManyRequestsException(429), UserNotConfirmedException(400), UserNotFoundException(404). Smithy documents OperationNotEnabledException as "This exception is thrown when an operation is not available in the current region or for the current user pool configuration. This can occur when attempting to perform operations that are not supported in secondary replica regions." Recorded behavior: with a PLUS-tier pool encrypted by a multi-Region CMK and a replica in a second Region driven to Status=ACTIVE, that replica Region SERVES reads of a primary-issued access token — GetUser answers 200 with the replicated user and its attributes, and does not serve an attribute the primary already deleted — but REFUSES the attribute write: DeleteUserAttributes(AccessToken, UserAttributeNames) answers HTTP 400 with error code `OperationNotEnabledException` and the message `This operation is not enabled in this region for this User Pool`. That message is entirely fixed text for this error class; it carries no request- or state-derived parts. Nothing is mutated by the refusal: the primary still reports the attribute (family_name), the replica Region's GetUser still serves it, and the identical DeleteUserAttributes call issued to the PRIMARY Region succeeds and removes it.

Emulator: the replica Region accepts the write. DeleteUserAttributes against the replica-Region endpoint answers HTTP 200 with an empty body ({'ResponseMetadata': {..., 'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', ..., 'content-length': '2', ...}}}) instead of 400 OperationNotEnabledException. The request id, date and port in that response are per-run values and are not part of the requirement. No region-role gate is applied to this write on a replicated pool, so the attribute is deleted from a Region that is only a secondary replica.

Why: a client exercising a multi-Region user pool sees an attribute write silently succeed in a Region where AWS refuses it. Attribute state diverges between the primary and the replica, the client's handling of OperationNotEnabledException is never exercised, and failover/DR code that relies on a replica Region being read-only for user writes is validated against behavior AWS does not have.

Fix: region-role enforcement in the cognito-idp crate's user-pool replica state plus the DeleteUserAttributes handler — a request served by a Region that holds only a replica of the pool must be refused with OperationNotEnabledException (HTTP 400) carrying that fixed message and must mutate no state, while reads (GetUser) continue to be served; the same guard belongs on every other write operation whose Smithy error list includes OperationNotEnabledException. Related OPEN issue 20261207T211628Z-cognito-idp-4-net-new-causes-the-hosted.md describes the same missing region-role gate for ChangePassword and AdminUpdateDeviceStatus but carries only the check key cognito-idp.replica-region-refuses-password-and-device-writes-the-primary-accepts, not this one; OPEN issue 20261128T150754Z-cognito-idp-webauthn-refusals-and-five-residual-divergences.md does not carry it either. Neither covers this check.

Traces (check ids): cognito-idp.delete-user-attributes-in-replica-region-rejected.

## Evidence
Cause 1 (1 check) — cognito-idp.delete-user-attributes-in-replica-region-rejected:
```
File "check_cognito_idp_delete_user_attributes_in_replica_region_rejected.py", line 181, in run
  got = _refusal(lambda: idp_other.delete_user_attributes(AccessToken=access_token,
File "check_cognito_idp_delete_user_attributes_in_replica_region_rejected.py", line 29, in _refusal
  raise AssertionError(f"the call was expected to be refused but returned {result!r}")
AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'RequestId': '<per-run>', 'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'x-amzn-requestid': '<per-run>', 'content-length': '2', 'date': '<per-run>'}, 'RetryAttempts': 0}}
```
Expected: DeleteUserAttributes(AccessToken=<primary-issued token>, UserAttributeNames=['family_name']) issued to the endpoint of the Region holding the ACTIVE replica -> HTTP 400, error code `OperationNotEnabledException`, message `This operation is not enabled in this region for this User Pool` (the whole message is fixed text for this error class — no request or state values are substituted into it), with no state change: AdminGetUser in the primary still reports family_name, and GetUser in the replica Region still serves it. The same call issued to the PRIMARY Region succeeds and removes family_name. The replica Region continues to serve the read path (GetUser with the primary-issued access token answers 200 and omits the attribute the primary deleted earlier).
Actual: the replica Region answers HTTP 200 with an empty body and applies the delete — the modeled OperationNotEnabledException is never produced. (The RequestId and date shown are per-run values and are not the divergence.)

## Steps to Reproduce
1. CreateKey(MultiRegion=true) in the primary Region with a key policy allowing cognito-idp.amazonaws.com the usual encryption actions, then ReplicateKey(ReplicaRegion=<other>) and wait until DescribeKey in <other> reports KeyState=Enabled.
2. CreateUserPool(UserPoolTier='PLUS', KeyConfiguration={KeyType:'CUSTOMER_MANAGED_KEY', KmsKeyArn:<that key>}); CreateUserPoolClient(ExplicitAuthFlows=[ALLOW_ADMIN_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH]).
3. AdminCreateUser(MessageAction='SUPPRESS', UserAttributes=[given_name, family_name]); AdminSetUserPassword(Permanent=true); AdminInitiateAuth(ADMIN_USER_PASSWORD_AUTH) to obtain an AccessToken.
4. In the primary Region: DeleteUserAttributes(AccessToken, UserAttributeNames=['given_name']) — expect success, and AdminGetUser shows given_name gone and family_name present.
5. CreateUserPoolReplica(UserPoolId, RegionName=<other>); poll ListUserPoolReplicas until the replica leaves CREATING (it settles INACTIVE), then UpdateUserPoolReplica(Status='ACTIVE') and poll until ACTIVE.
6. Against the <other> Region endpoint: GetUser(AccessToken) — expect HTTP 200 serving the replicated user with family_name and without given_name — then DeleteUserAttributes(AccessToken, UserAttributeNames=['family_name']).
   Expected: HTTP 400 OperationNotEnabledException `This operation is not enabled in this region for this User Pool`, with family_name still present in both the primary (AdminGetUser) and the replica (GetUser).
   Actual: the replica Region answers HTTP 200 with an empty body and deletes the attribute.
7. In the primary Region: DeleteUserAttributes(AccessToken, UserAttributeNames=['family_name']) — expect success and family_name gone.
