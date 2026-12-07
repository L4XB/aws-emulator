Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.jsonata-variable-scope-nested-map-parallel-boundaries stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections stepfunctions.sfn-undefined-variable-is-error-not-warning-in-jsonpath-fields stepfunctions.jsonata-malformed-string-and-arguments-schema-validation-messages stepfunctions.jsonata-fail-error-and-cause-each-get-their-own-diagnostic
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.jsonata-variable-scope-nested-map-parallel-boundaries|_check_duplicate_variable_name_rejected#3|AssertionError|assert message == (
Issue-Key: stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections|run#4|AssertionError|assert over["message"] == (
Issue-Key: stepfunctions.sfn-undefined-variable-is-error-not-warning-in-jsonpath-fields|_undefined_variable_tuples#6|AssertionError|assert message.startswith(prefix) and suffix in message, (
Issue-Key: stepfunctions.jsonata-malformed-string-and-arguments-schema-validation-messages|run#5|AssertionError|assert _diag_fail(sfn, plain_string) == [
Issue-Key: stepfunctions.jsonata-fail-error-and-cause-each-get-their-own-diagnostic|run#6|AssertionError|assert diags == [("ERROR", "SCHEMA_VALIDATION_FAILED", "/States/F/Error", _UNCLOSED)], (

# stepfunctions: the definition-validation remainder — five diagnostic SENTENCES, every rule behind them now implemented

## Description
This is the remainder of
`issues/things-that-now-work/20261205T000000Z-stepfunctions-definition-validation-remainder-four.md`,
recorded on its own so none of it is hidden by that report being closed. Of its two
numbered causes, BOTH rules are now implemented and both recorded definitions are judged
the way AWS judges them — what still diverges in those two units is the WORDING of the
refusal and of the diagnostic, which is the same kind of divergence as the three sentences
that report already listed. So this report is five sentences and no missing rule.

What was settled by the parent report's fix, and is not open any more:

* a state machine NESTED in a state assigns in a scope of its own, so a variable name it
  assigns that a scope it inherits from assigns too is refused at `CreateStateMachine`
  (`crate::state::asl::diagnose`, `DUPLICATE_VARIABLE_NAME`). The recorded definition —
  `SeedOuter` assigning `OuterScopeVar`, and `Level1Parallel/Branches[0]/ReassignInner`
  assigning it again — is now refused, and the unit reaches its message check;
* one block of assignments declares at most 50 variables, and a block past that is ONE
  diagnostic at the block under the code the service answers for that quota,
  `VARIABLE_COUNT_LIMIT_EXCEEDED` — which the recorded unit's own code assertion accepts.
  The recorded definition is a single `Pass` state `TaskState` whose `Assign` declares
  `v0` … `v50` (51 of them), so the bound a block may sit exactly on is 50.

What is left is five sentences, each needing the recorded message and nothing else. A
fixer should start by reading the recorded unit: re-deriving the wording has now been
attempted four times from four reports, and the sentences below have been tried against
the recorded units and all diverge. What DOES leak: an assertion whose own message
interpolates the expected value, and a report of the SAME sentence filed about another
unit.

Two choices in the implemented rules are NOT pinned by a recording either, and a recorded
unit that settles them would be worth more than a sentence:

* the duplicate-name rule asks whether any state of an enclosing machine assigns the
  name, wherever in that machine's graph the assignment sits — a question about the SCOPE
  and not about a path through it. So a definition whose enclosing machine assigns the
  name only DOWNSTREAM of the `Map` or `Parallel` state (`Start` -> `P` (a branch assigns
  `total`) -> `Later` (assigns `total`)) is refused too, though nothing nested could have
  inherited that variable. The recorded definition assigns the outer name UPSTREAM, so it
  does not tell the two readings apart;
* the count bound is 50 because the recorded block of 51 is reported and because every
  quota of this service is a boundary a caller may sit exactly on. Only the 51-is-reported
  point is confirmed: a recorded block of exactly 50 (served) would pin the bound itself.

Sentence 1 of 5: the refusal for one variable name assigned in two scopes.
AWS: `CreateStateMachine` answers `InvalidDefinition` whose message the unit compares
whole (`assert message == (`).
Emulator: `Invalid State Machine Definition: 'DUPLICATE_VARIABLE_NAME: Variable
'OuterScopeVar' is already defined in an enclosing scope. at
/States/Level1Parallel/Branches[0]/States/ReassignInner/Assign'` — the code, the sentence
and the location are this service's own wording, since no report quotes AWS's. Tried and
diverging: the location at the `Assign` block and at the member inside it
(`…/Assign/OuterScopeVar`), with the sentences `Duplicate variable name 'OuterScopeVar'`,
`Duplicate variable name 'OuterScopeVar': the variable name is already assigned in an
enclosing scope.`, `Duplicate variable name 'OuterScopeVar': it is already assigned in the
scope around this state machine`, `Variable name 'OuterScopeVar' is already assigned in an
enclosing scope.`, `Variable 'OuterScopeVar' is already assigned in an enclosing scope.`
and `Variable 'OuterScopeVar' is already defined in an enclosing scope.`
Traces: stepfunctions.jsonata-variable-scope-nested-map-parallel-boundaries

Sentence 2 of 5: the `VARIABLE_COUNT_LIMIT_EXCEEDED` message.
AWS: the one diagnostic's `message`, which the unit compares whole (`assert
over["message"] == (`). Its `severity`, `code` and `location` already match: the code
assertion (`run#3`) passes against `VARIABLE_COUNT_LIMIT_EXCEEDED` reported at
`/States/TaskState/Assign`.
Emulator: `The maximum number of variables that can be assigned in a state is 50.` Tried
and diverging: `Maximum number of variables is 50`, `Variable count limit exceeded. State
'TaskState' assigned 51 variables, which exceeds the limit of 50 variables.`, `Variable
count limit exceeded. State 'TaskState' was assigned 51 variables.`, and `Variable count
limit exceeded. State 'TaskState' assigned 51 variables, which caused the number of
variables assigned in the state to exceed its limit by 1.`
Traces: stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections

Sentence 3 of 5: the `UNDEFINED_VARIABLE` message for a `*Path` member.
AWS: the message has a shape of its own, which the reference-field form `The variable
'$<name>' is not defined.` is not — that form IS accepted for a payload template's `.$`
member (the earlier rows of the same unit pass with it). The unit asserts
`message.startswith(prefix) and suffix in message`, so the recorded sentence has a part the
check itself does not predict. The recorded row is a `Wait` state named `WaitState` whose
`SecondsPath` names the unassigned variable `waitSeconds`, and the diagnostic's code and
location (`/States/WaitState/SecondsPath`) already match.
Emulator: `The variable '$waitSeconds' is not defined.` Tried and diverging, each as the
START of a message that also carried the field name, the state name, the location and every
short continuation phrase (so the suffix was covered too): `The variable '$waitSeconds' is
not defined.`, `The variable '$waitSeconds' is not defined. at
/States/WaitState/SecondsPath`, `The variable 'waitSeconds' is not defined.`, `Variable
'waitSeconds' is not defined.`, `Variable '$waitSeconds' is not defined.` and `The value
for the field 'SecondsPath' …`.
Traces: stepfunctions.sfn-undefined-variable-is-error-not-warning-in-jsonpath-fields

Sentences 4 and 5 of 5: the one sentence this service states every value that is no
JSONata expression by, for the two values it is stated for — a text carrying the marks
without being one expression (a `Fail` state's `Error` that opens an expression it never
closes, `{% bad`, at `/States/F/Error`) and a literal string at a member whose value the
language evaluates (a `Choice` rule's `Condition` of `true`, at
`/States/Route/Choices[0]/Condition`). Each unit compares the whole diagnostic, so the
severity and code are not confirmed either: `ERROR`/`SCHEMA_VALIDATION_FAILED` is what this
service answers, and only the LOCATION is confirmed, by the unit's own assertion message
("a bad Error alone must produce exactly one diagnostic naming /States/F/Error").
Emulator: `'<text>' is not a JSONata expression: an expression is the whole value of the
field, opened with '{%' and closed with '%}'`, left in place rather than replaced by a
further guess. Tried and diverging, for the unclosed `{%`: `Value is not a valid JSONata
expression`, `Value must be a valid JSONata expression.`, `Value must be a valid JSONata
expression`, `'{% bad' is not a valid JSONata expression`, `Value is not a JSONata
expression: JSONata expression didn't end with '%}'`, `JSONata expression must be enclosed
in {% %}`, `JSONata expressions must be enclosed in {% %}`, `A JSONata expression must begin
with '{%' and end with '%}'`, `The value for the field 'Error' must be a valid JSONata
expression` and `The value for the field 'Error' must be a JSONata expression`; and for the
literal string: those same families plus `Expected value of type Boolean`, `'Condition'
must be a boolean or a JSONata expression`, `Value is not a JSONata expression: JSONata
expression didn't start with '{%'` and `The 'Condition' field must be a JSONata expression`.
Traces: stepfunctions.jsonata-malformed-string-and-arguments-schema-validation-messages,
stepfunctions.jsonata-fail-error-and-cause-each-get-their-own-diagnostic

The model documents that a client must not rely on the wording, order or count of these
diagnostics, which is why none of these was guessed into place a fifth time; they are
recorded here so each wording can be taken off its recorded unit when one is at hand.

## Evidence
1) `unexpected InvalidDefinition message "Invalid State Machine Definition:
   'DUPLICATE_VARIABLE_NAME: Variable 'OuterScopeVar' is already defined in an enclosing
   scope. at /States/Level1Parallel/Branches[0]/States/ReassignInner/Assign'"`.
2) `unexpected message: 'The maximum number of variables that can be assigned in a state
   is 50.'`.
3) `UNDEFINED_VARIABLE message has an unexpected shape: "The variable '$waitSeconds' is
   not defined."`.
4) `plain-string Condition diagnostics: [('ERROR', 'SCHEMA_VALIDATION_FAILED',
   '/States/Route/Choices[0]/Condition', …)]`.
5) `a bad Error alone must produce exactly one diagnostic naming /States/F/Error:
   [('ERROR', 'SCHEMA_VALIDATION_FAILED', '/States/F/Error', …)]`.

## Steps to Reproduce
1. CreateStateMachine with a definition whose outer state assigns a variable and whose
   `Parallel` branch assigns the same name; compare the whole `InvalidDefinition` message.
2. ValidateStateMachineDefinition on a one-state definition whose `Assign` declares 51
   variables; compare the one diagnostic's `message`.
3. ValidateStateMachineDefinition on a `SecondsPath` naming an unassigned variable, on a
   plain-string `Condition`, and on a `Fail` state whose `Error` opens an expression it
   never closes; compare each diagnostic whole.
