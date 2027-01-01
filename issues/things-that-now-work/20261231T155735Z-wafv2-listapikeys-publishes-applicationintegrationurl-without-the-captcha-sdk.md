Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-api-key-lifecycle
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-api-key-lifecycle wafv2-delete-apikey-nonexistent-rejected wafv2-list-api-keys-unissued-next-marker-rejected
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|ListAPIKeys|2xx->2xx|$.ApplicationIntegrationURL
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 2fe63b2f9be7265213be954233d87b7e4ffca68f

# wafv2 ListAPIKeys publishes ApplicationIntegrationURL without the CAPTCHA-SDK host grammar

> _Note: this issue was identified against the code base at commit `2fe63b2f9be7265213be954233d87b7e4ffca68f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAPIKeys

## Description
One cause. Cause 1 of 1: ListAPIKeys answers 200 but renders ApplicationIntegrationURL as nothing but the emulator's own serving authority plus one id segment, dropping the AWS CAPTCHA integration-URL grammar.

AWS: Smithy (services/service-com-amazonaws-wafv2-awswaf-20190729): ListAPIKeys -> ListAPIKeysResponse.ApplicationIntegrationURL, target OutputUrl, documented as "The CAPTCHA application integration URL, for use in your JavaScript implementation." The model places no length/pattern constraint on the member, so the URL grammar is recorded behavior only: on success (HTTP 200) WAF publishes an https URL whose authority is <integration-hex>.<region>.captcha-sdk.<domain> and whose path is a single /<integration-hex>/ segment, the same hex appearing as the leading host label and as the path segment, with a trailing slash. Fixed parts of the form: the literal label `captcha-sdk`, the region label, the single path segment and the trailing slash. Variable parts: the minted integration hex (host label and path segment) and the registrable domain, which is the serving environment's own. The recorded response for this step is `https://d1bdd7b0ad06.us-west-2.captcha-sdk.awswaf.com/d1bdd7b0ad06/` — the host, the id and the suffix in that one recording are values, not requirements; only the label structure is.

Emulator: ListAPIKeys answers 200 with ApplicationIntegrationURL of the form `https://<host>:<port>/<hex>/` (this run: `https://127.0.0.1:40979/aa730e0b0523/`) — the bare data-listener authority, with no integration-hex host label, no region label and no `captcha-sdk` label, and the id appearing only in the path. The specific host, port and minted id are environmental and are NOT the finding; the absent `<hex>.<region>.captcha-sdk.` labels are, and they are absent in every environment.

Why: a client that does what this member exists for cannot tell which CAPTCHA SDK endpoint it was handed. Anything that parses the published URL to derive the integration id, to read the region, or to pin/allow-list the SDK host gets a value matching no AWS form, while ListAPIKeys still reports success — so the breakage surfaces only later, when the JavaScript integration tries to load the CAPTCHA API from the advertised host.

Fix: the ListAPIKeys handler's response construction, specifically the shared application-integration-URL builder it calls — compose host labels `<integration-hex>.<region>.captcha-sdk.` in front of the emulator's own serving domain and keep the single `/<integration-hex>/` path segment, so the emulator can still serve the URL it publishes while the published form matches AWS's.

Related but not covering this: open issue 20261230T104807Z-wafv2-2-causes-applicationintegrationurl-is-published-as-the.md describes the same builder from the BEHAVIORAL corpus (Issue-Corpus: simparity-behavioral-aws-v1) and carries no wire replay key, so it does not gate this fixture step; open issue 20261227T125036Z-wafv2-publishes-applicationintegrationurl-on-the-public-captcha-sdk.md (referenced there) requires the authority be one the emulator actually serves. Both constraints can be satisfied at once by composing the AWS labels in front of the emulator's own domain. Name them in the fix; do not close them with this one.

Traces: wafv2-api-key-lifecycle#task#2 (representative), plus the same cluster at wafv2-delete-apikey-nonexistent-rejected#task#1, wafv2-delete-apikey-nonexistent-rejected#task#3 and wafv2-list-api-keys-unissued-next-marker-rejected#task#2.

## Evidence
Wire corpus simparity-wire-aws-v1, 1036 steps replayed, 1002 passed. Divergence cluster service=wafv2|ListAPIKeys|status=200->200|keys=$.ApplicationIntegrationURL, verdict mismatch, 4 affected steps, no stub_path and no owning open issue (owned_by empty).

Representative: fixture wafv2-api-key-lifecycle, step task#2.
  Expected status 200, actual status 200 (status matches).
  $.ApplicationIntegrationURL: resource_not_identified
    expected 'https://d1bdd7b0ad06.us-west-2.captcha-sdk.awswaf.com/d1bdd7b0ad06/'
    actual   'https://127.0.0.1:40979/aa730e0b0523/'
  The divergence is structural: the expected value carries three host labels before the registrable domain (<hex>, <region>, captcha-sdk) and repeats the hex in the path; the actual value carries none of them. The differing host, port and hex id are per-environment values and are not asserted as such.

Other members of the same cluster: wafv2-delete-apikey-nonexistent-rejected#task#1, wafv2-delete-apikey-nonexistent-rejected#task#3, wafv2-list-api-keys-unissued-next-marker-rejected#task#2 — every ListAPIKeys success in the corpus publishes the bare-authority form, so this reproduces on any ListAPIKeys call that returns the member.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. CreateAPIKey(Scope=REGIONAL, TokenDomains=["<some>.example.com"]) so an API key exists in the scope.
3. ListAPIKeys(Scope=REGIONAL) and read ApplicationIntegrationURL from the 200 response.
   Observed: `https://<host>:<port>/<hex>/` — the emulator's data-listener authority with a single path id.
   Expected: an https URL matching `https://<hex>.<region>.captcha-sdk.<domain>/<hex>/`, the same hex in the leading host label and the path segment, <region> the request's scope region, and <domain> the emulator's own serving domain.
4. Re-replay fixture wafv2-api-key-lifecycle step task#2 (and the cluster members wafv2-delete-apikey-nonexistent-rejected#task#1, wafv2-delete-apikey-nonexistent-rejected#task#3, wafv2-list-api-keys-unissued-next-marker-rejected#task#2) to confirm the fix.
