Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.admin-list-devices-empty-pagination-token-rejected cognito-idp.create-resource-server-scope-name-length-bound-rejected cognito-idp.create-user-pool-name-length-bounds-rejected cognito-idp.list-resource-servers-empty-next-token-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.admin-list-devices-empty-pagination-token-rejected|run#12|AssertionError|assert got == want, f"an empty PaginationToken was refused with {got!r}, expected {want!r}"
Issue-Key: cognito-idp.create-resource-server-scope-name-length-bound-rejected|run#20|AssertionError|assert got == want, f"an empty scope name gave {got!r}"
Issue-Key: cognito-idp.create-user-pool-name-length-bounds-rejected|run#14|AssertionError|assert message == expected, f"an empty PoolName gave message {message!r}"
Issue-Key: cognito-idp.list-resource-servers-empty-next-token-rejected|run#14|AssertionError|assert got == ("InvalidParameterException", _EMPTY_TOKEN_MESSAGE), (
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 69aed3ab6a4ab33abaa9c038c553cfba26d1a0e2

# cognito-idp multi-violation InvalidParameterException clauses are ordered length-before-pattern where AWS orders pattern-before-length (4 causes)

> _Note: this issue was identified against the code base at commit `69aed3ab6a4ab33abaa9c038c553cfba26d1a0e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUserPool

## Description
This bundle carries 4 CAUSES. All four share one root cause in the cognito-idp request-validation message formatter, but each is a distinct operation/member and each must be closed before this issue is submitted.

SHARED RULE. A cognito-idp constraint refusal is HTTP 400 with __type InvalidParameterException and the message template
  "<N> validation error(s) detected: " + the per-violation clauses joined by "; "
where each clause is "Value '<value>' at '<memberPath>' failed to satisfy constraint: <constraint sentence>". Fixed text: "N validation error detected: "/"N validation errors detected: ", "Value ", " at '", "' failed to satisfy constraint: ", "Member must have length greater than or equal to ", "Member must have length less than or equal to ", "Member must satisfy regular expression pattern: ". Variable parts, taken from the request and the model: the quoted value, the member path, the numeric bound, the pattern source. When ONE member violates both its @length minimum and its @pattern, the ORDER of the two clauses is part of the message and therefore a requirement; on the four operations below the recorded AWS behavior emits the PATTERN clause first and the LENGTH clause second.

EMULATOR (all four causes). The formatter emits a fixed length-before-pattern order for every member, so on these four operations the two clauses come out transposed. Status 400, __type, the clause count and each clause's own text are all correct; only the order of the two clauses differs. Note the emulator is NOT uniformly wrong about order: the ordering rule it applies is a single global one rather than the per-operation order AWS actually serves, which is why open issue 20261130T072656Z-cognito-idp-validation-refusals-omit-the-quoted-empty.md records length-before-pattern as correct for ListDevices.paginationToken and UpdateUserPool.poolName while pattern-before-length is correct for AddUserPoolClientSecret.clientId, and why the four causes here are net-new rather than covered by it. Open issue 20261210T025848Z-cognito-idp-multi-error-validation-messages-are-emitted-in-reverse.md describes the same formatter but states the rule as "length clause first, pattern clause second" and carries only ListUserPoolReplicas/UpdateDeviceStatus/CreateUserImportJob/ForgotPassword; it covers neither these operations nor this direction, so fixing it by globally ordering length-first would leave all four causes below failing (and a global flip would break that issue's causes). The fix must make the order per-operation/per-member faithful, not pick one global order.

WHY. A validation message is the only machine-readable account of what a caller got wrong; SDK wrappers, CLI tooling, user-facing forms and test suites regex or exact-match the "<N> validation errors detected: ..." string. A message whose clauses are transposed fails an assertion that passes against AWS, and a client that reads only the first clause is told the value is too short when AWS tells it the value has an illegal character (or vice versa).

FIX. The shared cognito-idp request-validation error serializer (the component that renders InvalidParameterException for Smithy @length/@pattern violations before the operation handler runs): derive the clause order from the operation's own validation order instead of a single hard-coded length-then-pattern sweep over the violated constraints.

Cause 1 of 4: AdminListDevices.PaginationToken = "".
AWS: Smithy AdminListDevices.PaginationToken -> SearchPaginationTokenType @length min 1, @pattern ^[\S]+$; error InvalidParameterException (HTTP 400). Message: "2 validation errors detected: Value '' at 'paginationToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\S]+; Value '' at 'paginationToken' failed to satisfy constraint: Member must have length greater than or equal to 1" — pattern clause first.
Emulator: the same two clauses with the LENGTH clause first and the pattern clause second.
Traces: cognito-idp.admin-list-devices-empty-pagination-token-rejected.

Cause 2 of 4: CreateResourceServer, Scopes[0].ScopeName = "".
AWS: Smithy CreateResourceServer.Scopes -> ResourceServerScopeType.ScopeName -> ResourceServerScopeNameType @length min 1 max 256, @pattern ^[\x21\x23-\x2E\x30-\x5B\x5D-\x7E]+$. Message: "2 validation errors detected: Value '' at 'scopes.1.member.scopeName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\x21\x23-\x2E\x30-\x5B\x5D-\x7E]+; Value '' at 'scopes.1.member.scopeName' failed to satisfy constraint: Member must have length greater than or equal to 1" — pattern clause first. (The single-violation neighbours in the same check are correct: a 257-character ScopeName gives "1 validation error detected: ... Member must have length less than or equal to 256", and the refused creates leave no resource server behind.)
Emulator: length clause first, pattern clause second.
Traces: cognito-idp.create-resource-server-scope-name-length-bound-rejected.

Cause 3 of 4: CreateUserPool.PoolName = "".
AWS: Smithy CreateUserPool.PoolName -> UserPoolNameType @length min 1 max 128, @pattern ^[\w\s+=,.@-]+$. Message: "2 validation errors detected: Value '' at 'poolName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\w\s+=,.@-]+; Value '' at 'poolName' failed to satisfy constraint: Member must have length greater than or equal to 1" — pattern clause first. (The over-length case in the same check is correct: a 129-character PoolName gives "1 validation error detected: Value '<poolName>' at 'poolName' failed to satisfy constraint: Member must have length less than or equal to 128".)
Emulator: length clause first, pattern clause second.
Traces: cognito-idp.create-user-pool-name-length-bounds-rejected.

Cause 4 of 4: ListResourceServers.NextToken = "".
AWS: Smithy ListResourceServers.NextToken -> PaginationKeyType @length min 1, @pattern ^[\S]+$. Message: "2 validation errors detected: Value '' at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\S]+; Value '' at 'nextToken' failed to satisfy constraint: Member must have length greater than or equal to 1" — pattern clause first.
Emulator: length clause first, pattern clause second.
Traces: cognito-idp.list-resource-servers-empty-next-token-rejected.

Traces (all causes): cognito-idp.admin-list-devices-empty-pagination-token-rejected, cognito-idp.create-resource-server-scope-name-length-bound-rejected, cognito-idp.create-user-pool-name-length-bounds-rejected, cognito-idp.list-resource-servers-empty-next-token-rejected.

## Evidence
Behavioral suite replay against the emulator built from this checkout. Every one of the four is a message mismatch at the correct HTTP 400 / InvalidParameterException with the correct clause count; only the clause ORDER differs. Only the clause order is the requirement here — the quoted values below are the empty string the check sends and the member paths/patterns come from the model.

Cause 1 — cognito-idp.admin-list-devices-empty-pagination-token-rejected (AdminListDevices, PaginationToken=""):
  expected ("InvalidParameterException", "2 validation errors detected: Value '' at 'paginationToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\S]+; Value '' at 'paginationToken' failed to satisfy constraint: Member must have length greater than or equal to 1")
  actual   ("InvalidParameterException", "2 validation errors detected: Value '' at 'paginationToken' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'paginationToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\S]+")

Cause 2 — cognito-idp.create-resource-server-scope-name-length-bound-rejected (CreateResourceServer, Scopes[0].ScopeName=""):
  expected "2 validation errors detected: Value '' at 'scopes.1.member.scopeName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\x21\x23-\x2E\x30-\x5B\x5D-\x7E]+; Value '' at 'scopes.1.member.scopeName' failed to satisfy constraint: Member must have length greater than or equal to 1"
  actual   "2 validation errors detected: Value '' at 'scopes.1.member.scopeName' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'scopes.1.member.scopeName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\x21\x23-\x2E\x30-\x5B\x5D-\x7E]+"

Cause 3 — cognito-idp.create-user-pool-name-length-bounds-rejected (CreateUserPool, PoolName=""):
  expected "2 validation errors detected: Value '' at 'poolName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\w\s+=,.@-]+; Value '' at 'poolName' failed to satisfy constraint: Member must have length greater than or equal to 1"
  actual   "2 validation errors detected: Value '' at 'poolName' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'poolName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\w\s+=,.@-]+"

Cause 4 — cognito-idp.list-resource-servers-empty-next-token-rejected (ListResourceServers, NextToken=""):
  expected "2 validation errors detected: Value '' at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\S]+; Value '' at 'nextToken' failed to satisfy constraint: Member must have length greater than or equal to 1"
  actual   "2 validation errors detected: Value '' at 'nextToken' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\S]+"

In all four the preceding positive assertions of the same check pass (the pool/resource servers are created, pages are returned, single-violation over-length messages match), which localises the defect to the multi-violation clause ORDER and nothing else.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Build a cognito-idp client with botocore parameter_validation disabled, so the empty string reaches the service.
3. Cause 3: CreateUserPool(PoolName="", UserPoolTier="LITE"). Observe 400 InvalidParameterException and diff $.message clause by clause against "2 validation errors detected: Value '' at 'poolName' ... regular expression pattern: [\w\s+=,.@-]+; Value '' at 'poolName' ... length greater than or equal to 1" — the emulator returns the two clauses transposed.
4. Cause 1: create a pool with DeviceConfiguration, AdminCreateUser a user, then AdminListDevices(UserPoolId, Username, Limit=5, PaginationToken="") and diff $.message; expect the pattern clause for 'paginationToken' first.
5. Cause 2: CreateResourceServer(UserPoolId, Identifier=<id>, Name="bound undershot", Scopes=[{ScopeName:"", ScopeDescription:"an empty scope name"}]) and diff $.message; expect the pattern clause for 'scopes.1.member.scopeName' first.
6. Cause 4: create two resource servers in a pool, then ListResourceServers(UserPoolId, MaxResults=1, NextToken="") and diff $.message; expect the pattern clause for 'nextToken' first.
7. Re-replay all four checks listed in trace_ids after the fix, and also re-replay the causes of 20261210T025848Z-cognito-idp-multi-error-validation-messages-are-emitted-in-reverse.md and 20261130T072656Z-cognito-idp-validation-refusals-omit-the-quoted-empty.md to confirm the order is per-operation faithful rather than globally flipped.
