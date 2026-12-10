Issue-Source: trace-sweep-divergence
Issue-Trace: transfer-delete-webapp-customization-malformed-id
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: transfer-delete-webapp-customization-malformed-id transfer-list-security-policies-malformed-paging transfer-list-accesses-unissued-token-refused
Issue-Shape-Id: com.amazonaws.transfer#TransferService
Issue-Key: transfer|DeleteWebAppCustomization|4xx->4xx|$.Message
Issue-Key: transfer|DeleteWebAppCustomization|4xx->4xx|$.__type
Issue-Key: transfer|ListSecurityPolicies|4xx->4xx|$.Message
Issue-Key: transfer|ListSecurityPolicies|4xx->4xx|$.__type
Issue-Key: transfer|ListAccesses|4xx->4xx|$.Message
Issue-Key: transfer|ListAccesses|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.transfer#TransferService
Issue-Trace-Services: com.amazonaws.transfer#TransferService
Issue-Commit: fe5f8839bb4a44172c8fc09773b76686a81e2ed2

# Transfer error responses carry the wrong exception for a malformed JSON body and for an unissued nextToken (2 causes)

> _Note: this issue was identified against the code base at commit `fe5f8839bb4a44172c8fc09773b76686a81e2ed2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteWebAppCustomization

## Description
Two root causes, both of them a 400 refusal that carries the WRONG `__type` (error code) and the wrong `Message` for the condition — the status is right, the exception a client catches is not. 2 causes; both must be closed before this issue is resolved.

=== Cause 1 of 2: a JSON member of the wrong type is refused as ValidationException instead of SerializationException, with emulator-authored prose ===
AWS: recorded behavior for the text; the condition is the awsJson1.1 wire protocol's, not an operation's — a request body in which a modelled member carries the wrong JSON type never reaches the operation, it is refused by the protocol deserializer with HTTP 400 and `__type` `SerializationException` (an error no operation models, because it is the protocol's own). The Message is a fixed template whose variable parts are the JSON kind of the supplied value and the name of the Smithy type the member targets: `<JSON-KIND>_VALUE can not be converted to a <TargetType>`. The two recorded instances: DeleteWebAppCustomization with `WebAppId` (target WebAppId, a string, @required, @length 24, pattern ^webapp-[0-9a-f]{17}$) sent as a JSON number -> `NUMBER_VALUE can not be converted to a String`; ListSecurityPolicies with `MaxResults` (target MaxResults, an integer, @range 1..1000) sent as a JSON string -> `STRING_VALUE can not be converted to an Integer`. Fixed text: `_VALUE can not be converted to a` / `... to an` plus the leading JSON kind — no member name, no value and no path appear in it.
Emulator: both are refused at the right status (400) with `__type` `ValidationException` and the framework's own prose built from the shapes: `expected string, got number` for the number-valued WebAppId, and `expected number, got string` for the string-valued MaxResults. So both the error code and the message class diverge; the status does not.
Why: `SerializationException` and `ValidationException` are different contracts. A client (or SDK error-mapper) that distinguishes an unparseable request from a constraint violation mis-routes this condition: retry/no-retry classification, error metrics and `except` branches keyed on the modelled exception set all see a code AWS never returns for a malformed body, and a message that matches neither AWS's template nor any member-path convention.
Fix: the shared awsJson1.1 request-deserialization path the transfer service is served through (the framework's JSON deserializer / the service's `ValidationException` wiring in the transfer crate's service module) — a member whose JSON type does not match the modelled target must surface as HTTP 400 `SerializationException` with the `<JSON-KIND>_VALUE can not be converted to a <TargetType>` text, leaving genuine constraint violations (length/pattern/range on a correctly-typed value) as `ValidationException`.
Traces: transfer-delete-webapp-customization-malformed-id#task#4 (DeleteWebAppCustomization), transfer-list-security-policies-malformed-paging#task#3 (ListSecurityPolicies).

=== Cause 2 of 2: ListAccesses resolves the ServerId before the NextToken, so an unissued token is answered as a missing server ===
AWS: Smithy ListAccesses input ServerId (@required, pattern ^s-([0-9a-f]{17})$), NextToken (@length 1..6144), MaxResults; modelled errors include BOTH InvalidNextTokenException (client, HTTP 400, "The NextToken parameter that was passed is invalid") and ResourceNotFoundException (404). For the recorded request carrying a NextToken this service never issued, AWS refuses with `__type` `InvalidNextTokenException` and Message `Invalid nextToken` — wholly fixed text, interpolating neither the rejected token nor the server id — i.e. the token is judged BEFORE the named server is resolved.
Emulator: the same request is refused with `__type` `ResourceNotFoundException` and Message `Unknown server`. The handler resolves the parent server first (and then applies the directory-provider gate) and only afterwards decodes the NextToken, so a bad token on a server the store does not hold is reported as the wrong condition entirely. The emulator already holds the right payload for the right condition (`Invalid nextToken` is its own fixed text for an unissued token) — only the ORDER of the two checks is wrong.
Why: the two exceptions mean opposite things to a client. A paginator that receives InvalidNextTokenException restarts the listing from the first page; receiving ResourceNotFoundException it concludes the server was deleted and abandons (or deletes) the resource. The refusal also reports a condition about a different resource than the one at fault, so the caller never learns its token is the problem.
Fix: the ListAccesses handler in the transfer crate — decode/validate NextToken ahead of the ServerId lookup and ahead of the identity-provider gate, so an unissued token is InvalidNextTokenException whatever else the request names. The other @paginated listings of this service share the same resolve-parent-first ordering (only ListAccesses is evidenced here), so the ordering should be made consistent with AWS wherever a listing takes both a parent id and a token.
Traces: transfer-list-accesses-unissued-token-refused#task#1 (ListAccesses). Code: services/service-com-amazonaws-transfer-transferservice/src/ops/list_accesses.rs:177 (server lookup) vs :201 (token decode); the fixed text lives at src/state.rs:3634 (`INVALID_NEXT_TOKEN`).

No open issue covers either cause: 20261022T202037Z-transfer-input-validation-authorization-and-reference-data-diverge.md concerns accepted-but-invalid inputs (connector Url, LOGICAL home directory mappings), not the exception class of a malformed body or the order of pagination-token validation.

## Evidence
Cause 1 — DeleteWebAppCustomization, transfer-delete-webapp-customization-malformed-id#task#4, expected status 400 / actual 400: `$.__type: value_mismatch (expected 'SerializationException', got 'ValidationException')` and `$.Message: value_mismatch (expected 'NUMBER_VALUE can not be converted to a String', got 'expected string, got number')`. ListSecurityPolicies, transfer-list-security-policies-malformed-paging#task#3, expected 400 / actual 400: `$.__type: value_mismatch (expected 'SerializationException', got 'ValidationException')` and `$.Message: value_mismatch (expected 'STRING_VALUE can not be converted to an Integer', got 'expected number, got string')`.

Cause 2 — ListAccesses, transfer-list-accesses-unissued-token-refused#task#1, expected 400 / actual 400: `$.__type: value_mismatch (expected 'InvalidNextTokenException', got 'ResourceNotFoundException')` and `$.Message: value_mismatch (expected 'Invalid nextToken', got 'Unknown server')`.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Cause 1: replay fixture `transfer-delete-webapp-customization-malformed-id` step task#4 — or POST an awsJson1.1 request with X-Amz-Target `TransferService.DeleteWebAppCustomization` and body `{"WebAppId": 1}` — and read `__type`/`Message`: ValidationException / 'expected string, got number' instead of SerializationException / 'NUMBER_VALUE can not be converted to a String'. Mirror it with `TransferService.ListSecurityPolicies` and body `{"MaxResults": "10"}` (fixture `transfer-list-security-policies-malformed-paging` step task#3) for the Integer form.
3. Cause 2: replay fixture `transfer-list-accesses-unissued-token-refused` step task#1 — or call ListAccesses with a well-formed ServerId the store does not hold plus a NextToken this emulator never issued — and observe ResourceNotFoundException 'Unknown server' where AWS answers InvalidNextTokenException 'Invalid nextToken'.
