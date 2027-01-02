Issue-Source: trace-sweep-divergence
Issue-Trace: license-manager-create-license-validity-begin-grammar
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: license-manager-create-license-validity-begin-grammar license-manager-create-license-validity-begin-length license-manager-create-license-validity-end-length license-manager-create-license-validity-end-offset-grammar
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager|CreateLicense|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: a33bdaa8bc27ee478d94c51915d4b37e3b3cb9eb

# CreateLicense Validity constraint refusals do not use AWS's validation-error wording

> _Note: this issue was identified against the code base at commit `a33bdaa8bc27ee478d94c51915d4b37e3b3cb9eb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLicense

## Description
Cause 1 of 1: CreateLicense rejects a Validity.Begin / Validity.End value that violates the modeled ISO8601DateTime constraints with a home-grown message instead of AWS's standard constraint-violation wording. Fixtures license-manager-create-license-validity-begin-grammar#task#1, license-manager-create-license-validity-begin-length#task#1, license-manager-create-license-validity-end-length#task#1 and license-manager-create-license-validity-end-offset-grammar#task#1 all collapse into this one cluster (divergence_key service=license-manager|CreateLicense|status=400->400|keys=$.Message): the HTTP status (400) and the error shape are right, only $.Message diverges, for both the @pattern violations and the @length violations.

AWS: Smithy model com-amazonaws-licensemanager-awslicensemanager — CreateLicense.Validity is required and targets DatetimeRange; DatetimeRange.Begin (required) and DatetimeRange.End both target ISO8601DateTime with @length {min:0,max:50} and @pattern ^(-?(?:[1-9][0-9]*)?[0-9]{4})-(1[0-2]|0[1-9])-(3[0-1]|0[1-9]|[1-2][0-9])T(2[0-3]|[0-1][0-9]):([0-5][0-9]):([0-5][0-9])(\.[0-9]+)?(Z|[+-](?:2[ 0-3]|[0-1][0-9]):[0-5][0-9])+$. CreateLicense models ValidationException (client, httpError 400). A constraint violation on a modeled member is reported by the framework with the fixed template:
  "<N> validation error detected: Value '<value>' at '<memberPath>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>"
and, for a length violation, the same template ending in "Member must have length less than or equal to <max>". Fixed text of the template: "validation error detected: Value '", "' at '", "' failed to satisfy constraint: ", "Member must satisfy regular expression pattern: " / "Member must have length less than or equal to ". Variable parts taken from the request and the model: the violation count N, the rejected value exactly as submitted, the lowerCamel member path (validity.begin, validity.end), and the constraint text itself (the member's @pattern source, or its @length max). The recorded response for the grammar case is status 400 with $.Message = "1 validation error detected: Value '2026-01-01 00:00:00Z' at 'validity.begin' failed to satisfy constraint: Member must satisfy regular expression pattern: ^(-?(?:[1-9][0-9]*)?[0-9]{4})-(1[0-2]|0[1-9])-(3[0-1]|0[1-9]|[1-2][0-9])T(2[0-3]|[0-1][0-9]):([0-5][0-9]):([0-5][0-9])(\.[0-9]+)?(Z|[+-](?:2[ 0-3]|[0-1][0-9]):[0-5][0-9])+$" — the date string and the member path there are request-derived values filling that template, not literals of the requirement.

Emulator: answers 400 with $.Message = "Invalid parameter value 2026-01-01 00:00:00Z for validity.begin" — a bespoke "Invalid parameter value <value> for <member>" sentence. It carries neither the violation count, nor the quoting of the value, nor the "failed to satisfy constraint" clause, nor the constraint that was violated, and it does not distinguish a pattern violation from a length violation (both Validity.Begin and Validity.End, both the grammar fixtures and the length fixtures, get the same sentence).

Why: a client that surfaces or parses the refusal reason sees text that never appears on AWS. Tooling that extracts the offending member path and the violated constraint from the standard "N validation error detected: ... at '<path>' failed to satisfy constraint: ..." form — the form every constrained member of every AWS service produces — gets nothing, and a user cannot tell from the emulator's message whether the timestamp was too long or malformed, nor what grammar is actually accepted.

Fix: CreateLicense's input validation for the Validity member — the constraint-violation renderer that turns a failed @pattern/@length check on a modeled member into the ValidationException message. It should emit the standard template above (violation count, quoted value, lowerCamel member path, and the violated constraint rendered as the pattern source or the length bound) for every constrained member, rather than a per-field hand-written sentence; the status 400 and the error shape it already returns are correct.

Traces: license-manager-create-license-validity-begin-grammar#task#1 (representative), license-manager-create-license-validity-begin-length#task#1, license-manager-create-license-validity-end-length#task#1, license-manager-create-license-validity-end-offset-grammar#task#1.

## Evidence
Replay cluster service=license-manager|CreateLicense|status=400->400|keys=$.Message, verdict=mismatch, affected_count=4.
Expected status 400, actual status 400 (status and error shape agree).
$.Message expected: "1 validation error detected: Value '2026-01-01 00:00:00Z' at 'validity.begin' failed to satisfy constraint: Member must satisfy regular expression pattern: ^(-?(?:[1-9][0-9]*)?[0-9]{4})-(1[0-2]|0[1-9])-(3[0-1]|0[1-9]|[1-2][0-9])T(2[0-3]|[0-1][0-9]):([0-5][0-9]):([0-5][0-9])(\.[0-9]+)?(Z|[+-](?:2[ 0-3]|[0-1][0-9]):[0-5][0-9])+$"
$.Message actual:   "Invalid parameter value 2026-01-01 00:00:00Z for validity.begin"
Same cluster also covers the Validity.Begin/Validity.End @length(max=50) violations (fixtures ...validity-begin-length, ...validity-end-length) and the zone-offset grammar violation on Validity.End (fixture ...validity-end-offset-grammar), all answered with the same bespoke sentence.
Smithy: DatetimeRange.Begin/End -> ISO8601DateTime @length{0,50} @pattern(as quoted above); CreateLicense errors include ValidationException (httpError 400).
Not blocked by a stub (stub_path empty) and not owned by any open issue (owned_by empty). The nearest open license-manager issues — 20261225T043106Z-license-manager-tagging-refusals-reword-the-not-found.md and 20261229T223639Z-license-manager-re-renders-validity-bounds-in-utc.md — cover tagging not-found wording and Validity rendering on read, not CreateLicense input-constraint refusal wording.

## Steps to Reproduce
1. Replay fixture license-manager-create-license-validity-begin-grammar, step task#1: CreateLicense with Validity.Begin = "2026-01-01 00:00:00Z" (space instead of 'T', so it fails the ISO8601DateTime @pattern) and otherwise valid required input.
2. Observe the 400 response body: $.Message is "Invalid parameter value 2026-01-01 00:00:00Z for validity.begin" instead of "1 validation error detected: Value '<value>' at 'validity.begin' failed to satisfy constraint: Member must satisfy regular expression pattern: <ISO8601DateTime pattern>".
3. Repeat with license-manager-create-license-validity-end-offset-grammar#task#1 (malformed zone offset on Validity.End) and with license-manager-create-license-validity-begin-length#task#1 / license-manager-create-license-validity-end-length#task#1 (value longer than the 50-character @length bound): the emulator returns the same "Invalid parameter value ... for ..." sentence in all four cases instead of the pattern- and length-specific standard wording.
