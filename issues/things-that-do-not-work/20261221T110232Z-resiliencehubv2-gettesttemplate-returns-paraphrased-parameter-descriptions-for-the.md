Issue-Source: trace-sweep-divergence
Issue-Trace: resiliencehubv2-catalog-get-test-template
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resiliencehubv2-catalog-get-test-template
Issue-Shape-Id: com.amazonaws.resiliencehubv2#NGRHServiceCore
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="dependencies"].description
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="destinationRegion"].description
Issue-Key: resiliencehubv2|GetTestTemplate|2xx->2xx|$.testTemplate.parameters[name="isolatedRegion"].description
Issue-Finder-Service: com.amazonaws.resiliencehubv2#NGRHServiceCore
Issue-Trace-Services: com.amazonaws.resiliencehubv2#NGRHServiceCore
Issue-Commit: bd5a1a11d0c6b9057fbb98c645162119c0a621cc

# resiliencehubv2 GetTestTemplate returns paraphrased parameter descriptions for the recommended cross-Region test template

> _Note: this issue was identified against the code base at commit `bd5a1a11d0c6b9057fbb98c645162119c0a621cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTestTemplate

## Description
GetTestTemplate serves the AWS-managed (recommended) test-template catalog. For the cross-Region isolation template, the emulator returns parameter `description` strings that are paraphrases of the catalog text AWS serves, so the whole `$.testTemplate.parameters[*].description` set diverges while the HTTP status, envelope and every other field match.

Cause 1 of 1: $.testTemplate.parameters[name="isolatedRegion"].description, $.testTemplate.parameters[name="destinationRegion"].description and $.testTemplate.parameters[name="dependencies"].description carry rewritten text (fixture resiliencehubv2-catalog-get-test-template, step task#3).

AWS: Smithy: GetTestTemplate -> GetTestTemplateResponse.testTemplate (required) -> TestTemplate.parameters : TestTemplateParameterList; the model documents the member only as "The parameters the test template accepts." and places no constraint on the description text, so the exact strings are recorded behavior only. The recording shows AWS serving, for the recommended cross-Region test template: isolatedRegion = "Choose the Region to test for independent operation.", destinationRegion = "Choose the Region to block connectivity to.", dependencies = "DNS domain names in the other Region to block. Auto-populated from dependency discovery if enabled." These are fixed catalog strings keyed by the template's parameter name - they contain no request- or state-derived values at all, so every character is part of the requirement and nothing in them is a per-run value.

Emulator: answers 200 with the same shape but substitutes its own wording for all three: isolatedRegion = "Choose the Region in your service to isolate during the test.", destinationRegion = "Choose the Region to block connectivity to during the test.", dependencies = "DNS domain names for cross-Region dependencies to block. Auto-populated from dependency discovery if enabled."

Why: the recommended-template catalog is AWS-owned content, not account state, so clients treat it as stable: console and CLI surfaces render these descriptions verbatim as parameter help, documentation and UI snapshot tests assert on them, and localization/catalog-diff tooling keys off the exact text. Against the emulator each of those sees help text that no real account ever returns, and any equality assertion on the recommended catalog fails even though the client is behaving correctly.

Fix: the resiliencehubv2 recommended test-template catalog seed data backing GetTestTemplate (the static template definitions the handler reads, not the handler's serialization path, which is already correct) - the three parameter description strings must be stored exactly as AWS serves them.

Traces: resiliencehubv2-catalog-get-test-template#task#3 (verdict mismatch, expected 200 / actual 200, three value_mismatch keys under $.testTemplate.parameters). Related but NOT covering this: open issue 20261113T163326Z-resiliencehubv2-tagresource-empty-response-omits-the-content-length.md is a different operation and a header defect.

## Evidence
Fixture resiliencehubv2-catalog-get-test-template, step task#3 (GET /v2/get-test-template). Expected status 200, actual status 200; divergence is in the body:

$.testTemplate.parameters[name="isolatedRegion"].description
  expected: 'Choose the Region to test for independent operation.'
  actual:   'Choose the Region in your service to isolate during the test.'
$.testTemplate.parameters[name="destinationRegion"].description
  expected: 'Choose the Region to block connectivity to.'
  actual:   'Choose the Region to block connectivity to during the test.'
$.testTemplate.parameters[name="dependencies"].description
  expected: 'DNS domain names in the other Region to block. Auto-populated from dependency discovery if enabled.'
  actual:   'DNS domain names for cross-Region dependencies to block. Auto-populated from dependency discovery if enabled.'

All three expected strings are fixed catalog text with no variable parts. No other field of the response diverged.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture resiliencehubv2-catalog-get-test-template, step task#3: GET /v2/get-test-template?testTemplateArn=<ARN of the AWS-recommended cross-Region isolation test template> with sigv4 for resiliencehubv2.
3. Compare $.testTemplate.parameters[*].description in the 200 response against the recorded response. The isolatedRegion, destinationRegion and dependencies descriptions come back paraphrased rather than byte-identical to the recorded catalog text.
