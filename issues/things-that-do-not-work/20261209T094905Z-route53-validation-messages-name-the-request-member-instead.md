Issue-Source: trace-sweep-divergence
Issue-Trace: delete-hosted-zone-id-length-bound
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: delete-hosted-zone-id-length-bound route53-cidr-locations-list-invalid-input route53-delete-query-logging-config-id-length-bound route53-delete-traffic-policy-instance-id-length-bound route53-get-dnssec-zone-id-length-bound route53-key-signing-key-deactivate-length-bounds route53-ksk-activate-invalid-input route53-list-query-logging-configs-hosted-zone-id-length-bound route53-list-query-logging-configs-unissued-next-token traffic-policy-version-id-length-bound traffic-policy-versions-listing-bounds
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|DeleteHostedZone|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|ListCidrLocations|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|DeleteQueryLoggingConfig|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|DeleteTrafficPolicyInstance|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|GetDNSSEC|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|DeactivateKeySigningKey|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|ActivateKeySigningKey|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|ListQueryLoggingConfigs|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|CreateTrafficPolicyVersion|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|ListTrafficPolicyVersions|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Commit: d6f3b8e29e297cfec5604a0b816ffdda9584a2cf

# route53 validation messages name the request member instead of AWS's field token

> _Note: this issue was identified against the code base at commit `d6f3b8e29e297cfec5604a0b816ffdda9584a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteHostedZone

## Description
Every Route 53 operation that refuses an over-long or mis-patterned identifier serves the right status (400) and the right error code (InvalidInput), but the `at '<field>'` token inside the "1 validation error detected" sentence is built from the Smithy MEMBER name of the request, while AWS builds it from its own validation field token. For identifier members AWS uses `resourceId` for every member targeting com.amazonaws.route53#ResourceId or a traffic-policy/instance id, `queryLoggingConfigId` for DeleteQueryLoggingConfig's id, and `id` for the CIDR-collection path label; it never echoes the modelled member name (`Id`, `HostedZoneId`, `CollectionId`). The same renderer also leaks the `^`/`$` anchors of the Smithy @pattern into the regular-expression clause, which AWS states without anchors. The fixed text of the message ("1 validation error detected: Value '<value>' at '<field>' failed to satisfy constraint: Member must have length less than or equal to <max>" / "... Member must satisfy regular expression pattern: <pattern>") is correct; only the `<field>` token, and in one cause the pattern text, diverge. The value, the field token and the limit are the variable parts, taken from the request and from the model's constraint. 10 net-new causes, all in service route53.

Cause 1 of 10: DeleteHostedZone names the field `id` instead of `resourceId`.
AWS: Smithy: DeleteHostedZone (DELETE /2013-04-01/hostedzone/{Id}) input member `Id` targets `ResourceId` with @length max 32; error InvalidInput (400). The recording shows the 400 body's Error.Message as "1 validation error detected: Value '<id>' at 'resourceId' failed to satisfy constraint: Member must have length less than or equal to 32" — the field token is `resourceId`, not the member name.
Emulator: same status, same code, message "1 validation error detected: Value '<id>' at 'id' failed to satisfy constraint: Member must have length less than or equal to 32".
Why: a client that parses the message to tell the caller which input field it must correct (console form field mapping, CLI parameter highlighting, log-based alerting keyed on the field token) is pointed at a field name AWS never emits, so the mapping silently fails and the message cannot be matched against AWS's documented wording.
Fix: the shared request-validation renderer for the route53 handlers — it must map a rejected member to AWS's validation field token rather than lower-camel-casing the member name.
Traces: delete-hosted-zone-id-length-bound#task#3.

Cause 2 of 10: ListCidrLocations names the field `collectionId` instead of `id`, and anchors the pattern.
AWS: Smithy: ListCidrLocations (GET /2013-04-01/cidrcollection/{CollectionId}) input member `CollectionId` targets `UUID` with @pattern "^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$"; error InvalidInput (400). The recording shows "1 validation error detected: Value '<value>' at 'id' failed to satisfy constraint: Member must satisfy regular expression pattern: [0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}" — field token `id`, and the pattern quoted WITHOUT the `^`/`$` anchors.
Emulator: "... at 'collectionId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$".
Why: as above for the field token; additionally a client that compiles or displays the quoted pattern gets a different expression than AWS publishes, so a regression test or form validator built from the message diverges from the service.
Fix: the same validation renderer — the pattern clause must quote the constraint body as AWS does, with the anchors stripped.
Traces: route53-cidr-locations-list-invalid-input#task#4.

Cause 3 of 10: DeleteQueryLoggingConfig names the field `id` instead of `queryLoggingConfigId`.
AWS: Smithy: DeleteQueryLoggingConfig (DELETE /2013-04-01/queryloggingconfig/{Id}) input member `Id` targets `QueryLoggingConfigId` with @length max 36; error InvalidInput (400). The recording shows the field token `queryLoggingConfigId` — note this is NOT `resourceId`, so the token is per-member and cannot be derived from a single rule.
Emulator: emits `at 'id'`.
Why: same as cause 1; this cause also shows the token is not a uniform rewrite, so a fixer must carry a per-member mapping.
Fix: the per-operation validation field mapping used by the DeleteQueryLoggingConfig handler's input validation.
Traces: route53-delete-query-logging-config-id-length-bound#task#2.

Cause 4 of 10: DeleteTrafficPolicyInstance names the field `id` instead of `resourceId`.
AWS: Smithy: DeleteTrafficPolicyInstance (DELETE /2013-04-01/trafficpolicyinstance/{Id}) input member `Id` targets `TrafficPolicyInstanceId` with @length max 36; error InvalidInput (400). Recorded field token: `resourceId`, limit 36.
Emulator: emits `at 'id'`.
Why: same as cause 1.
Fix: the DeleteTrafficPolicyInstance handler's input validation / the shared field-token mapping.
Traces: route53-delete-traffic-policy-instance-id-length-bound#task#4.

Cause 5 of 10: GetDNSSEC names the field `hostedZoneId` instead of `resourceId`.
AWS: Smithy: GetDNSSEC (GET /2013-04-01/hostedzone/{HostedZoneId}/dnssec) input member `HostedZoneId` targets `ResourceId` with @length max 32; error InvalidInput (400). Recorded field token: `resourceId`.
Emulator: emits `at 'hostedZoneId'`.
Why: same as cause 1.
Fix: the GetDNSSEC handler's input validation / the shared field-token mapping for ResourceId-typed members.
Traces: route53-get-dnssec-zone-id-length-bound#task#3.

Cause 6 of 10: DeactivateKeySigningKey names the field `hostedZoneId` instead of `resourceId`.
AWS: Smithy: DeactivateKeySigningKey (POST /2013-04-01/keysigningkey/{HostedZoneId}/{Name}/deactivate) input member `HostedZoneId` targets `ResourceId` with @length max 32; error InvalidInput (400). Recorded field token: `resourceId`.
Emulator: emits `at 'hostedZoneId'`.
Why: same as cause 1.
Fix: the DeactivateKeySigningKey handler's input validation / the shared field-token mapping.
Traces: route53-key-signing-key-deactivate-length-bounds#task#2.

Cause 7 of 10: ActivateKeySigningKey names the field `hostedZoneId` instead of `resourceId`.
AWS: Smithy: ActivateKeySigningKey (POST /2013-04-01/keysigningkey/{HostedZoneId}/{Name}/activate) input member `HostedZoneId` targets `ResourceId` with @length max 32; error InvalidInput (400). Recorded field token: `resourceId`.
Emulator: emits `at 'hostedZoneId'`.
Why: same as cause 1.
Fix: the ActivateKeySigningKey handler's input validation / the shared field-token mapping.
Traces: route53-ksk-activate-invalid-input#task#7.

Cause 8 of 10: ListQueryLoggingConfigs names the field `hostedZoneId` instead of `resourceId`.
AWS: Smithy: ListQueryLoggingConfigs (GET /2013-04-01/queryloggingconfig) input member `HostedZoneId` is an @httpQuery (`hostedzoneid`) targeting `ResourceId` with @length max 32; error InvalidInput (400). Recorded field token: `resourceId` — so a query-bound member is reported the same way as a path label.
Emulator: emits `at 'hostedZoneId'`.
Why: same as cause 1.
Fix: the ListQueryLoggingConfigs handler's input validation / the shared field-token mapping.
Traces: route53-list-query-logging-configs-hosted-zone-id-length-bound#task#2 (cluster also covers route53-list-query-logging-configs-unissued-next-token#task#1 and #task#2).

Cause 9 of 10: CreateTrafficPolicyVersion names the field `id` instead of `resourceId`.
AWS: Smithy: CreateTrafficPolicyVersion (POST /2013-04-01/trafficpolicy/{Id}) input member `Id` targets `TrafficPolicyId` with @length max 36; error InvalidInput (400). Recorded field token: `resourceId`, limit 36.
Emulator: emits `at 'id'`.
Why: same as cause 1.
Fix: the CreateTrafficPolicyVersion handler's input validation / the shared field-token mapping.
Traces: traffic-policy-version-id-length-bound#task#4.

Cause 10 of 10: ListTrafficPolicyVersions names the field `id` instead of `resourceId`.
AWS: Smithy: ListTrafficPolicyVersions (GET /2013-04-01/trafficpolicies/{Id}/versions) input member `Id` targets `TrafficPolicyId` with @length max 36; error InvalidInput (400). Recorded field token: `resourceId`, limit 36.
Emulator: emits `at 'id'`.
Why: same as cause 1.
Fix: the ListTrafficPolicyVersions handler's input validation / the shared field-token mapping.
Traces: traffic-policy-versions-listing-bounds#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 (80 fixtures, 566 steps, 496 passed, 69 mismatched, score 87.6%). All 10 bundled clusters are verdict=mismatch on route53 with expected_status 400 and actual_status 400 — only $.ErrorResponse.Error.Message diverges.

1) delete-hosted-zone-id-length-bound#task#3 (DeleteHostedZone): expected "1 validation error detected: Value 'Z00000000000000000000000000000000' at 'resourceId' failed to satisfy constraint: Member must have length less than or equal to 32", got the same sentence with "at 'id'".
2) route53-cidr-locations-list-invalid-input#task#4 (ListCidrLocations): expected "... Value 'not-a-collection-uuid' at 'id' failed to satisfy constraint: Member must satisfy regular expression pattern: [0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}", got "... at 'collectionId' ... pattern: ^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$".
3) route53-delete-query-logging-config-id-length-bound#task#2 (DeleteQueryLoggingConfig): expected "at 'queryLoggingConfigId'", got "at 'id'" (limit 36).
4) route53-delete-traffic-policy-instance-id-length-bound#task#4 (DeleteTrafficPolicyInstance): expected "at 'resourceId'", got "at 'id'" (limit 36).
5) route53-get-dnssec-zone-id-length-bound#task#3 (GetDNSSEC): expected "at 'resourceId'", got "at 'hostedZoneId'" (limit 32).
6) route53-key-signing-key-deactivate-length-bounds#task#2 (DeactivateKeySigningKey): expected "at 'resourceId'", got "at 'hostedZoneId'" (limit 32).
7) route53-ksk-activate-invalid-input#task#7 (ActivateKeySigningKey): expected "at 'resourceId'", got "at 'hostedZoneId'" (limit 32).
8) route53-list-query-logging-configs-hosted-zone-id-length-bound#task#2 (ListQueryLoggingConfigs, cluster of 3 steps): expected "at 'resourceId'", got "at 'hostedZoneId'" (limit 32).
9) traffic-policy-version-id-length-bound#task#4 (CreateTrafficPolicyVersion): expected "at 'resourceId'", got "at 'id'" (limit 36).
10) traffic-policy-versions-listing-bounds#task#7 (ListTrafficPolicyVersions): expected "at 'resourceId'", got "at 'id'" (limit 36).

Model evidence: com.amazonaws.route53#ResourceId is a string with @length max 32; QueryLoggingConfigId/TrafficPolicyId/TrafficPolicyInstanceId have @length max 36; com.amazonaws.route53#UUID carries @pattern "^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$"; every one of these operations lists InvalidInput (400).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1.
3. Cause 1: replay fixture delete-hosted-zone-id-length-bound, step task#3 — DELETE /2013-04-01/hostedzone/<33-char id>; read Error.Message in the 400 body and compare the `at '...'` token with the fixture.
4. Cause 2: fixture route53-cidr-locations-list-invalid-input, step task#4 — GET /2013-04-01/cidrcollection/not-a-collection-uuid; compare both the field token and the quoted pattern.
5. Causes 3-10: replay route53-delete-query-logging-config-id-length-bound#task#2, route53-delete-traffic-policy-instance-id-length-bound#task#4, route53-get-dnssec-zone-id-length-bound#task#3, route53-key-signing-key-deactivate-length-bounds#task#2, route53-ksk-activate-invalid-input#task#7, route53-list-query-logging-configs-hosted-zone-id-length-bound#task#2, traffic-policy-version-id-length-bound#task#4 and traffic-policy-versions-listing-bounds#task#7, each sending an identifier one character over the modelled @length, and diff $.ErrorResponse.Error.Message against the fixture's expected body.
6. In every case the status (400) and Error.Code (InvalidInput) already match; only the message's field token (and, for cause 2, the pattern text) differs.
