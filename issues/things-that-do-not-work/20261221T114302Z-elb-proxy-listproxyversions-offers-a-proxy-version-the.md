Issue-Source: trace-sweep-divergence
Issue-Trace: elb-proxy-internal-proxy-tag-round-trip
Issue-Step: setup#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elb-proxy-internal-proxy-tag-round-trip
Issue-Shape-Id: com.amazonaws.elbproxy#ELBProxy
Issue-Key: elb-proxy|ListProxyVersions|2xx->2xx|$.items[*]
Issue-Finder-Service: com.amazonaws.elbproxy#ELBProxy
Issue-Trace-Services: com.amazonaws.elbproxy#ELBProxy
Issue-Commit: 84326091a8e57a74999eaf5ae57e716a56bff983

# elb-proxy ListProxyVersions offers a proxy version the service does not publish

> _Note: this issue was identified against the code base at commit `84326091a8e57a74999eaf5ae57e716a56bff983`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListProxyVersions

## Description
Cause 1 of 1: ListProxyVersions returns one more ProxyVersionSummary than the service offers for the requested proxy type.

AWS: recorded behavior only — the Smithy model documents ListProxyVersions as "Lists the available proxy versions" and models the output as ListProxyVersionsResponse.items (ProxyVersionSummaryList, required) of ProxyVersionSummary{type: ProxyType (one of: envoy), required; version: ProxyVersion, pattern ^\d+\.\d+$, required}, plus an optional nextToken (NextToken, len 1..1024); maxResults is bounded @range 50..100, so a single page always carries the whole catalogue. The model states no catalogue contents, so the set of offered versions is established by the recording: for type=envoy the recorded response carries EXACTLY ONE summary (items has length 1), with HTTP 200 and no nextToken. The number and identity of the offered versions is the requirement here; the concrete version string in any one recording is a value, not part of the contract.

Emulator: answers HTTP 200 (status matches) but with TWO summaries for type=envoy — items[1] is an extra element the recorded response does not have. Replay detail: "$.items[1]: extra (expected None, got {'type': 'envoy', 'version': '1.41'})". The offered catalogue is a hardcoded constant in the handler rather than a read of what the service publishes, and it carries one entry more than the service offers; both entries are reported because the modeled maxResults floor (50) is larger than the catalogue, so no page boundary hides the extra one.

Why: a client that enumerates available proxy versions to choose one — the documented purpose of this read, since these are "the versions a caller may name when it creates a proxy or updates the version of one" — is handed a version the service does not offer. Picking it and passing it to CreateProxy / an update-version call succeeds against the emulator and is refused by AWS, so the emulator validates a configuration that cannot be deployed. Any client asserting on the length of items, or snapshotting the version catalogue, also disagrees with AWS.

Fix: the operation's state/catalogue — the hardcoded offered-version table the ListProxyVersions handler pages over must contain exactly the versions the service publishes for each ProxyType, and no synthesized extras. The pagination, ordering and nextToken logic are not implicated: only the contents of the catalogue the handler pages. No other open elb-proxy issue covers this operation (the open elb-proxy issues cover CreateProxy addressability validation, CreateProxy address families / dnsName, and the AssociateCertificate / GetProxyAttributes / ListCertificateAssociations / TagResource stubs).

Traces: fixture elb-proxy-internal-proxy-tag-round-trip, step setup#8 (ListProxyVersions, expected 200 / actual 200, body mismatch at $.items[1]).

## Evidence
Fixture elb-proxy-internal-proxy-tag-round-trip, step setup#8, operation ListProxyVersions, verdict mismatch.
Expected status: 200. Actual status: 200.
Body divergence (divergence_key service=elb-proxy|ListProxyVersions|status=200->200|keys=$.items[1]):
  $.items[1]: extra (expected None, got {'type': 'envoy', 'version': '1.41'})
Expected: items is a 1-element ProxyVersionSummaryList for type=envoy, no nextToken.
Actual:   items is a 2-element list; the second element is an offered version absent from the recorded catalogue.
Source: services/service-com-amazonaws-elbproxy-elbproxy/src/ops/list_proxy_versions.rs — the handler pages over the constant PROXY_VERSIONS (line 243), which holds two (type, version) pairs for "envoy"; versions_page() (lines 184-204) filters only by type, so every entry of that table is reported.
Model: smithy_query(query="operation", operation="ListProxyVersions") — output items: ProxyVersionSummaryList required, nextToken NextToken len 1..1024; input maxResults @range 50..100, type: ProxyType required; errors ValidationException (400), InternalServerException (500), ThrottlingException (429). smithy_query(query="shape", shape="ProxyType") — values: ["envoy"].

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture elb-proxy-internal-proxy-tag-round-trip reaches step setup#8, which calls ListProxyVersions with type=envoy (no nextToken, maxResults unset).
3. Compare the response body to the recording: the emulator answers 200 with items of length 2, while the recorded AWS response answers 200 with items of length 1 for the same request.
4. Equivalently, call ListProxyVersions with type=envoy directly against the emulator's data listener and count items: it returns one summary more than the service publishes.
