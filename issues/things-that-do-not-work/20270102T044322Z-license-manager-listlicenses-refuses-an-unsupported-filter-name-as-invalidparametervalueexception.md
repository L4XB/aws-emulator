Issue-Source: trace-sweep-divergence
Issue-Trace: license-manager-license-listed-by-arn-and-sku-filter
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: license-manager-license-listed-by-arn-and-sku-filter
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager|ListLicenses|4xx->4xx|$.Message
Issue-Key: license-manager|ListLicenses|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: ad54e6eabe858ae8229f6b95162683bf91b602ee

# ListLicenses refuses an unsupported filter name as InvalidParameterValueException instead of ValidationException

> _Note: this issue was identified against the code base at commit `ad54e6eabe858ae8229f6b95162683bf91b602ee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListLicenses

## Description
Single cause (Cause 1 of 1): ListLicenses answers the wrong error shape AND the wrong message text when a request's `Filters` entry names a filter the operation does not support.

AWS: `ListLicenses` accepts exactly four filter names — `Beneficiary`, `ProductSKU`, `Fingerprint`, `Status` (Smithy: ListLicensesRequest.Filters documentation enumerates those four and no others). A name outside that set is refused with HTTP 400 and the modeled error `ValidationException` (Smithy: ListLicenses errors include `ValidationException`, errorKind client, httpError 400 — "The provided input is not valid. Try your request again."). Recorded behavior only for the wording: the refusal's `Message` is `"<filter> is not a supported filter."`, whose FIXED text is the trailing " is not a supported filter." and whose single VARIABLE part is the rejected filter name taken from the request's `Filter.Name`, rendered LOWER-CASED by the service (a request naming `LicenseName` is refused with `licensename is not a supported filter.`). The lower-casing is part of how AWS renders the value, not part of the request.

Emulator: the same request is refused 400, but with `__type` = `InvalidParameterValueException` and `Message` = `LicenseName is not a supported filter.` — i.e. the wrong modeled error shape, and the filter name echoed back in the request's own casing rather than lower-cased. The status and the sentence's fixed text are right; the error code and the rendering of the variable part are not.

Why: a client that catches `ValidationException` (the error AWS models and returns for a malformed filter name) never matches the emulator's `InvalidParameterValueException`, so the refusal escapes as an unhandled/unknown error instead of being handled as input validation. Code that asserts or logs on the returned message likewise sees a differently-cased filter token than AWS produces, so message-based assertions and golden comparisons diverge.

Fix: the filter-name validation in the ListLicenses handler. `scoped_filters` in `services/service-com-amazonaws-licensemanager-awslicensemanager/src/ops/list_licenses.rs` routes the unsupported-name refusal through the local `invalid_parameter` helper, which always constructs `InvalidParameterValueException`; this one violation class must construct `ValidationException` instead. The shared message builder `crate::state::unsupported_filter_message` must lower-case the filter name it interpolates rather than echoing `Filter.Name` verbatim. Other violation classes in this handler (page size, ARN selection, filter value count, Status catalog) are NOT in scope and keep their current error shape — only the unsupported-filter-name class is wrong here.

No open issue covers this: the existing license-manager issues cover CreateLicense validity-constraint wording, tagging not-found wording, Validity UTC re-rendering and version history, none of which touch ListLicenses filter validation.

Traces: license-manager-license-listed-by-arn-and-sku-filter#task#5 (single-member cluster, divergence_key service=license-manager|ListLicenses|status=400->400|keys=$.Message,$.__type); handler citation services/service-com-amazonaws-licensemanager-awslicensemanager/src/ops/list_licenses.rs lines 251-255 (name check) and 299-304 (`invalid_parameter` builds InvalidParameterValueException).

## Evidence
Fixture license-manager-license-listed-by-arn-and-sku-filter, step task#5, operation ListLicenses.
Expected status 400, actual status 400 (status matches).
  $.__type: expected 'ValidationException', actual 'InvalidParameterValueException'
  $.Message: expected 'licensename is not a supported filter.', actual 'LicenseName is not a supported filter.'
Fixed text of the message: " is not a supported filter."
Variable part: the rejected filter name from the request's Filter.Name, lower-cased by AWS ('licensename'); the emulator substitutes it verbatim ('LicenseName').
Smithy (services/service-com-amazonaws-licensemanager-awslicensemanager/smithy-model/com-amazonaws-licensemanager-awslicensemanager.json): ListLicenses errors = AccessDeniedException(401), AuthorizationException(403), InvalidParameterValueException(400), RateLimitExceededException(429), ServerInternalException(500), ValidationException(400). ListLicensesRequest.Filters documents the supported filters as Beneficiary, ProductSKU, Fingerprint, Status.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture 'license-manager-license-listed-by-arn-and-sku-filter'.
2. At step task#5 the fixture calls ListLicenses with a Filters entry whose Name is not one of Beneficiary/ProductSKU/Fingerprint/Status (here 'LicenseName').
3. Observe the 400 response body: __type is 'InvalidParameterValueException' and Message is 'LicenseName is not a supported filter.'
4. AWS answers 400 with __type 'ValidationException' and Message 'licensename is not a supported filter.' (the filter name lower-cased).
