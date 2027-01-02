Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-api-key-lifecycle
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-api-key-lifecycle wafv2-delete-apikey-nonexistent-rejected wafv2-list-api-keys-limit-and-marker-length-edges wafv2-list-api-keys-unissued-next-marker-rejected wafv2-challenge-javascript-sdk-injection-accepted-and-read-back
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|ListAPIKeys|2xx->2xx|$.ApplicationIntegrationURL
Issue-Key: wafv2|GetWebACL|2xx->2xx|$.ApplicationIntegrationURL
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 5035167102e3ad5e3b936a7a6ca143b8dc403f1a

# wafv2 integration URLs announce an unresolvable *.localhost host the emulator does not serve

> _Note: this issue was identified against the code base at commit `5035167102e3ad5e3b936a7a6ca143b8dc403f1a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAPIKeys

## Description
Two net-new causes in one component: the shared wafv2 application-integration-URL builder. Both members that publish a WAF client-application integration URL now carry the correct AWS LABEL STRUCTURE (`<hex>.<region>.captcha-sdk.` / `<hex>.<region>.sdk.`) but compose it in front of the single reserved label `localhost`, producing an authority such as `<hex>.<region>.captcha-sdk.localhost:<port>`. `localhost` is a reserved single-label name; a multi-label name ending in `.localhost` is not resolvable by a normal resolver and is NOT the authority the emulator's data listener is reached on (the listener answers on the loopback address/port the replay reached it on). So the emulator announces an address other than the one it is reached on and the published URL cannot be fetched by any client that follows it. The specific host, port and minted ids in a run are environmental and are NOT the finding; the unresolvable, non-self-served authority is, and it reproduces in every environment. Related open issue 20261230T104807Z-wafv2-2-causes-applicationintegrationurl-is-published-as-the.md asks for the label structure that is now present, and does not cover this: name it in the fix, do not close it with this one. The earlier resolved issues on this member (20261227T125036Z, 20261231T155735Z) are resolved and cover nothing here.

Cause 1 of 2: ListAPIKeys.ApplicationIntegrationURL is published on `<hex>.<region>.captcha-sdk.localhost:<port>`.
AWS: Smithy: ListAPIKeysResponse.ApplicationIntegrationURL - "The CAPTCHA application integration URL, for use in your JavaScript implementation." The model constrains neither host nor path, so the grammar is recorded behavior only: status 200 with an https URL whose authority is `<integration-hex>.<region>.captcha-sdk.<domain>` and whose path is the single segment `/<integration-hex>/`, from which the client loads the CAPTCHA JavaScript API (waf-js-captcha-api). Fixed parts of the form: the literal label `captcha-sdk`, the region label, the trailing slash; variable parts: the minted integration hex (appearing as both the leading host label and the path segment) and the registrable domain, which in an emulator must be a domain the emulator itself answers on.
Emulator: answers 200 and publishes `ApplicationIntegrationURL` of the form `https://<hex>.<region>.captcha-sdk.localhost:<port>/<hex>/` - the labels are right, the domain suffix is the bare reserved name `localhost`, which names no host the emulator serves and does not resolve. Replay verdict: host_not_own on `$.ApplicationIntegrationURL`.
Why: a client doing exactly what the member exists for - loading the CAPTCHA SDK from the advertised URL - gets a DNS failure, while ListAPIKeys still reports success; any consumer that pins or resolves the SDK host is handed a dead address.
Fix: the ListAPIKeys handler's response construction, specifically the shared application-integration-URL builder it calls - the domain suffix it appends after the `<hex>.<region>.captcha-sdk.` labels must be the emulator's own serving authority (the host:port the data listener is reached on), not the literal `localhost`.
Traces: wafv2-api-key-lifecycle#task#2 (cluster also covers wafv2-delete-apikey-nonexistent-rejected#task#1, #task#3, wafv2-list-api-keys-limit-and-marker-length-edges#task#3, wafv2-list-api-keys-unissued-next-marker-rejected#task#2).

Cause 2 of 2: GetWebACL.ApplicationIntegrationURL is published on `<hex>.<region>.sdk.localhost:<port>`.
AWS: Smithy: GetWebACLResponse.ApplicationIntegrationURL - "The URL to use in SDK integrations with Amazon Web Services managed rule groups... This is only populated if you are using a rule group in your web ACL that integrates with your applications in this way." Grammar is recorded behavior only: status 200 with an https URL whose authority is `<hex>.<region>.sdk.<domain>` - host label `sdk`, not `captcha-sdk` - and whose path carries two id segments, from which the client loads the intelligent-threat SDK (waf-js-challenge-api / waf-application-integration). Fixed parts: the literal label `sdk`, the region label, the two path segments and the trailing slash; variable parts: the ids and the serving domain.
Emulator: answers 200 after ChallengeJavaScriptSdkInjection is configured and publishes `https://<hex>.<region>.sdk.localhost:<port>/<hex>/<hex>/` - again the reserved `localhost` as the domain suffix, an authority the emulator does not serve. Replay verdict: host_not_own on `$.ApplicationIntegrationURL` (the fixture asserts the member is shaped, not its literal value, and the host check is what fails).
Why: the step's whole purpose is that the ACL opts into the SDK integration and the caller then fetches the SDK from the advertised URL; the advertised URL resolves nowhere, so the integration is unusable even though GetWebACL reports it as configured.
Fix: the same shared integration-URL builder, consumed by the GetWebACL handler's response construction - keep the `sdk` grammar and two-segment path, but anchor it on the emulator's own reachable authority.
Hypothesis (not a separate cause, not asserted by replay): the leading hex label is identical (`aa730e0b0523`) across two unrelated fixtures, resources and listeners, which suggests the integration id is a fixed constant rather than minted per API key / web ACL.
Traces: wafv2-challenge-javascript-sdk-injection-accepted-and-read-back#task#2.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 1036 steps, 1000 passed, 36 mismatched, score 96.5%; 9 divergence clusters, all wafv2, of which these two are the only ones neither stub-blocked nor owned by an open issue.

Cause 1 - ListAPIKeys, fixture wafv2-api-key-lifecycle step task#2, expected 200 / actual 200:
  $.ApplicationIntegrationURL: host_not_own
  expected 'https://d1bdd7b0ad06.us-west-2.captcha-sdk.awswaf.com/d1bdd7b0ad06/'
  got      'https://aa730e0b0523.us-west-2.captcha-sdk.localhost:39203/aa730e0b0523/'
  The recorded host's registrable domain (awswaf.com) and the run's port are environmental and are not the requirement; the requirement is that the labels `<hex>.<region>.captcha-sdk.` sit in front of an authority the emulator actually answers on. `...captcha-sdk.localhost` is neither AWS's domain nor the emulator's own - it resolves for nobody. Cluster affected_count 5.

Cause 2 - GetWebACL, fixture wafv2-challenge-javascript-sdk-injection-accepted-and-read-back step task#2, expected 200 / actual 200:
  $.ApplicationIntegrationURL: host_not_own
  expected '<shaped-not-asserted>'
  got      'https://aa730e0b0523.us-east-1.sdk.localhost:36095/aa730e0b0523/aa730e0b0523/'
  Cluster affected_count 1.

No status code or error code diverges in either cause (both 200); the divergence is the announced authority in the body.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it; note the host:port the data listener is actually reached on.
2. Cause 1: CreateAPIKey(Scope=REGIONAL, TokenDomains=["<some>.example.com"]), then ListAPIKeys(Scope=REGIONAL) and read ApplicationIntegrationURL. Observed: https://<hex>.<region>.captcha-sdk.localhost:<port>/<hex>/ - resolve that host, it fails, and it is not the listener's authority. Expected: the same labels anchored on an authority the emulator serves, so the URL is fetchable.
3. Cause 2: CreateWebACL(Scope=REGIONAL) then UpdateWebACL adding ChallengeConfig/ChallengeJavaScriptSdkInjection (or a TARGETED Bot Control managed rule group), then GetWebACL and read ApplicationIntegrationURL. Observed: https://<hex>.<region>.sdk.localhost:<port>/<hex>/<hex>/ - same unresolvable suffix.
4. Re-replay wafv2-api-key-lifecycle#task#2 and wafv2-challenge-javascript-sdk-injection-accepted-and-read-back#task#2 to confirm both causes are closed.
