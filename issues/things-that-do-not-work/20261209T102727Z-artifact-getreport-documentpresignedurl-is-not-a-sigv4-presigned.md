Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: artifact.report-download-requires-signature
Issue-Shape-Id: com.amazonaws.artifact#Artifact
Issue-Key: artifact.report-download-requires-signature|_strip_query_signature#8|AssertionError|assert len(pairs) - len(kept) == 1, (
Issue-Commit: ae4cf013b972e56d09d6ce5d20f2d54091f00478

# artifact GetReport documentPresignedUrl is not a SigV4 presigned URL: no X-Amz-* query parameters, and the document plane never answers S3's AuthorizationQueryParametersError (1 cause)

> _Note: this issue was identified against the code base at commit `ae4cf013b972e56d09d6ce5d20f2d54091f00478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetReport

## Description
Cause 1 of 1: the `documentPresignedUrl` AWS Artifact returns from GetReport (and the sibling term/export document URLs built the same way) is not a SigV4 query-presigned S3 URL at all, and the endpoint it points at therefore implements none of the presigned-query refusal class. Failing check: artifact.report-download-requires-signature.

AWS: Smithy: GetReport (GET /v1/report/get) -> GetReportResponse$documentPresignedUrl (String, len 1..10240), documented as "Presigned S3 url to access the report content". A SigV4 query-presigned S3 GET URL carries the six query parameters S3 requires for query-string authentication version 4 — X-Amz-Algorithm, X-Amz-Credential, X-Amz-Date, X-Amz-Expires, X-Amz-SignedHeaders and X-Amz-Signature — and S3 refuses a request that omits any one of them with HTTP 400 and the XML error code AuthorizationQueryParametersError, message (entirely fixed text, no variable parts): "Query-string authentication version 4 requires the X-Amz-Algorithm, X-Amz-Credential, X-Amz-Signature, X-Amz-Date, X-Amz-SignedHeaders, and X-Amz-Expires parameters." With the parameters intact the GET serves HTTP 200 and the report document (a PDF, first bytes %PDF-). The 400/AuthorizationQueryParametersError pairing is S3's documented query-auth behavior; the Artifact model says nothing beyond the member's "Presigned S3 url" wording, so the shape of the URL is the modeled requirement and the refusal status/code/message is recorded S3 behavior.

Emulator: GetTermForReport mints a termToken and GetReport answers 200 with a URL of the form https://<caller-reached-host>/v1/report/download/report/<reportId>/v<n>/<object>?termToken=<token> — one single query pair, `termToken`, and no X-Amz-* parameter of any kind. The check's signature-stripping step found 0 `X-Amz-Signature` pairs in the returned URL (AssertionError: "expected exactly one X-Amz-Signature pair in the documentPresignedUrl, found 0"), so the negative case (400 AuthorizationQueryParametersError for a signature-stripped presigned GET) and the positive control (200 + %PDF- body for the intact URL) were never reached. The emulator's own comments state this is deliberate: the URL builder attaches no signature and substitutes an opaque `termToken` query parameter as the download authorisation.

Why: a client relying on AWS's behavior gets three things wrong. (1) Anything that parses the URL as a presigned S3 URL — to read its expiry (X-Amz-Expires/X-Amz-Date), its credential scope/region, or to re-sign or re-host it — finds no such parameters and either errors or silently treats the URL as unauthenticated. (2) Tamper-detection is absent: mutating or deleting the authorisation parameters is not refused with S3's 400 AuthorizationQueryParametersError, so a security test that asserts a stripped/altered presigned URL is rejected passes against the emulator for the wrong reason, or fails outright as here. (3) The URL has no expiry at all, so code that re-fetches after the presign window expects 403 AccessDenied/ExpiredToken and instead keeps succeeding.

Fix: the report/term/export document URL construction in this service's state (the `report_document_url` -> `document_url` -> `tokened_document_url` chain, and `inquiry_export_url` built on the same helper) must emit a SigV4 query-presigned URL carrying all six X-Amz-* parameters, and the document data plane in this crate's service module (the handler serving the DOCUMENT_PATH_PREFIX / EXPORT_DOCUMENT_PATH_PREFIX paths) must verify that query signature and serialize S3's XML error envelope — HTTP 400, <Code>AuthorizationQueryParametersError</Code> with the fixed message above — when any required query-auth parameter is absent, while still serving 200 with the stored document bytes and its Content-Type when the signature is intact.

Traces: artifact.report-download-requires-signature (the only example; it is the GetTermForReport -> GetReport -> GET document flow over a PASSTHROUGH/PUBLISHED catalog report).

## Evidence
Check artifact.report-download-requires-signature, verdict mismatch.

Expected (AWS): GetReport.documentPresignedUrl is an https SigV4 query-presigned S3 GET URL containing exactly one X-Amz-Signature pair alongside X-Amz-Algorithm, X-Amz-Credential, X-Amz-Date, X-Amz-Expires and X-Amz-SignedHeaders. A GET of that URL with only the X-Amz-Signature pair removed (every other byte unchanged) -> HTTP 400, <Code>AuthorizationQueryParametersError</Code>, <Message>Query-string authentication version 4 requires the X-Amz-Algorithm, X-Amz-Credential, X-Amz-Signature, X-Amz-Date, X-Amz-SignedHeaders, and X-Amz-Expires parameters.</Message>. The intact URL -> HTTP 200 with a body starting %PDF-.

Actual (emulator): the returned URL is https://<host>/v1/report/download/report/<reportId>/v<n>/<object>?termToken=<token> — a single query pair and no X-Amz-* parameters. The replay failed in the check's URL surgery:
  File "check_artifact_report_download_requires_signature.py", line 62, in run
    unsigned = _strip_query_signature(url)
  File "check_artifact_report_download_requires_signature.py", line 113, in _strip_query_signature
  AssertionError: expected exactly one X-Amz-Signature pair in the documentPresignedUrl, found 0
Because the URL carries no signature, neither the 400/AuthorizationQueryParametersError refusal nor the 200/%PDF- positive control was exercised.

Source confirming it is by construction (file/line citations only): services/service-com-amazonaws-artifact-artifact/src/ops/get_report.rs:231-238 returns `crate::state::report_document_url(...)`; services/service-com-amazonaws-artifact-artifact/src/state.rs:2370-2386 (`report_document_url`), :2276-2290 (`document_url`, whose doc comment at :2274 states "NO SigV4 signature is attached"), :2294 (`TERM_TOKEN_PARAM = "termToken"`), :2309-2312 (`tokened_document_url` formats `https://{host}{path}?{parameter}={token}`). The same helper backs :2414-2426 (`inquiry_export_url`, doc at :2406 repeating that no SigV4 signature is attached) and :2429-2438 (`term_document_url`).

## Steps to Reproduce
1. Call artifact ListReports (maxResults=100, paging on nextToken) and pick a report with acceptanceType=PASSTHROUGH, state=PUBLISHED and uploadState absent or COMPLETE.
2. Call GetTermForReport(reportId=<that id>) and keep the returned termToken.
3. Call GetReport(reportId=<that id>, termToken=<termToken>) and read documentPresignedUrl.
4. Split the URL's query string on '&'. Observe there is no X-Amz-Signature pair (nor X-Amz-Algorithm / X-Amz-Credential / X-Amz-Date / X-Amz-Expires / X-Amz-SignedHeaders) — only termToken=<token>. AWS returns a SigV4 query-presigned URL carrying all six.
5. Remove only the X-Amz-Signature pair and GET the URL. Against AWS this is refused HTTP 400 with <Code>AuthorizationQueryParametersError</Code> and the fixed query-auth message; against the emulator there is no such parameter to remove and no such refusal is implemented.
6. GET the unmodified URL: it must answer HTTP 200 with a body beginning %PDF-.
