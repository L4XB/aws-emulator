Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatchomni.domain-rename-moves-its-custom-endpoint-url-only
Issue-Shape-Id: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Key: cloudwatchomni.domain-rename-moves-its-custom-endpoint-url-only|run#6|AssertionError|assert id_label == domain_id, f"the domain endpoint's first label is {id_label!r}, expected the domain id"
Issue-Commit: b89589ffac6946f7db8c95b3d6656938370cc28c

# cloudwatchomni Domain endpoint URLs carry the identity in the PATH on a bare serving authority, so domainEndpointUrl's leftmost host label is not the domain id

> _Note: this issue was identified against the code base at commit `b89589ffac6946f7db8c95b3d6656938370cc28c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
Cause 1 of 1: every answer that carries a `Domain` (CreateDomain, GetDomain, UpdateDomain — they all return through one projection) publishes `domain.domainEndpointUrl` and each `domain.customEndpointUrls` entry with the domain identity as a PATH segment under a reserved emulator namespace on the bare authority the request arrived on, instead of as the LEFTMOST HOST LABEL of the endpoint hostname. Failing check: cloudwatchomni.domain-rename-moves-its-custom-endpoint-url-only.

  AWS: Smithy com.amazonaws.cloudwatchomni#CreateDomain takes `name` (String, required, @length 3..63, @pattern ^[a-z0-9]+(-[a-z0-9]+)*$) and `identityProviders` (IdentityProviderList, required, @length 1..2, @uniqueItems), plus optional identityProviderConfiguration/tags/clientToken (@idempotencyToken), and returns the required output member `domain` (com.amazonaws.cloudwatchomni#Domain). On Domain: `domainEndpointUrl` is a REQUIRED String documented "The HTTPS endpoint URL for accessing the domain"; `customEndpointUrls` is a StringList documented "Additional endpoint URLs derived from the domain name"; `domainId` is required with @pattern ^d-[0-9a-z]{1,25}$ and `name` is @length 3..63 @pattern ^[a-z0-9]+(-[a-z0-9]+)*$ — each identity is already exactly one DNS label's worth of characters. The model fixes no hostname, so the URL SHAPE is recorded behavior only: the recording shows an https URL whose hostname's leftmost label is the domain id, each customEndpointUrls entry's leftmost label is the domain name, both over ONE shared host suffix, and NO identity in the path. UpdateDomain(name=…) moves the name-derived endpoint only: the id endpoint, the ARN and createdAt are unchanged. The concrete suffix, port, generated domain id and generated name are per-environment values and are NOT the requirement; the requirement is the pairing — identity as leftmost label over a single shared suffix.

  Emulator: the call succeeds with HTTP 200 (no error code, no error message — the divergence is purely in the member), but `domain.domainEndpointUrl` is composed as `https://<serving-authority>/_aws/cloudwatch-omni/domain/<domainId>` and `domain.customEndpointUrls[0]` as `https://<serving-authority>/_aws/cloudwatch-omni/domain-name/<name>`. Splitting the hostname on the first '.' therefore yields a fragment of the serving authority rather than the identity: the replayed check reports `AssertionError: the domain endpoint's first label is '127', expected the domain id` (the emulator was reached at a loopback address literal in this run; '127' is a per-run artefact of that address, the defect is that the host carries no identity label at all in any environment where the authority is a bare address). The rename half of the check is never reached.

  Why: both members are documented as addresses a client OPENS, not opaque labels. A browser or deep-link flow dials them, a probe fetches them, a TLS or virtual-host matcher pins the leftmost host label, and a client recovers which domain an endpoint belongs to by reading that label, or derives the name endpoint from the domain name. Against this emulator every one of those reads part of the serving host as the domain identity (or finds no identity in the host at all), so endpoint-derived routing, per-domain host matching and name-derived endpoint construction are all wrong even though the API returns 200, and a client that persists the create response stores a URL form that cannot be reproduced against real CloudWatch Omni.

  Fix: the shared Domain endpoint projection in the cloudwatchomni service crate's state module — the helpers that mint the two members and the single `Domain` projection every create/read/update answer passes through — must compose each member with the identity as the leftmost host label (domainId for domainEndpointUrl, name for each customEndpointUrls entry) over one shared suffix the emulator actually answers on; the inverse host/path reader and the route that serves those addresses must move with the shape so what is advertised stays what is answered.

  Related filings (neither covers this behavioral check): open issue 20261127T011040Z-cloudwatchomni-createdomain-announces-domainendpointurl-with-the-domain-identity.md carries the WIRE replay key for the same shape on fixture cloudwatchomni-domain-and-space-singleton-lifecycle#task#2 and no behavioral check key; the suite marked this check neither ALREADY FILED nor OWNED. Fixed issues 20261122T221118Z / 20261126T111800Z (identity in the path) and 20261201T145112Z / 20261206T165358Z (announced on a zone the emulator does not answer on) show the two halves of this requirement have been traded against each other; the behavior is live again in this checkout.

  Traces: behavioral check cloudwatchomni.domain-rename-moves-its-custom-endpoint-url-only (CreateDomain, then GetDomain after UpdateDomain).

## Evidence
Behavioral suite simparity-behavioral-aws-v1, check `cloudwatchomni.domain-rename-moves-its-custom-endpoint-url-only`, verdict mismatch.

Replay detail:
  File "check_cloudwatchomni_domain_rename_moves_its_custom_endpoint_url_only.py", line 86, in run
    assert id_label == domain_id, f"the domain endpoint's first label is {id_label!r}, expected the domain id"
  AssertionError: the domain endpoint's first label is '127', expected the domain id

Expected (AWS): CreateDomain 200 with `urlsplit(domain.domainEndpointUrl).hostname.partition('.') == (domain.domainId, <shared-suffix>)`, scheme https, exactly one customEndpointUrls entry whose own first label is `domain.name` over the SAME suffix, and no identity segment in the path. After UpdateDomain(domainId, name=<new name>), GetDomain returns the custom endpoint relabelled to the new name over the same suffix while domainEndpointUrl, domainArn and createdAt are byte-identical to the create.

Actual (emulator): 200, with `domain.domainEndpointUrl` = `https://<serving-authority>/_aws/cloudwatch-omni/domain/<domainId>` and `domain.customEndpointUrls[0]` = `https://<serving-authority>/_aws/cloudwatch-omni/domain-name/<name>`. The hostname is the bare serving authority, so its first label is a fragment of that authority ('127' in this run, from a loopback literal) and the identity is only a path segment. No error code or message is involved; the status is the expected 200. The literal host/port and the generated id and name are per-run values, not part of the requirement.

Smithy cited (services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json): CreateDomain input name (required, @length 3..63, @pattern ^[a-z0-9]+(-[a-z0-9]+)*$), identityProviders (required, @length 1..2, @uniqueItems), clientToken (@idempotencyToken); output domain (Domain, required); UpdateDomain input domainId (required, @pattern ^d-[0-9a-z]{1,25}$), name (optional, same constraints); GetDomain output domain (Domain, required). Domain.domainEndpointUrl (String, required, "The HTTPS endpoint URL for accessing the domain"), Domain.customEndpointUrls (StringList, "Additional endpoint URLs derived from the domain name"), Domain.domainId (required, @pattern ^d-[0-9a-z]{1,25}$), Domain.name (@length 3..63, @pattern ^[a-z0-9]+(-[a-z0-9]+)*$). The hostname itself is not modeled — recorded behavior only.

Emulator source (file/line citations only): services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/src/state/domain_endpoint.rs:3-53 (module docs declaring the path-carried identity for a bare address), :69-74 DOMAIN_BY_ID_SEGMENT / DOMAIN_BY_NAME_SEGMENT, :84-89 domain_endpoint_path, :98-103 domain_name_endpoint_path, :123-125 announced_endpoint_base, :152-171 announced_endpoint_host / authority_names_a_host (the IP-literal branch that drops the label), :177-183 announced_endpoint_url, :188-190 domain_endpoint_url, :199-205 custom_endpoint_urls, :216-225 announced_domain (the one projection every Domain answer returns through); services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/src/ops/create_domain.rs:225-229 where CreateDomain fills the two members and :198-200 where the idempotent replay re-announces them.

## Steps to Reproduce
1. Boot the emulator from this checkout and run the behavioral suite.
2. Replay check `cloudwatchomni.domain-rename-moves-its-custom-endpoint-url-only`, i.e.: CreateDomain(name=<a name matching ^[a-z0-9]+(-[a-z0-9]+)*$>, identityProviders=['IAM']).
3. Split the 200 body's `domain.domainEndpointUrl` hostname on the first '.': the leftmost label is a fragment of the serving authority (e.g. '127' for a loopback literal), not `domain.domainId`, and the id appears only as the last path segment under `/_aws/cloudwatch-omni/domain/`.
4. Same for `domain.customEndpointUrls[0]`: its path is `/_aws/cloudwatch-omni/domain-name/<name>` and its hostname carries no domain-name label.
5. UpdateDomain(domainId=<id>, name=<new name>) then GetDomain(domainId=<id>): the custom endpoint must be relabelled to the new name over the same host suffix while domainEndpointUrl, domainArn and createdAt are unchanged.
6. Expected: both members are https URLs whose leftmost host label is the identity (domainId for domainEndpointUrl, name for each customEndpointUrls entry) over ONE shared suffix the emulator answers on, with no identity in the path.
7. Re-replay check cloudwatchomni.domain-rename-moves-its-custom-endpoint-url-only after the fix.
