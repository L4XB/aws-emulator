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
Issue-Commit: 94882af78638ad75a7f163f0d7508e6cf65580ee

# wafv2 ListAPIKeys returns an ApplicationIntegrationURL that is not a CAPTCHA SDK integration URL

> _Note: this issue was identified against the code base at commit `94882af78638ad75a7f163f0d7508e6cf65580ee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAPIKeys

## Description
Cause 1 of 1: ListAPIKeys publishes an ApplicationIntegrationURL whose form is not the CAPTCHA application-integration URL WAF hands out, so the value does not identify a CAPTCHA SDK endpoint at all.

AWS: ListAPIKeys returns ApplicationIntegrationURL (Smithy: ListAPIKeysResponse.ApplicationIntegrationURL, target OutputUrl; documented as "The CAPTCHA application integration URL, for use in your JavaScript implementation"). Beyond the target shape the model constrains nothing further, so the structure below is recorded behavior only, taken from the fixture's recorded 200 response: the URL is of the form

  https://<captcha-domain-id>.<region>.captcha-sdk.awswaf.com/<captcha-domain-id>/

Fixed parts of that template are the https scheme, the host suffix ".captcha-sdk.awswaf.com", the region label in front of it, and the trailing slash. Variable parts, taken from the account/scope being listed and the emulator's own state, are the region and the account's CAPTCHA domain id, which appears TWICE: once as the leading DNS label and again as the single path segment, and the two occurrences are the same value. The recorded response's region "us-west-2" and domain id "d1bdd7b0ad06" are that run's values filling the template; they are not themselves the requirement.

Emulator: the step answers 200 but publishes a bare loopback origin with a port and an unrelated path segment — ApplicationIntegrationURL is "https://127.0.0.1:41239/aa730e0b0523/" in this replay. There is no "captcha-sdk.awswaf.com" host suffix, no region label, and nothing in the authority corresponds to the path segment, so the comparator classified the field resource_not_identified rather than a value mismatch. The defect is the absent URL template, not the particular host, port or id: those are per-environment values.

Why: a client takes this field verbatim and uses it to build the <script src> of the AWS WAF CAPTCHA/challenge JavaScript integration, and derives the CAPTCHA domain id from it. Against the emulator the client gets a URL with no domain id to parse out and no CAPTCHA SDK host, so integration bootstrap code that splits the host on ".captcha-sdk.awswaf.com" or expects the leading label to equal the path segment fails or silently configures an empty domain — a failure mode it never sees against AWS even though the call returned 200.

Fix: the ListAPIKeys handler's response serializer, where ApplicationIntegrationURL is composed. It should render the recorded template from the request's scope/region and the stored CAPTCHA domain id for the account, with the same id used for both the leading label and the path segment, instead of echoing the emulator's own listener origin. The same value is served to GetDecryptedAPIKey/CreateAPIKey callers' integration flows, so the composition belongs in shared state rather than per-handler.

Traces: wafv2-api-key-lifecycle#task#2 (representative); same cluster also at wafv2-delete-apikey-nonexistent-rejected#task#1, wafv2-delete-apikey-nonexistent-rejected#task#3 and wafv2-list-api-keys-unissued-next-marker-rejected#task#2. No open issue covers this field; the nearest open wafv2 API-key issues (20261221T045831Z-wafv2-createapikey-mints-an-apikey-value-whose-published.md, about the APIKey token's published form, and 20261217T011258Z-wafv2-validation-clause-elides-long-apikey-description-and-botcategory.md, about elided validation messages) concern different fields.

## Evidence
Fixture wafv2-api-key-lifecycle, step task#2, operation ListAPIKeys. Expected status 200, actual status 200.

Divergence reported by replay:
  $.ApplicationIntegrationURL: resource_not_identified
    expected 'https://d1bdd7b0ad06.us-west-2.captcha-sdk.awswaf.com/d1bdd7b0ad06/'
    got      'https://127.0.0.1:41239/aa730e0b0523/'

Expected form (fixed text in quotes, variable parts in angle brackets):
  "https://" <captcha-domain-id> "." <region> ".captcha-sdk.awswaf.com/" <captcha-domain-id> "/"
with the two <captcha-domain-id> occurrences identical. In the recording <region>=us-west-2 and <captcha-domain-id>=d1bdd7b0ad06; those are that run's values, not requirements.

Actual form: the emulator's own data-listener origin (scheme + loopback host + port) followed by an unrelated 12-hex-character path segment. The host carries no region label and no ".captcha-sdk.awswaf.com" suffix, and the path segment does not appear in the authority.

Cluster members showing the same field (affected_count 4): wafv2-api-key-lifecycle#task#2, wafv2-delete-apikey-nonexistent-rejected#task#1, wafv2-delete-apikey-nonexistent-rejected#task#3, wafv2-list-api-keys-unissued-next-marker-rejected#task#2. divergence_key: service=wafv2|ListAPIKeys|status=200->200|keys=$.ApplicationIntegrationURL. stub_path and owned_by are both empty, so nothing already covers it.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Inspect fixture wafv2-api-key-lifecycle, step task#2: it issues ListAPIKeys with Scope=REGIONAL after an API key has been created in task#1.
4. The call returns 200, but the ApplicationIntegrationURL member of the response is the emulator's loopback origin plus a path segment (e.g. 'https://127.0.0.1:<port>/<hex>/') rather than the CAPTCHA SDK form 'https://<captcha-domain-id>.<region>.captcha-sdk.awswaf.com/<captcha-domain-id>/' with a single domain id repeated as both the leading DNS label and the path segment.
5. The same field diverges the same way on wafv2-delete-apikey-nonexistent-rejected#task#1 and #task#3 and on wafv2-list-api-keys-unissued-next-marker-rejected#task#2.
