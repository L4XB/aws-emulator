Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime
Issue-Key: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime|run#29|AssertionError|assert got == want, f"an unmapped path on the custom domain answered {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: cdbd9ca9281abf719ce2c7cff156083b5a742b08

# acm__apigateway: the Missing Authentication Token gateway response served on a custom domain for an unmapped base path omits its trailing newline

> _Note: this issue was identified against the code base at commit `cdbd9ca9281abf719ce2c7cff156083b5a742b08`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutGatewayResponse

## Description
Cause 1 of 1: a request to a REST custom domain whose path matches no base-path mapping is answered with the MISSING_AUTHENTICATION_TOKEN gateway response, but the body is served without its terminating newline.
AWS: recorded behavior only for the body bytes (the Smithy model covers the gateway-response surface — PutGatewayResponse.responseType targets GatewayResponseType, whose values include MISSING_AUTHENTICATION_TOKEN, statusCode constrained ^[1-5]\\d\\d$ — but not the default body bytes). The recording shows that an unmapped path on a custom domain is answered 403 with header x-amzn-ErrorType: MissingAuthenticationTokenException and body '{"message":"Missing Authentication Token"}\\n': the JSON object is fixed text with no variable part, and it is terminated by exactly one LF.
Emulator: the same request is answered 403 with the same x-amzn-ErrorType but a body with no trailing LF. Replay output: 'an unmapped path on the custom domain answered (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}'), expected (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}\\n')'.
Why: a client that compares the body byte-for-byte, hashes it, or reads Content-Length / $context.responseLength sees one byte fewer than AWS serves, so any fixture pinned to the AWS body fails and a length-sensitive consumer (an access-log responseLength assertion, a checksum, a proxy that buffers on Content-Length) is off by one. The status and ErrorType are already correct, which makes the divergence easy to miss until a byte-exact comparison is made.
Fix: the gateway-response serializer on the custom-domain leg of the execute-api invoke path in the apigateway crate — the same renderer must terminate every default GatewayResponseType body with a single LF, whether the request arrives on the execute-api host or on a custom domain, and the reported body length must count it. This is the same defect as Cause 1 of the apigateway issue filed in this same sweep (the default MISSING_AUTHENTICATION_TOKEN body missing its newline on the execute-api host); it is filed separately because this check is reported under the acm__apigateway service heading, and the two should be closed together if one renderer serves both hosts.
Traces: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime.

## Evidence
Check acm__apigateway.rest-custom-domain-base-path-routing-at-runtime
  AssertionError: an unmapped path on the custom domain answered (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}'), expected (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}\n')
  Expected (real AWS): status 403, x-amzn-ErrorType: MissingAuthenticationTokenException, body '{"message":"Missing Authentication Token"}' + LF (43 bytes)
  Actual (emulator):   status 403, x-amzn-ErrorType: MissingAuthenticationTokenException, body '{"message":"Missing Authentication Token"}' (42 bytes)
  Difference: the single trailing LF only; status and error type match.

## Steps to Reproduce
1. Import an ACM certificate for a domain name and CreateDomainName for a REGIONAL REST custom domain using it.
2. CreateRestApi (REGIONAL) with a MOCK-backed resource, CreateDeployment + CreateStage, and CreateBasePathMapping for one base path on the custom domain.
3. Issue a GET against the custom domain on a path that matches no base-path mapping.
4. AWS answers 403, x-amzn-ErrorType: MissingAuthenticationTokenException, body '{"message":"Missing Authentication Token"}' terminated by a single LF. The emulator answers the same status and header with the LF omitted.
