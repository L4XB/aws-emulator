Issue-Source: trace-sweep-divergence
Issue-Trace: appsync-datasource-function-resolver-pipeline
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appsync-datasource-function-resolver-pipeline appsync-source-api-association-auto-merge-reconfigure
Issue-Shape-Id: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Key: appsync|CreateGraphqlApi|2xx->2xx|$.graphqlApi.uris.GRAPHQL
Issue-Key: appsync|CreateGraphqlApi|2xx->2xx|$.graphqlApi.uris.REALTIME
Issue-Commit: 2655e8b2dee2bf07b45b4964b47b7f1f82f9b15c

# AppSync CreateGraphqlApi announces GRAPHQL/REALTIME uris on endpoints the emulator does not serve

> _Note: this issue was identified against the code base at commit `2655e8b2dee2bf07b45b4964b47b7f1f82f9b15c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGraphqlApi

## Description
The GraphqlApi returned by CreateGraphqlApi carries a `uris` map whose GRAPHQL and REALTIME values point at endpoints that are not the endpoint the emulator is reached on, so the API a client just created cannot be addressed. 1 net-new cause, in the CreateGraphqlApi handler's endpoint construction.

Cause 1 of 1 — the uris map announces an address other than the one the emulator serves.

AWS: recorded behavior only. The Smithy model constrains the shape but not the value: GraphqlApi.uris is a MapOfStringToString documented only as "<p>The URIs.</p>", and CreateGraphqlApi (POST /v1/apis, success 200) returns `{graphqlApi: GraphqlApi}` — the model states no format for the entries. What the recording shows is a uris map with exactly the two keys GRAPHQL and REALTIME, each bound as a fixture variable ({{uris_graphql}} and {{uris_realtime}}) rather than a literal — i.e. the corpus treats the host and port as environment-specific and requires only that each key be present and resolve to the endpoint that serves the API. On real AWS these are the per-api GraphQL and realtime (wss) endpoints of the api that was just created, and both are reachable addresses of the service that answered the create.

Emulator: both entries are emitted as absolute URLs on loopback ports the emulator does not serve: $.graphqlApi.uris.GRAPHQL is 'https://127.0.0.1:<port-A>/graphql' and $.graphqlApi.uris.REALTIME is 'wss://127.0.0.1:<port-B>/graphql', where port-A and port-B are each different from the data listener the replay reached the emulator on (the replay's own emulator_detail records the single accepting data listener). Neither value's variable binding resolves, so the step mismatches on both keys at status 200->200. The scheme/key pairing is right (https for GRAPHQL, wss for REALTIME); it is the authority that is wrong.

Note the exact host, port and api id in the recording are per-run values and are NOT the requirement — the requirement is that each uris entry name the authority on which the emulator actually accepts requests, so that the announced endpoint is reachable and the two keys stay consistent across CreateGraphqlApi and later GetGraphqlApi/ListGraphqlApis reads of the same api.

Why: a client's normal flow is to create the API and then execute queries and open subscriptions against the GRAPHQL and REALTIME uris the create returned. Because the emulator advertises authorities it is not listening on, every such client fails to connect to an API the control plane reported as successfully created — a connection failure, not a modelled error, so there is nothing for the client to branch on. Any test or SDK wrapper that derives its data-plane endpoint from the create response is broken even though the create returned 200.

Hypothesis: the endpoint values are composed from separately-allocated or default ports rather than from the listener the request arrived on.

Fix: the CreateGraphqlApi handler's endpoint construction (and the shared GraphqlApi serializer it feeds, so GetGraphqlApi and ListGraphqlApis agree) must build both uris entries from the emulator's actual serving authority instead of independently chosen ports.

Traces: appsync-datasource-function-resolver-pipeline#task#1, appsync-source-api-association-auto-merge-reconfigure#setup#2.

Related open issues that do NOT cover this: "AppSync ApiCache: refusal wording, encryption flags and applied update state all diverge" (20261029T200818Z) owns the ApiCache replay keys only and carries no CreateGraphqlApi/uris key.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. Summary: 1044 steps, 1034 passed, 10 mismatched, 4 divergence clusters, score 99.0%, emulator_up true (/__admin/health 200, one accepting data listener).

Divergence cluster service=appsync|CreateGraphqlApi|status=200->200|keys=$.graphqlApi.uris.GRAPHQL,$.graphqlApi.uris.REALTIME (affected_count 2):

appsync-datasource-function-resolver-pipeline#task#1 CreateGraphqlApi, expected status 200, actual status 200:
  $.graphqlApi.uris.REALTIME: value_mismatch (expected '{{uris_realtime}}', got 'wss://127.0.0.1:44133/graphql')
  $.graphqlApi.uris.GRAPHQL:  value_mismatch (expected '{{uris_graphql}}', got 'https://127.0.0.1:40457/graphql')

Also affected (same cause): appsync-source-api-association-auto-merge-reconfigure#setup#2.

The expected values are unresolved fixture variables, so the corpus does not pin a literal host/port; the mismatch is that the emitted authorities (ports 44133 and 40457 in this run) are not the authority the emulator accepts requests on, so the variable binding cannot resolve. The specific port numbers above are this run's values only.

The other three appsync clusters in this replay (CreateApiCache/GetApiCache/UpdateApiCache encryption flags and status) are owned_by 20261029T200818Z-appsync-apicache-refusal-wording-encryption-flags-and-applied.md and are deliberately not re-filed here.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it; note the authority (host:port) of the data listener that accepts requests.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Inspect fixture appsync-datasource-function-resolver-pipeline, step task#1 (and appsync-source-api-association-auto-merge-reconfigure, step setup#2): both mismatch on $.graphqlApi.uris.GRAPHQL and $.graphqlApi.uris.REALTIME at status 200.
4. By hand: POST /v1/apis (CreateGraphqlApi) with a name and authenticationType, then read graphqlApi.uris from the 200 response. The GRAPHQL and REALTIME authorities differ from each other and from the authority the request was just served on.
5. Attempt an HTTP request to the returned GRAPHQL uri and a websocket connection to the returned REALTIME uri: neither authority is being served.
6. Call GetGraphqlApi for the same apiId and confirm whether the uris it reports agree with the create response.
