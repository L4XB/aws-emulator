Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-email-alias-pool-refuses-email-format-usernames
Issue-Step: task#5
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-email-alias-pool-refuses-email-format-usernames
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|SignUp|4xx->4xx|$.message
Issue-Commit: 0f1fc9bc883beb03e0a7ebb57f30326f88db895b

# cognito-idp: SignUp validation refusal emits the length clause after the pattern clause, reversing AWS's constraint order

> _Note: this issue was identified against the code base at commit `0f1fc9bc883beb03e0a7ebb57f30326f88db895b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SignUp

## Description
1 net-new root cause in the cognito-idp service, grounded in a wire divergence cluster the replay report marks neither ALREADY FILED nor OWNED. Smithy citations are from services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/smithy-model/com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice.json.

=== Cause 1 of 1: SignUp's multi-constraint validation message lists the two failing clauses for 'username' in the wrong order. ===
AWS: Smithy SignUp input carries Username as @required UsernameType with @length min 1 max 128 and @pattern ^[\p{L}\p{M}\p{S}\p{N}\p{P}]+$ (the shape is @sensitive, which is why the offending value is NOT quoted in the message), and models InvalidParameterException (errorKind client, httpError 400). A SignUp whose Username violates BOTH the length bound and the pattern is refused with HTTP 400, __type 'InvalidParameterException', and a message built from the standard AWS constraint-violation template: the fixed prefix '<n> validation errors detected: ', then one clause per violated constraint joined by '; ', each clause reading "Value at '<memberName>' failed to satisfy constraint: <constraint text>". AWS emits the clauses in the order length-bound first, then pattern — recorded here as "2 validation errors detected: Value at 'username' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'username' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{L}\p{M}\p{S}\p{N}\p{P}]+". The fixed text is the prefix, the per-clause wording and the clause order; the variable parts are the violation count, the member path ('username') and the constraint's own bound/pattern text, all taken from the request and the shape.
Emulator: answers the right status (400) and the right __type ('InvalidParameterException'), but serializes the clauses pattern-first: "2 validation errors detected: Value at 'username' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{L}\p{M}\p{S}\p{N}\p{P}]+; Value at 'username' failed to satisfy constraint: Member must have length greater than or equal to 1". Hypothesis: the validator walks the shape's constraint traits in declaration/registration order rather than AWS's fixed emission order (length before pattern).
Why: the message text is the only machine-readable description of WHICH constraints failed, since all of them share one error code; a client (or a test, or a log-based alert) that parses the first clause, or asserts the full message, to tell the user which rule to fix reports the wrong rule for an identical request.
Fix: the shared input-validation message builder that composes the 'N validation errors detected' message for cognito-idp (clause ordering: length constraints before pattern constraints), as reached from SignUp's input validation. The open issues 'cognito-idp validation refusals omit the quoted empty-string value from the member clause' (20261130T072656Z-cognito-idp-validation-refusals-omit-the-quoted-empty.md) and 'cognito-idp validation constants diverge: wrong username grammar refuses valid callers, wrong patterns and enum sets quoted' (20261130T072656Z-cognito-idp-validation-constants-diverge-wrong-username-grammar.md) own the quoted-value and wrong-constant faults on other operations and carry neither this operation nor this replay key, so neither covers this cause: here the value is correctly unquoted (Username is @sensitive) and the constraint texts are correct — only their order is wrong.
Traces: cognito-idp-email-alias-pool-refuses-email-format-usernames#task#5.

## Evidence
SignUp, cognito-idp-email-alias-pool-refuses-email-format-usernames#task#5, 400->400 (status and __type agree; only $.message diverges). Divergence key service=cognito-idp|SignUp|status=400->400|keys=$.message.
Expected: "2 validation errors detected: Value at 'username' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'username' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{L}\p{M}\p{S}\p{N}\p{P}]+"
Actual:   "2 validation errors detected: Value at 'username' failed to satisfy constraint: Member must satisfy regular expression pattern: [\p{L}\p{M}\p{S}\p{N}\p{P}]+; Value at 'username' failed to satisfy constraint: Member must have length greater than or equal to 1"
Fixed text: the prefix '2 validation errors detected: ', the clause wording "Value at '<member>' failed to satisfy constraint: Member must have length greater than or equal to <min>" / "... Member must satisfy regular expression pattern: <pattern>", the '; ' join and the length-before-pattern order. Variable parts: the violation count, the member path 'username' and the bound/pattern text, all derived from the request and the Smithy shape.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture cognito-idp-email-alias-pool-refuses-email-format-usernames step task#5 — SignUp with a Username that violates both the @length min 1 bound and the @pattern ^[\p{L}\p{M}\p{S}\p{N}\p{P}]+$.
3. Observe HTTP 400 with __type 'InvalidParameterException' (both correct) and compare $.message against the recorded message clause by clause: the emulator emits the pattern clause first and the length clause second; AWS emits length first.
