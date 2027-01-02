Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime
Issue-Key: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime|run#34|AssertionError|assert (served[0], served[1]["api"], served[1]["domainName"]) == (200, "A", host), (
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: fc3d10a8bb9f152220ac4c4ddc4fc93274f5f712

# apigateway execute-api data plane: $context.domainName is rendered as the listener authority including the port (and $context.domainPrefix from it), not the request's host name

> _Note: this issue was identified against the code base at commit `fc3d10a8bb9f152220ac4c4ddc4fc93274f5f712`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke (execute-api stage request / mapping-template $context resolution)

## Description
Cause 1 of 1 — the REST execute-api data plane resolves $context.domainName to the request authority *with* its port, so every mapping template that renders $context.domainName (and $context.domainPrefix, which is derived from it) emits a host:port authority instead of a host name. Failing check: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime.

AWS: recorded behavior only — $context.domainName and $context.domainPrefix are mapping-template context variables, not members of any Smithy shape, so the API model (smithy_query on apigateway finds no such member) says nothing about them. AWS documents $context.domainName as "the full domain name used to invoke the API" — i.e. the host the request was addressed to, with no port component, and $context.domainPrefix as the first label of that name. For a request to a stage's own execute-api address the value is therefore the execute-api host (on AWS, <api-id>.execute-api.<region>.amazonaws.com, whose first label is the API id); for a request to a custom domain it is the custom domain name. The requirement is relational, not a literal value: $context.domainName MUST equal the host of the address the request was sent to, and $context.domainPrefix MUST equal that host's first label. The same check's earlier custom-domain legs pass, so the divergence is confined to the execute-api address.

Emulator: a MOCK integration response template of {"api": "A", "domainName": "$context.domainName", "domainPrefix": "$context.domainPrefix", "path": "$context.path", "resourcePath": "$context.resourcePath", "stage": "$context.stage"}, invoked with GET <stage-url>/x on the API's own published execute-api address, is served 200 with domainName set to the listener authority including the port (replay shows '127.0.0.1:34341' where the published address's host is '127.0.0.1') and domainPrefix set to the first dot-separated piece of that authority ('127'). $context.path ('/live/x'), $context.resourcePath ('/x') and $context.stage ('live') are correct. Note the concrete host and port are this environment's published address and are NOT the requirement — the defect is that the port is appended to the host at all, and that domainPrefix is computed from the port-bearing authority.

Why: a client that templates $context.domainName to build a self-referential URL, a redirect Location, a CORS origin, or a signed callback gets an authority with a duplicated/own port glued onto a host name, and any template that keys off $context.domainPrefix (a very common way to tell tenants or API ids apart) gets a truncated fragment of the address rather than the first label of the host. Responses that look correct against AWS are silently malformed here, and request-context assertions written against AWS fail.

Fix: the request-context builder for the REST execute-api data plane — where the incoming Host header (or the resolved invoke address) is turned into the $context.domainName/$context.domainPrefix values consumed by integration/mapping-template rendering. It must strip the port from the authority before assigning domainName, and derive domainPrefix as the first label of that port-free host (for a custom-domain request it is already correct, so the execute-api path is where the authority is copied verbatim).

Related but not covering this: 20261113T182955Z-apigateway-listportals-summaries-publish-a-host-port-portal.md, 20261228T181810Z-apigateway-portal-reads-and-updates-publish-a-host.md and 20261231T162802Z-apigateway-createportal-publishes-a-host-port-portaldefaultdomainname-instead.md are host:port divergences in *control-plane portal* fields, and 20261222T091855Z-acm-apigateway-the-regional-rest-custom-domain-still.md is the custom domain never reaching a verdict; none of them concerns the $context.* variables the execute-api data plane renders, which this check does reach and grade.

## Evidence
Check acm__apigateway.rest-custom-domain-base-path-routing-at-runtime, final (twin) leg:

  stage_url = ctx.api_url(api_a, 'live')    # the API's own published execute-api address
  reply = requests.get(f'{stage_url}/x')
  host = urlsplit(stage_url).hostname       # host of the published address, no port
  assert (reply.status_code, reply.json()['api'], reply.json()['domainName']) == (200, 'A', host)

Expected (AWS): domainName == the host of the address the request was sent to (no port); domainPrefix == that host's first label (on AWS, the API id of the execute-api host).

Actual (emulator): AssertionError: the execute-api address must report its own host as $context.domainName, got (200, {'api': 'A', 'domainName': '127.0.0.1:34341', 'domainPrefix': '127', 'path': '/live/x', 'resourcePath': '/x', 'stage': 'live'})

Status 200 and the routing itself are correct; domainName carries the ':<port>' suffix of the listener authority and domainPrefix is derived from that same port-bearing authority. The host and port shown are this run's published address — the invariant, not those values, is what must hold.

## Steps to Reproduce
1. Create a REGIONAL REST API with a resource GET /x whose MOCK integration response template renders {"api":"A","domainName":"$context.domainName","domainPrefix":"$context.domainPrefix","path":"$context.path","resourcePath":"$context.resourcePath","stage":"$context.stage"}.
2. Deploy it to stage 'live'.
3. GET <published execute-api stage URL>/x (the API's own address, no custom domain involved).
4. Observe the rendered body: domainName is the request authority including ':<port>' and domainPrefix is the first dot-separated piece of that authority, instead of the address's host name and that host's first label.
5. Replay: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime (its earlier custom-domain legs pass; the execute-api twin at the end fails).
