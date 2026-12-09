Issue-Source: trace-sweep-divergence
Issue-Trace: dissociate-packages-package-id-pattern
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dissociate-packages-package-id-pattern list-instance-type-details-instance-type-pattern opensearch-accept-inbound-connection-id-length-bounds opensearch-describe-packages-filter-value-pattern-rejected
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|DissociatePackages|4xx->4xx|$.message
Issue-Key: opensearch|ListInstanceTypeDetails|4xx->4xx|$.message
Issue-Key: opensearch|AcceptInboundConnection|4xx->4xx|$.message
Issue-Key: opensearch|DescribePackages|4xx->4xx|$.message
Issue-Commit: dd178cfefd033fb2abfbb5e5385601d1d190e8a2

# opensearch: constraint-refusal message text diverges from AWS across four validation paths

> _Note: this issue was identified against the code base at commit `dd178cfefd033fb2abfbb5e5385601d1d190e8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DissociatePackages

## Description
Four opensearch validation paths answer the right status (400) and error code (ValidationException) but render the message differently from AWS. AWS's message is a template whose fixed text is "<N> validation error(s) detected: Value '<value>' at '<member path>' failed to satisfy constraint: " plus the constraint clause(s); the value and member path come from the request and the limits/pattern come from the model. 4 causes.

Cause 1 of 4 — DissociatePackages drops the length clauses from the clause list.
AWS: Smithy: the packageList member targets PackageID with @pattern ^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$; the recorded refusal also reports the member's length bounds (recorded behavior only: @length 1..70). AWS's clause list is the whole declared set, ordered [Member must have length less than or equal to 70, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: <pattern>].
Emulator: emits only the pattern clause.
Why: a client reading the clause list to tell the caller which rule was broken never learns the length bounds, so an id that is both too long and ill-formed is reported as a pattern problem only.
Fix: the shared constraint-violation message builder in the opensearch crate's request validation — emit every declared constraint of the member, not only the clause that tripped.
Traces: dissociate-packages-package-id-pattern#task#1 (and #task#2).

Cause 2 of 4 — ListInstanceTypeDetails publishes an unanchored pattern.
AWS: the refusal quotes the pattern as the service reports it, anchored: "Member must satisfy regular expression pattern: ^.*\..*\.search$".
Emulator: quotes it unanchored, "Member must satisfy regular expression pattern: .*\..*\.search".
Why: the quoted pattern is a contract a client compiles to pre-validate input. The unanchored form matches strings the anchored one rejects (anything with the fragment embedded), so client-side pre-validation accepts instance types AWS refuses.
Fix: the pattern string the instanceType validator publishes in its message.
Traces: list-instance-type-details-instance-type-pattern#task#1 (and #task#2).

Cause 3 of 4 — AcceptInboundConnection truncates the offending value in the message.
AWS: Smithy: AcceptInboundConnection.ConnectionId @length 10..256. For an over-long id AWS quotes the value IN FULL and then the clause: "1 validation error detected: Value '<the whole value>' at 'connectionId' failed to satisfy constraint: Member must have length less than or equal to 256".
Emulator: elides the value and appends a byte count — "Value 'cccc...aaaaa... [257 bytes]' at 'connectionId' ...".
Why: the quoted value is how the caller identifies which of its inputs was rejected; a truncated value with an emulator-authored "[N bytes]" suffix is not the value it sent, so log-based attribution and any test asserting the message both fail.
Fix: the message builder's value rendering — quote the offending value verbatim rather than abbreviating it.
Traces: opensearch-accept-inbound-connection-id-length-bounds#task#6.

Cause 4 of 4 — DescribePackages filter-value refusal drops the length, not-null and anchoring clauses.
AWS: Smithy: DescribePackages.Filters -> DescribePackagesFilter.Value member carries @length 3..256 and a @pattern, and is reported as non-nullable. AWS's clause list is [Member must have length less than or equal to 256, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: ^[0-9a-zA-Z\*\.\_\\\/\?-]+$, Member must not be null].
Emulator: emits one clause, with the pattern unanchored: [Member must satisfy regular expression pattern: [0-9a-zA-Z\*\.\_\\\/\?-]+].
Why: combines causes 1 and 2 on one member — the reported constraint set is incomplete and the published pattern is weaker than the one enforced.
Fix: the same message builder; list-member path plus the anchored pattern string.
Traces: opensearch-describe-packages-filter-value-pattern-rejected#task#6.

## Evidence
Cause 1: expected clause list [Member must have length less than or equal to 70, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$]; actual [Member must satisfy regular expression pattern: ^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$].
Cause 2: expected "...Member must satisfy regular expression pattern: ^.*\..*\.search$"; actual "...Member must satisfy regular expression pattern: .*\..*\.search".
Cause 3: expected the full 257-character connectionId quoted in "1 validation error detected: Value '<value>' at 'connectionId' failed to satisfy constraint: Member must have length less than or equal to 256"; actual the value elided as "...aaaaa... [257 bytes]".
Cause 4: expected clause list [Member must have length less than or equal to 256, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: ^[0-9a-zA-Z\*\.\_\\\/\?-]+$, Member must not be null]; actual [Member must satisfy regular expression pattern: [0-9a-zA-Z\*\.\_\\\/\?-]+].

## Steps to Reproduce
Inspect $.message of the 400 ValidationException on each step:
1. dissociate-packages-package-id-pattern#task#1 — DissociatePackages with packageList=["f00000000"].
2. list-instance-type-details-instance-type-pattern#task#1 — ListInstanceTypeDetails with instanceType="t3.small.elasticsearch".
3. opensearch-accept-inbound-connection-id-length-bounds#task#6 — AcceptInboundConnection with a 257-character connectionId.
4. opensearch-describe-packages-filter-value-pattern-rejected#task#6 — DescribePackages with a filter value containing '#'.
