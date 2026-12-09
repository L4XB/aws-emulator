Issue-Source: trace-sweep-divergence
Issue-Trace: mediaconnect-source-endpoint-registry-lifecycle
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mediaconnect-source-endpoint-registry-lifecycle mediaconnect-destination-endpoint-registry-lifecycle mediaconnect-endpoint-registry-connect-disconnect mediaconnect-router-output-batch-get mediaconnect-router-input-name-filtered-listing mediaconnect-router-output-stop-while-standby
Issue-Shape-Id: com.amazonaws.mediaconnect#MediaConnect
Issue-Key: mediaconnect|RegisterSourceEndpoint|2xx->4xx|$.sourceEndpoint
Issue-Key: mediaconnect|RegisterSourceEndpoint|2xx->4xx|status
Issue-Key: mediaconnect|RegisterDestinationEndpoint|2xx->4xx|$.destinationEndpoint
Issue-Key: mediaconnect|RegisterDestinationEndpoint|2xx->4xx|status
Issue-Key: mediaconnect|ListDestinationEndpoints|2xx->4xx|$
Issue-Key: mediaconnect|ListDestinationEndpoints|2xx->4xx|$.destinationEndpoints
Issue-Key: mediaconnect|ListDestinationEndpoints|2xx->4xx|status
Issue-Key: mediaconnect|RegisterDestinationEndpoint|4xx->4xx|$.message
Issue-Key: mediaconnect|RegisterDestinationEndpoint|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mediaconnect|CreateRouterOutput|2xx->4xx|$.routerOutput
Issue-Key: mediaconnect|CreateRouterOutput|2xx->4xx|status
Issue-Key: mediaconnect|CreateRouterInput|2xx->4xx|$.routerInput
Issue-Key: mediaconnect|CreateRouterInput|2xx->4xx|status
Issue-Key: mediaconnect|CreateRouterNetworkInterface|2xx->4xx|status
Issue-Key: mediaconnect|ListRouterInputs|2xx->4xx|$
Issue-Key: mediaconnect|ListRouterInputs|2xx->4xx|$.routerInputs
Issue-Key: mediaconnect|ListRouterInputs|2xx->4xx|status
Issue-Key: mediaconnect|ListSourceEndpoints|2xx->4xx|$
Issue-Key: mediaconnect|ListSourceEndpoints|2xx->4xx|$.sourceEndpoints
Issue-Key: mediaconnect|ListSourceEndpoints|2xx->4xx|status
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# mediaconnect: union-typed input and filter members are refused pre-handler as ValidationException (10 causes)

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterSourceEndpoint

## Description
Ten net-new WIRE causes found replaying the wire fixture corpus simparity-wire-aws-v1 against the MediaConnect emulator (61/132 steps passed, 46.2%; 17 steps mismatched, 54 blocked downstream). All ten belong to service `mediaconnect` and all ten share one fault: every union-typed input member of this service is reported as having no member set, so the request is refused with HTTP 400 and the error code `ValidationException` during the pre-handler deserialize/validate walk, and the operation's own handler never runs. The fault spans BOTH union families — the `*Configuration` unions on the write paths and the `*Filter` unions on the paginated listings — which is why ten separate replay clusters are bundled here. ALL TEN causes must be closed before this issue is submitted.

Related already-filed issues, neither of which covers these fixture steps: 20261209T084031Z-mediaconnect-2-causes-union-typed-configuration-input-is.md (behavioral corpus; names RegisterSourceEndpoint/RegisterDestinationEndpoint/CreateRouterOutput Configuration only, and carries no wire replay key) and 20261022T132818Z-mediaconnect-router-interface-union-payload-rejected-no-flow.md (behavioral corpus; names CreateRouterNetworkInterface only). Neither carries a `fixture#step` replay key for any step below, and the Filter-union half of the fault (ListRouterInputs / ListSourceEndpoints / ListDestinationEndpoints) and the CreateRouterInput write path appear in neither.

=== Cause 1 of 10: RegisterSourceEndpoint refuses a validly populated `Configuration` union ===
AWS: Smithy model services/service-com-amazonaws-mediaconnect-mediaconnect/smithy-model/com-amazonaws-mediaconnect-mediaconnect.json — RegisterSourceEndpoint, POST /v1/sourceEndpoint, success code 201, output @required `SourceEndpoint` (jsonName `sourceEndpoint`); input @required `Configuration` (jsonName `configuration`) targets the union SourceEndpointConfiguration whose members are `Standard` (jsonName `standard`) and `RouterOutput` (jsonName `routerOutput`). A restJson1 body with exactly one of those wire keys set is valid input and AWS answers 201 with the registered endpoint. The operation models NO ValidationException at all: its client errors are BadRequestException (400), ConflictException (409), ForbiddenException (403), SourceEndpointServiceQuotaExceededException (420), TooManyRequestsException (429).
Emulator: answers HTTP 400 with error code `ValidationException` and no `sourceEndpoint` member in the body. The message is of the fixed form "union '<UnionShapeName>' had no member set" — the only variable part is the union shape name; it is emitted for the `standard` body the recording sends.
Why: the source-endpoint registry is unreachable. A client sending exactly the body the SDK builds for Configuration={'Standard': {...}} gets a 400 carrying an error code the operation does not declare, so SDK error branching (BadRequestException vs ConflictException vs quota) never fires and no source endpoint can ever be registered, listed, connected or deregistered. Every subsequent step of the lifecycle is blocked.
Fix: union member deserialization in the shared restJson1 input path and/or the generated union schemas (services/service-com-amazonaws-mediaconnect-mediaconnect/src/ops/types.rs) — match union members by their @jsonName wire keys; keep the modelled "exactly one member" refusal as BadRequestException with this service's `Validation failed:\n<detail>` envelope for the case where truly none is set.
Traces: mediaconnect-source-endpoint-registry-lifecycle#task#1.

=== Cause 2 of 10: RegisterDestinationEndpoint refuses a validly populated `Configuration` union ===
AWS: Smithy — RegisterDestinationEndpoint, POST /v1/destinationEndpoint, success 201, output @required `DestinationEndpoint` (jsonName `destinationEndpoint`); input @required `Configuration` targets the union DestinationEndpointConfiguration, members `Standard` (jsonName `standard`) and `RouterInput` (jsonName `routerInput`). Modelled client errors: BadRequestException 400, ConflictException 409, DestinationEndpointServiceQuotaExceededException 420, ForbiddenException 403, TooManyRequestsException 429 — no ValidationException.
Emulator: HTTP 400 / `ValidationException`, message "union 'DestinationEndpointConfiguration' had no member set", body carries no `destinationEndpoint`.
Why: the destination-endpoint registry is unreachable for the same reason as Cause 1, with the same unmodelled error code reaching the client.
Fix: same component as Cause 1 (shared restJson1 union deserialization / generated union schema).
Traces: mediaconnect-destination-endpoint-registry-lifecycle#task#1.

=== Cause 3 of 10: the RTP destination-ingest-port range refusal is replaced by the union refusal, so the modelled constraint is never evaluated ===
AWS: Smithy — RtpStandardDestinationEndpointConfiguration.DestinationIngestPort (jsonName `destinationIngestPort`) is @required @range(min 1024, max 65531), documented "The valid range is 1024 to 65531". An out-of-range port is refused with HTTP 400 and BadRequestException carrying this service's validation envelope; the recorded message is "Validation failed:\nDestinationIngestPort must be between 1024 and 65531." — ALL of that is fixed text for this error class (the `Validation failed:\n` envelope plus the member name `DestinationIngestPort` and the two modelled range bounds, both of which come from the model, not from the request). The recording asserts the error type header only by shape.
Emulator: HTTP 400 with `x-amzn-errortype: ValidationException` and message "union 'DestinationEndpointConfiguration' had no member set" — the request is thrown out by the union walk before the port is ever looked at, so the modelled range check is unobservable and the wrong error class is reported.
Why: a client cannot distinguish a malformed-port refusal from any other refusal of this operation, and cannot discover the valid port range from the message. Fixing the union deserialization alone is not sufficient for this cause: once the handler is reached, the port check must emit BadRequestException with the message above.
Fix: the union deserialization (as Cause 1) AND the RegisterDestinationEndpoint handler's validation of StandardDestinationEndpointConfiguration.ProtocolConfiguration.Rtp.DestinationIngestPort, routed through this service's `Validation failed:\n` envelope.
Traces: mediaconnect-destination-endpoint-registry-lifecycle#task#4.

=== Cause 4 of 10: CreateRouterOutput refuses a validly populated `Configuration` union ===
AWS: Smithy — CreateRouterOutput, POST /v1/routerOutput, success 201, output @required `RouterOutput` (jsonName `routerOutput`); input @required `Configuration` (jsonName `configuration`) targets the union RouterOutputConfiguration, members `Standard` (`standard`), `MediaConnectFlow` (`mediaConnectFlow`), `MediaLiveInput` (`mediaLiveInput`), `SourceEndpoint` (`sourceEndpoint`). Modelled client errors: BadRequestException 400, ConflictException 409, ForbiddenException 403, RouterOutputServiceQuotaExceededException 420, TooManyRequestsException 429 — no ValidationException.
Emulator: HTTP 400 / `ValidationException` ("union 'RouterOutputConfiguration' had no member set"); no `routerOutput` member is returned.
Why: the router-output plane cannot be created at all, which blocks every downstream connect/disconnect and batch-get step in the same fixtures.
Fix: same component as Cause 1.
Traces: mediaconnect-endpoint-registry-connect-disconnect#setup#1.

=== Cause 5 of 10: CreateRouterInput refuses a validly populated `Configuration` union ===
AWS: Smithy — CreateRouterInput, POST /v1/routerInput, success 201, output @required `RouterInput` (jsonName `routerInput`); input @required `Configuration` targets the union RouterInputConfiguration, members `DestinationEndpoint` (`destinationEndpoint`), `Standard` (`standard`), `MediaLiveChannel` (`mediaLiveChannel`), `Failover` (`failover`), `MediaConnectFlow` (`mediaConnectFlow`), `Merge` (`merge`). Modelled client errors: BadRequestException 400, ConflictException 409, ForbiddenException 403, RouterInputServiceQuotaExceededException 420, TooManyRequestsException 429 — no ValidationException.
Emulator: HTTP 400 / `ValidationException` ("union 'RouterInputConfiguration' had no member set"); no `routerInput` member is returned.
Why: router inputs cannot be created, so the whole router-input lifecycle and every take/route operation that depends on one is unreachable. This operation appears in neither already-filed issue.
Fix: same component as Cause 1.
Traces: mediaconnect-endpoint-registry-connect-disconnect#setup#2.

=== Cause 6 of 10: CreateRouterNetworkInterface refuses a validly populated `Configuration` union ===
AWS: Smithy — CreateRouterNetworkInterface, POST /v1/routerNetworkInterface, success 201, output @required `RouterNetworkInterface` (jsonName `routerNetworkInterface`); input @required `Configuration` targets the union RouterNetworkInterfaceConfiguration, members `Public` (jsonName `public`) and `Vpc` (jsonName `vpc`). Modelled client errors: BadRequestException 400, ConflictException 409, ForbiddenException 403, RouterNetworkInterfaceServiceQuotaExceededException 420, TooManyRequestsException 429 — no ValidationException.
Emulator: HTTP 400 instead of the modelled 201, from the same pre-handler union walk (the replay cluster records only the status divergence for this step).
Why: the network interface every router input/output configuration references cannot be created, so the two fixtures that set one up in `setup` never reach their graded tasks. The behavioral issue 20261022T132818Z-mediaconnect-router-interface-union-payload-rejected-no-flow.md describes this operation but carries no wire replay key, so this fixture step is ungated by it.
Fix: same component as Cause 1.
Traces: mediaconnect-router-input-name-filtered-listing#setup#1.

=== Cause 7 of 10: ListRouterInputs refuses a populated `Filters` entry (RouterInputFilter union) ===
AWS: Smithy — ListRouterInputs, POST /v1/routerInputs, success 200, output @required `RouterInputs` (jsonName `routerInputs`) plus `NextToken` (`nextToken`); input `Filters` (jsonName `filters`) is a list of the union RouterInputFilter whose members are `NameContains` (jsonName `nameContains`), `RegionNames` (`regionNames`), `NetworkInterfaceArns` (`networkInterfaceArns`), `RoutingScopes` (`routingScopes`), `InputTypes` (`inputTypes`). A filter entry with exactly one of those keys set is valid and AWS answers 200 with the matching router inputs. Modelled client errors: BadRequestException 400, ConflictException 409, TooManyRequestsException 429 — no ValidationException.
Emulator: HTTP 400 / `ValidationException`, body {"__type":"ValidationException","message":"union 'RouterInputFilter' had no member set"}, and the required `routerInputs` member is absent. The recorded step polls for the graded 200 and the emulator answers 400 on all 20 attempts.
Why: no filtered listing of this service can be performed; a client polling for a resource to settle (the normal pattern for these lifecycles) never gets a 200 and spins to its retry ceiling, and the required output member is missing from the error body path.
Fix: same union member deserialization as Cause 1, applied to the Filter unions used by the paginated listings, then the filter-matching path of the ListRouterInputs handler.
Traces: mediaconnect-router-input-name-filtered-listing#task#5.

=== Cause 8 of 10: ListRouterInputs with a filter that matches nothing answers 400 instead of 200 with an empty list ===
AWS: Smithy — as Cause 7; `RouterInputs` is @required, so a filter matching no router input is answered HTTP 200 with `routerInputs: []` (an empty list, not an omitted member and not an error).
Emulator: HTTP 400 and the required `routerInputs` member missing entirely — the no-match case is refused by the same union walk rather than returning the empty page.
Why: a client cannot distinguish "nothing matches" from "request rejected", and code that treats a non-200 as a fault fails on an ordinary empty result. This is a distinct replay cluster from Cause 7 (different graded expectation: the empty page) and must be verified separately.
Fix: as Cause 7, plus the ListRouterInputs handler's empty-result path — always serialize `routerInputs` (as `[]` when nothing matches) with status 200.
Traces: mediaconnect-router-input-name-filtered-listing#task#6.

=== Cause 9 of 10: ListSourceEndpoints refuses a populated `Filters` entry (SourceEndpointFilter union) ===
AWS: Smithy — ListSourceEndpoints, POST /v1/sourceEndpoints, success 200, output @required `SourceEndpoints` (jsonName `sourceEndpoints`); input `Filters` (jsonName `filters`) is a list of the union SourceEndpointFilter, members `RegionNames` (`regionNames`), `SourceTypes` (`sourceTypes`), `NameContains` (`nameContains`); the shape's own doc states "This is a union type, so exactly one of its members is set." Modelled client errors: BadRequestException 400, ConflictException 409, TooManyRequestsException 429 — no ValidationException.
Emulator: HTTP 400 / `ValidationException`, message "union 'SourceEndpointFilter' had no member set", `sourceEndpoints` absent; the recorded poll never sees the graded 200 across 30 attempts.
Why: registered source endpoints can never be listed or polled to REGISTERED, so the registry lifecycle cannot be driven by any client.
Fix: as Cause 7, for SourceEndpointFilter, plus the ListSourceEndpoints filter-matching path.
Traces: mediaconnect-source-endpoint-registry-lifecycle#task#3.

=== Cause 10 of 10: ListDestinationEndpoints refuses a populated `Filters` entry (DestinationEndpointFilter union) ===
AWS: Smithy — ListDestinationEndpoints, POST /v1/destinationEndpoints, success 200, output @required `DestinationEndpoints` (jsonName `destinationEndpoints`); input `Filters` (jsonName `filters`) is a list of the union DestinationEndpointFilter, members `RegionNames` (`regionNames`), `DestinationTypes` (`destinationTypes`), `NameContains` (`nameContains`), with the same "exactly one of its members is set" doc. Modelled client errors: BadRequestException 400, ConflictException 409, TooManyRequestsException 429 — no ValidationException.
Emulator: HTTP 400 / `ValidationException`, message "union 'DestinationEndpointFilter' had no member set", `destinationEndpoints` absent; the recorded poll never sees the graded 200 across 40 attempts.
Why: destination endpoints can never be listed or polled, same client impact as Cause 9.
Fix: as Cause 7, for DestinationEndpointFilter, plus the ListDestinationEndpoints filter-matching path.
Traces: mediaconnect-destination-endpoint-registry-lifecycle#task#3.

## Evidence
Wire replay summary (trace set simparity-wire-aws-v1): emulator_up true, 16 fixtures replayed, 132 steps — 61 passed, 17 mismatched, 54 blocked, score 46.2%. All 12 reported divergence clusters are service `mediaconnect`; none carries a stub_path and none is owned by an open issue.

Cause 1 — mediaconnect-source-endpoint-registry-lifecycle#task#1, RegisterSourceEndpoint:
  expected: HTTP 201 with `sourceEndpoint` (sourceType STANDARD, registrationState REGISTERED, connectionState DISCONNECTED, configuration.standard with protocol RTP, resourceShareOwnership OWNED, tags echoed)
  actual:   HTTP 400, `sourceEndpoint` missing (got None)

Cause 2 — mediaconnect-destination-endpoint-registry-lifecycle#task#1, RegisterDestinationEndpoint:
  expected: HTTP 201 with `destinationEndpoint` (destinationType STANDARD, connectionState DISCONNECTED, configuration.standard.protocol RTP, destinationNetworkingType PUBLIC)
  actual:   HTTP 400, `destinationEndpoint` missing (got None)

Cause 3 — mediaconnect-destination-endpoint-registry-lifecycle#task#4, RegisterDestinationEndpoint with an RTP destinationIngestPort below the modelled minimum:
  expected: HTTP 400 with message 'Validation failed:\nDestinationIngestPort must be between 1024 and 65531.' (x-amzn-errortype asserted by shape only)
  actual:   HTTP 400 with x-amzn-errortype 'ValidationException' and message "union 'DestinationEndpointConfiguration' had no member set"

Cause 4 — mediaconnect-endpoint-registry-connect-disconnect#setup#1, CreateRouterOutput (same cluster also covers mediaconnect-router-output-batch-get#setup#1):
  expected: HTTP 201 with `routerOutput` (tier OUTPUT_20, outputType SOURCE_ENDPOINT, routedState UNROUTED, routingScope REGIONAL, maximumBitrate 10000000, configuration.sourceEndpoint.destinationTransitEncryption.automatic)
  actual:   HTTP 400, `routerOutput` missing (got None)

Cause 5 — mediaconnect-endpoint-registry-connect-disconnect#setup#2, CreateRouterInput:
  expected: HTTP 201 with `routerInput` (tier INPUT_20, inputType DESTINATION_ENDPOINT, routedOutputs 0, maximumRoutedOutputs 10, transitEncryption.encryptionKeyType AUTOMATIC, configuration.destinationEndpoint.sourceTransitDecryption.automatic)
  actual:   HTTP 400, `routerInput` missing (got None)

Cause 6 — mediaconnect-router-input-name-filtered-listing#setup#1, CreateRouterNetworkInterface (same cluster also covers mediaconnect-router-output-stop-while-standby#setup#1):
  expected: HTTP 201
  actual:   HTTP 400

Cause 7 — mediaconnect-router-input-name-filtered-listing#task#5, ListRouterInputs with a nameContains filter (same cluster also covers task#9):
  expected: HTTP 200 with routerInputs: [ { state STANDBY, inputType STANDARD, routingScope REGIONAL, maximumBitrate 5000000, routedOutputs 0, messageCount 0, networkInterfaceArn, arn, id } ]
  actual:   HTTP 400 {"__type": "ValidationException", "message": "union 'RouterInputFilter' had no member set"}; `routerInputs` missing; poll gave 400 on all 20 attempts, never the graded 200

Cause 8 — mediaconnect-router-input-name-filtered-listing#task#6, ListRouterInputs with a filter that matches nothing:
  expected: HTTP 200 with routerInputs: []
  actual:   HTTP 400, `routerInputs` missing (got None)

Cause 9 — mediaconnect-source-endpoint-registry-lifecycle#task#3, ListSourceEndpoints (same cluster also covers task#6):
  expected: HTTP 200 with sourceEndpoints: [ { registrationState REGISTERED, sourceType STANDARD, connectionState DISCONNECTED, resourceShareState UNSHARED, messageCount 0, connectedDestinationCount 0 } ]
  actual:   HTTP 400 {"__type": "ValidationException", "message": "union 'SourceEndpointFilter' had no member set"}; `sourceEndpoints` missing; poll gave 400 on all 30 attempts

Cause 10 — mediaconnect-destination-endpoint-registry-lifecycle#task#3, ListDestinationEndpoints (same cluster also covers task#7):
  expected: HTTP 200 with destinationEndpoints: [ { registrationState REGISTERED, destinationType STANDARD, connectionState DISCONNECTED, resourceShareState UNSHARED, messageCount 0 } ]
  actual:   HTTP 400 {"__type": "ValidationException", "message": "union 'DestinationEndpointFilter' had no member set"}; `destinationEndpoints` missing; poll gave 400 on all 40 attempts

(Resource names, ids, ARNs and availability zones in the expectations are per-run values; the requirement is the status, the presence/shape of the modelled members and the error class/message wording.)

## Steps to Reproduce
Boot the emulator and replay the wire corpus (replay_wire_corpus), or exercise each cause directly against the emulator's mediaconnect endpoint:

Cause 1: POST /v1/sourceEndpoint with body {"configuration":{"standard":{"name":"src1","sourceNetworkingType":"PUBLIC","sourceNetworkingConfiguration":{"public":{"sourceAllowRules":[{"cidr":"198.51.100.0/24"}]}},"protocol":"RTP","protocolConfiguration":{"rtp":{"destinationIngestPort":5000,"forwardErrorCorrectionState":"DISABLED"}}}}} -> observe 400 ValidationException "union 'SourceEndpointConfiguration' had no member set" instead of 201 with `sourceEndpoint`.

Cause 2: POST /v1/destinationEndpoint with {"configuration":{"standard":{"name":"dst1","destinationNetworkingType":"PUBLIC","destinationNetworkingConfiguration":{"public":{"destinationAllowRules":[{"cidr":"192.0.2.0/24"}]}},"protocol":"RTP","protocolConfiguration":{"rtp":{"destinationAddress":"192.0.2.10","destinationIngestPort":1024,"forwardErrorCorrectionState":"DISABLED"}}}}} -> 400 ValidationException instead of 201.

Cause 3: repeat Cause 2 with "destinationIngestPort": 1023 (below the modelled minimum) -> compare the message to 'Validation failed:\nDestinationIngestPort must be between 1024 and 65531.'; the emulator answers the union message with errortype ValidationException.

Cause 4: POST /v1/routerOutput with {"name":"out1","configuration":{"sourceEndpoint":{"endpointLifecycleManagement":"UNMANAGED","destinationTransitEncryption":{"automatic":{}}}},"maximumBitrate":10000000,"routingScope":"REGIONAL","tier":"OUTPUT_20"} -> 400 instead of 201.

Cause 5: POST /v1/routerInput with {"name":"in1","configuration":{"destinationEndpoint":{"endpointLifecycleManagement":"UNMANAGED","sourceTransitDecryption":{"automatic":{}}}},"maximumBitrate":10000000,"routingScope":"REGIONAL","tier":"INPUT_20"} -> 400 instead of 201.

Cause 6: POST /v1/routerNetworkInterface with {"name":"nic1","configuration":{"public":{"allowRules":[{"cidr":"0.0.0.0/0"}]}}} -> 400 instead of 201.

Cause 7: POST /v1/routerInputs with {"filters":[{"nameContains":["<an existing router input name>"]}]} -> 400 ValidationException "union 'RouterInputFilter' had no member set" instead of 200 with `routerInputs`.

Cause 8: POST /v1/routerInputs with {"filters":[{"nameContains":["no-such-name"]}]} -> 400 instead of 200 with routerInputs: [].

Cause 9: POST /v1/sourceEndpoints with {"filters":[{"nameContains":["<a registered source endpoint name>"]}]} -> 400 ValidationException "union 'SourceEndpointFilter' had no member set" instead of 200 with `sourceEndpoints`.

Cause 10: POST /v1/destinationEndpoints with {"filters":[{"nameContains":["<a registered destination endpoint name>"]}]} -> 400 ValidationException "union 'DestinationEndpointFilter' had no member set" instead of 200 with `destinationEndpoints`.
