Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mediaconnect.source-endpoint-register-list-deregister mediaconnect.source-endpoint-client-token-replay-returns-same-endpoint mediaconnect.source-endpoint-ingest-port-above-range-rejected mediaconnect.list-source-endpoints-pages-and-filters-own-set mediaconnect.destination-endpoint-register-get-deregister-round-trip mediaconnect.register-rist-destination-endpoint-odd-port-rejected mediaconnect.list-destination-endpoints-name-filter-and-paging mediaconnect.connect-endpoints-unregistered-source-rejected mediaconnect.disconnect-endpoints-clears-both-ends mediaconnect.describe-offering-unlisted-arn-rejected
Issue-Shape-Id: com.amazonaws.mediaconnect#MediaConnect
Issue-Key: mediaconnect|RegisterSourceEndpoint|ValidationException
Issue-Key: mediaconnect|RegisterDestinationEndpoint|ValidationException
Issue-Key: mediaconnect|CreateRouterOutput|ValidationException
Issue-Key: mediaconnect.describe-offering-unlisted-arn-rejected|run#14|AssertionError|assert refused == ("NotFoundException", "Not found: Offering not found"), (
Issue-Commit: 109a3a3dfc3eb99ccd113b2abd360b6d162afb01

# mediaconnect: 2 causes — union-typed Configuration input is rejected before the handler on RegisterSourceEndpoint/RegisterDestinationEndpoint/CreateRouterOutput, and DescribeOffering's not-found message echoes the requested ARN

> _Note: this issue was identified against the code base at commit `109a3a3dfc3eb99ccd113b2abd360b6d162afb01`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterSourceEndpoint

## Description
Two net-new root causes found replaying the behavioral suite against the MediaConnect emulator (mediaconnect 22/41 passed). Both belong to service `mediaconnect`. Checks the replay report marks OWNED by 20261022T132818Z-mediaconnect-router-interface-union-payload-rejected-no-flow.md (router-input-lifecycle, router-output-lifecycle, take-router-input-*, batch-get-router-input-arn-limit-exceeded-rejected, start-flow-missing-source-rejected, stop-deleted-router-output-rejected, router-input-name-filter-lists-only-matching-inputs) and 20261109T182619Z-mediaconnect-an-active-flow-advertises-a-source-ingestip-the.md (native-media-ingest-udp-round-trip) are NOT included here. Both causes below must be closed before this issue is submitted.

=== Cause 1 of 2: a validly populated union-typed `Configuration` member is refused during the pre-handler deserialize/validate walk on RegisterSourceEndpoint, RegisterDestinationEndpoint and CreateRouterOutput ===
AWS: Smithy model services/service-com-amazonaws-mediaconnect-mediaconnect/smithy-model/com-amazonaws-mediaconnect-mediaconnect.json —
  * RegisterSourceEndpoint (POST /v1/sourceEndpoint, success 201) takes @required `Configuration` (jsonName `configuration`) targeting the union `SourceEndpointConfiguration`, members `Standard` (jsonName `standard`) and `RouterOutput` (jsonName `routerOutput`).
  * RegisterDestinationEndpoint (POST /v1/destinationEndpoint, success 201) takes @required `Configuration` targeting the union `DestinationEndpointConfiguration`, members `Standard` (jsonName `standard`) and `RouterInput` (jsonName `routerInput`).
  * CreateRouterOutput (POST /v1/routerOutput, success 201) takes @required `Configuration` targeting the union `RouterOutputConfiguration`, members `Standard` (jsonName `standard`), `MediaConnectFlow` (`mediaConnectFlow`), `MediaLiveInput` (`mediaLiveInput`), `SourceEndpoint` (`sourceEndpoint`).
A restJson1 body with exactly one of those wire keys set — e.g. `{"configuration":{"standard":{...}}}`, `{"configuration":{"routerOutput":{"routerOutputArn":"<arn>"}}}`, `{"configuration":{"sourceEndpoint":{"endpointLifecycleManagement":"UNMANAGED","destinationTransitEncryption":{"automatic":{}}}}}` — is valid input; AWS accepts it and answers 201 with the created SourceEndpoint / DestinationEndpoint / RouterOutput. None of these three operations models a `ValidationException` at all: their client errors are BadRequestException (400), ConflictException (409), ForbiddenException (403), the per-resource ServiceQuotaExceeded (420) and TooManyRequestsException (429).
Emulator: every such request is refused before the handler runs with HTTP 400 and error code `ValidationException`, message `union '<UnionShapeName>' had no member set` — i.e. the shared restJson1 union deserializer does not match the union's wire member keys (@jsonName `standard`/`routerOutput`/`routerInput`/`sourceEndpoint`/...) and concludes nothing was set. The operations' own handlers are implemented (src/ops/register_source_endpoint.rs is a real handler, not a scaffold stub) and are never reached. This is the SAME shared defect the open issue 20261022T132818Z-mediaconnect-router-interface-union-payload-rejected-no-flow.md describes for CreateRouterNetworkInterface / RouterNetworkInterfaceConfiguration; that issue carries only the CreateRouterNetworkInterface key, so these three operations are not covered by it and are filed here.
Why: the whole source/destination endpoint registry and the router-output plane are unreachable. A client sending exactly the body the SDK builds for `Configuration={'Standard': {...}}` gets a 400 with an error code the operation does not declare, so SDK error branching (BadRequestException vs ConflictException vs quota) never triggers and no endpoint can be registered, listed, connected or deregistered. Every union-typed input member of this service is unusable.
Fix: the union member deserialization in the shared restJson1 input path and/or the generated union schemas in services/service-com-amazonaws-mediaconnect-mediaconnect/src/ops/types.rs — match union members by their @jsonName wire keys (and keep the modelled "exactly one member" refusal as BadRequestException, not ValidationException, when truly none is set).
Traces: mediaconnect.source-endpoint-register-list-deregister, mediaconnect.source-endpoint-client-token-replay-returns-same-endpoint, mediaconnect.source-endpoint-ingest-port-above-range-rejected, mediaconnect.list-source-endpoints-pages-and-filters-own-set, mediaconnect.destination-endpoint-register-get-deregister-round-trip, mediaconnect.register-rist-destination-endpoint-odd-port-rejected, mediaconnect.list-destination-endpoints-name-filter-and-paging, mediaconnect.connect-endpoints-unregistered-source-rejected, mediaconnect.disconnect-endpoints-clears-both-ends.

=== Cause 2 of 2: DescribeOffering's NotFoundException message interpolates the requested offering ARN instead of AWS's fixed not-found text ===
AWS: Smithy model — DescribeOffering, GET /v1/offerings/{OfferingArn} (OfferingArn is @required @httpLabel), success 200 with `Offering`; modelled client errors BadRequestException (400) and NotFoundException (404). The model states the precise meaning of these errors is carried in the error message, so the message is part of the contract. Recorded behavior: reading an offering id the Region does not list is refused with HTTP 404, error code `NotFoundException` and message `Not found: Offering not found` — the whole string is fixed text for this class (the service's `Not found: ` envelope wrapping the fixed detail `Offering not found`); the caller's ARN is NOT echoed into it.
Emulator: answers 404 / `NotFoundException` (status and code agree) with the message `Not found: <the OfferingArn from the request>` — e.g. `Not found: arn:aws:mediaconnect:us-west-2:offering:80246698`, where only the ARN is run-specific and the request value is reflected back into the error body.
Why: a client or operator matching MediaConnect's refusal text cannot recognise the message, cannot distinguish 'no such offering in this Region' from a resolvable-but-missing resource, and sees arbitrary caller-controlled input echoed in an error body. Note this is distinct from the resolved issue 20261029T221313Z-mediaconnect-read-paths-return-emulator-authored-content-a.md, which covered the same echo pattern for DescribeFlow and the ListOfferings catalog, not DescribeOffering.
Fix: the DescribeOffering handler's not-found path (services/service-com-amazonaws-mediaconnect-mediaconnect/src/ops/describe_offering.rs) and the shared NotFoundException message construction — emit the fixed `Not found: Offering not found` body for an unlisted offering id rather than formatting the request's ARN into the message.
Traces: mediaconnect.describe-offering-unlisted-arn-rejected.

## Evidence
Replay report: mediaconnect 22/41 passed (54%), 19 failed; 9 of those failures are deferred to the two OWNED issues named above.

Cause 1 — nine checks, each failing on the first endpoint/router-output call:
  request: mc.register_source_endpoint(Configuration={'Standard': {'Name': <name>, 'SourceNetworkingConfiguration': {'Public': {'SourceAllowRules': [{'Cidr': <cidr>}]}}, 'ProtocolConfiguration': {'Rtp': {'DestinationIngestPort': 5000, 'ForwardErrorCorrectionState': 'DISABLED'}}}}, Description=..., Tags=...)
  expected: HTTP 201 with SourceEndpoint (Arn, Id, SourceType STANDARD, RegistrationState REGISTERING -> REGISTERED)
  actual:   botocore.exceptions.ClientError: An error occurred (ValidationException) when calling the RegisterSourceEndpoint operation: union 'SourceEndpointConfiguration' had no member set

  request: mc.register_source_endpoint(Configuration={'RouterOutput': {'RouterOutputArn': <router output arn>}}, Tags=...)
  actual:   same ValidationException: union 'SourceEndpointConfiguration' had no member set

  request: mc.register_destination_endpoint(Configuration={'Standard': {'Name': <name>, 'ProtocolConfiguration': {'Rist': {'DestinationAddress': <addr>, 'DestinationIngestPort': 6000}}, ...}}, ...)  /  Configuration={'RouterInput': {'RouterInputArn': <arn>}}
  expected: HTTP 201 with DestinationEndpoint (DestinationType STANDARD, Configuration.Standard.Protocol RIST, DestinationNetworkingType PUBLIC)
  actual:   An error occurred (ValidationException) when calling the RegisterDestinationEndpoint operation: union 'DestinationEndpointConfiguration' had no member set

  request: mc.create_router_output(Name=<name>, Configuration={'SourceEndpoint': {'EndpointLifecycleManagement': 'UNMANAGED', 'DestinationTransitEncryption': {'Automatic': {}}}}, MaximumBitrate=10000000, RoutingScope='REGIONAL', Tier='OUTPUT_20', Tags=...)
  expected: HTTP 201 with RouterOutput (State CREATING -> STANDBY)
  actual:   An error occurred (ValidationException) when calling the CreateRouterOutput operation: union 'RouterOutputConfiguration' had no member set

Cause 2 — mediaconnect.describe-offering-unlisted-arn-rejected (mismatch):
  request: mc.describe_offering(OfferingArn=<a listed offering ARN with its numeric offering id incremented to an id the Region does not list>)
  expected: ('NotFoundException', 'Not found: Offering not found')   [whole message is fixed text]
  actual:   ('NotFoundException', 'Not found: arn:aws:mediaconnect:us-west-2:offering:80246698')   [envelope + the ARN taken from the request]
  AssertionError: DescribeOffering of an unlisted offering id gave ('NotFoundException', 'Not found: arn:aws:mediaconnect:us-west-2:offering:80246698')
  (The ARN quoted is this run's value; the requirement is that no request value appears in the message.)

## Steps to Reproduce
Boot the emulator and run the behavioral suite (run_behavioral_suite), or exercise each cause directly with a botocore `mediaconnect` client pointed at the emulator endpoint:

Cause 1:
(a) mc.register_source_endpoint(Configuration={'Standard': {'Name': 'src1', 'SourceNetworkingConfiguration': {'Public': {'SourceAllowRules': [{'Cidr': '0.0.0.0/0'}]}}, 'ProtocolConfiguration': {'Rtp': {'DestinationIngestPort': 5000, 'ForwardErrorCorrectionState': 'DISABLED'}}}}) -> observe 400 ValidationException "union 'SourceEndpointConfiguration' had no member set" instead of 201.
(b) mc.register_destination_endpoint(Configuration={'Standard': {'Name': 'dst1', 'ProtocolConfiguration': {'Rist': {'DestinationAddress': '198.51.100.20', 'DestinationIngestPort': 6000}}}}) -> 400 ValidationException "union 'DestinationEndpointConfiguration' had no member set".
(c) mc.create_router_output(Name='out1', Configuration={'SourceEndpoint': {'EndpointLifecycleManagement': 'UNMANAGED', 'DestinationTransitEncryption': {'Automatic': {}}}}, MaximumBitrate=10000000, RoutingScope='REGIONAL', Tier='OUTPUT_20') -> 400 ValidationException "union 'RouterOutputConfiguration' had no member set".

Cause 2: arn = sorted(o['OfferingArn'] for o in mc.list_offerings(MaxResults=1000)['Offerings'])[0]; take its trailing numeric offering id, increment it until the ARN is not in the listing, then mc.describe_offering(OfferingArn=<that unlisted ARN>) -> compare Error.Message to 'Not found: Offering not found'; the emulator answers 'Not found: <the ARN you passed>'.
