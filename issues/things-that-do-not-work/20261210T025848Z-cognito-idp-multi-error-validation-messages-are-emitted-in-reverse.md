Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-list-user-pool-replicas-next-token-bounds
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-list-user-pool-replicas-next-token-bounds cognito-idp-update-device-status-access-token-and-device-key-pattern-edges user-import-job-name-minimum-length cognito-idp-forgot-password-client-id-and-secret-hash-pattern-edges
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|ListUserPoolReplicas|4xx->4xx|$.message
Issue-Key: cognito-idp|UpdateDeviceStatus|4xx->4xx|$.message
Issue-Key: cognito-idp|CreateUserImportJob|4xx->4xx|$.message
Issue-Related: 20261210T025848Z-cognito-idp-identifier-syntax-validation-runs-before-resource-lookup-on.md
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f

# Multi-error validation messages are emitted in reverse order with a wrong pattern

> _Note: this issue was identified against the code base at commit `8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListUserPoolReplicas

## Description
SHARED FAULT (4 causes). The emulator's request-validation serializer renders InvalidParameterException messages whose individual clauses are correct but whose ORDER is wrong, and in one case quotes a regular expression that is not the modelled pattern. The error message is a requirement, so a correctly-counted message with the clauses transposed is still a divergence.

AWS's message template for a validation refusal is: "<N> validation error(s) detected: " followed by the per-violation clauses joined by "; ". For a single member violating both a @length minimum and a @pattern, AWS emits the LENGTH clause first and the PATTERN clause second. Where two different members are in violation, AWS orders the clauses by the member's position in the modelled input shape. The emulator emits them in the opposite order in both situations. The variable parts of each clause are the offending value (omitted when the member is @sensitive), the member path, and the limit or pattern from the model; everything else is fixed text.

An existing open issue, 20261130T072656Z-cognito-idp-validation-refusals-omit-the-quoted-empty.md, covers this clause ordering for a set of other members (CreateUserPool schema name, DeleteGroup groupName, DescribeUserImportJob jobId, ListDevices paginationToken, UpdateUserPool poolName, VerifyUserAttribute code, ListUserImportJobs paginationToken). It does NOT carry the replay keys below, so those causes are filed here.

Cause 1 of 4: ListUserPoolReplicas.NextToken. AWS: Smithy ListUserPoolReplicas.NextToken -> PaginationKeyType @length min 1 @pattern ^[\S]+$. Recorded 400 message "2 validation errors detected: Value '' at 'nextToken' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\S]+". Emulator: the same two clauses with the pattern clause FIRST. Traces: cognito-idp-list-user-pool-replicas-next-token-bounds#task#2.

Cause 2 of 4: UpdateDeviceStatus - cross-member clause ordering. AWS: Smithy UpdateDeviceStatus input orders AccessToken (-> TokenModelType @pattern ^[A-Za-z0-9-_=.]+$, @sensitive so no value is quoted) and DeviceKey (@pattern ^[\w-]+_[0-9a-f-]+$). Recorded 400 message puts the DEVICEKEY clause first and the ACCESSTOKEN clause second: "2 validation errors detected: Value '<deviceKey>' at 'deviceKey' failed to satisfy constraint: Member must satisfy regular expression pattern: [\w-]+_[0-9a-f-]+; Value at 'accessToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9-_=.]+". Emulator transposes the two clauses. Traces: cognito-idp-update-device-status-access-token-and-device-key-pattern-edges#task#8.

Cause 3 of 4: CreateUserImportJob.JobName. AWS: Smithy UserImportJobNameType @length 1..128 @pattern ^[\w\s+=,.@-]+$. Recorded 400 message emits the length clause then the pattern clause for an empty JobName; emulator emits pattern then length. Traces: user-import-job-name-minimum-length#task#4.

Cause 4 of 4: ForgotPassword.ClientId quotes the wrong regular expression. AWS recorded 400 message: "1 validation error detected: Value '<clientId>' at 'clientId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\w+-]+" - the pattern text AWS reports for ForgotPassword's clientId is [\w+-]+ (hyphen included). Emulator reports [\w+]+. This is not a transposition but the same serializer rendering the wrong pattern literal, which also makes the emulator refuse a ClientId containing '-' that AWS accepts into its handler. Traces: cognito-idp-forgot-password-client-id-and-secret-hash-pattern-edges#task#5, #task#8.

Why: validation messages are the only machine-readable description of what the caller got wrong; test suites, CLI wrappers and user-facing forms parse or assert on them, and a transposed message fails an exact-match assertion that passes against AWS. Cause 4 is worse than cosmetic: a client with a hyphenated app-client id is refused at the validation layer by the emulator and admitted by AWS, so the two disagree about whether the request is even well-formed.

Fix: the shared Cognito request-validation error serializer - order the clauses deterministically (length before pattern for one member, modelled member order across members) and source each clause's quoted pattern from the operation's own modelled constraint rather than a shared literal.

Traces: see each cause; representative cognito-idp-list-user-pool-replicas-next-token-bounds#task#2.

## Evidence
Representative (ListUserPoolReplicas, cognito-idp-list-user-pool-replicas-next-token-bounds#task#2):
Expected $.message: "2 validation errors detected: Value '' at 'nextToken' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\S]+"
Actual   $.message: "2 validation errors detected: Value '' at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\S]+; Value '' at 'nextToken' failed to satisfy constraint: Member must have length greater than or equal to 1"

UpdateDeviceStatus expected deviceKey clause then accessToken clause; actual accessToken clause then deviceKey clause.
CreateUserImportJob (jobName '') expected length clause then pattern clause [\w\s+=,.@-]+; actual reversed.
ForgotPassword expected "...at 'clientId' ... regular expression pattern: [\w+-]+"; actual "... pattern: [\w+]+".

Status is 400 and the clause count is correct in every case; only the clause ORDER (causes 1-3) and the quoted pattern literal (cause 4) diverge. The quoted values are the recordings'; the requirement is the ordering rule and the per-operation pattern.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus.
2. Representative: fixture cognito-idp-list-user-pool-replicas-next-token-bounds, step task#2 - ListUserPoolReplicas with NextToken = ""; diff $.message against the recording clause by clause.
3. cognito-idp-update-device-status-access-token-and-device-key-pattern-edges#task#8 - UpdateDeviceStatus with both an out-of-pattern AccessToken and an out-of-pattern DeviceKey; check which clause comes first.
4. user-import-job-name-minimum-length#task#4 - CreateUserImportJob with JobName = "".
5. cognito-idp-forgot-password-client-id-and-secret-hash-pattern-edges#task#5 - ForgotPassword with a ClientId containing '.'; check the quoted pattern is [\w+-]+, and that a ClientId containing '-' is not refused at validation.
6. Re-replay all 4 bindings after the fix.
