Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime
Issue-Key: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime|run#29|AssertionError|assert got == want, f"an unmapped path on the custom domain answered {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: f3a6f41d428450193b5969617bbb32766a905c1f

# acm__apigateway: the custom-domain MISSING_AUTHENTICATION_TOKEN gateway-response body is served without the terminating newline AWS sends

> _Note: this issue was identified against the code base at commit `f3a6f41d428450193b5969617bbb32766a905c1f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutGatewayResponse

## Description
Cause 1 of 1: on a REGIONAL REST custom domain, a request to a base path the domain has no mapping for is refused with the right status and error type but with a body that is one byte short of AWS's — the terminating newline is missing.

AWS: a request to an unmapped base path on an API Gateway custom domain is refused by the built-in MISSING_AUTHENTICATION_TOKEN gateway response (Smithy: com.amazonaws.apigateway#GatewayResponseType enum includes MISSING_AUTHENTICATION_TOKEN, one of the built-in types PutGatewayResponse can customize). The answer is HTTP 403 with x-amzn-ErrorType: MissingAuthenticationTokenException and, per the recorded behavior for this path, the body `{"message":"Missing Authentication Token"}` followed by a single 0x0A line terminator. The whole document is FIXED text for this response type — `{"message":` plus the literal message `Missing Authentication Token` plus the terminating LF; there is no variable part at all in the body (the only per-request values on this answer live in headers, e.g. x-amzn-RequestId), so no value from this or any other recording belongs in it.

Emulator: the status (403) and the error type (MissingAuthenticationTokenException) are correct, and the JSON text matches, but the 0x0A terminator is not emitted: the body read back is `'{"message":"Missing Authentication Token"}'` (41 bytes) where AWS sends `'{"message":"Missing Authentication Token"}\n'` (42 bytes). The replayed check compares the (status, x-amzn-ErrorType, body) triple and diverges only on that byte.

Why: a client that byte-compares the refusal document, hashes it, or checks Content-Length against the document AWS serves sees 41 bytes where AWS sends 42, and any equality test on the custom domain's refusal body fails. Because the same answer is what a customized gateway response replaces, a caller also cannot tell an uncustomized default from one customized to strip the terminator.

Regression note: this is the same byte, on the same custom-domain path, that the resolved issues 20261219T194101Z-acm-apigateway-the-missing-authentication-token-gateway-response.md and 20261225T001426Z-acm-apigateway-the-custom-domain-missing-authentication-token.md each claimed to fix — the terminator is absent again. Do NOT fix it by flipping a global flag: the still-open 20261225T090926Z-apigateway-lambda-logs-the-default-missing-authentication-token.md reports the OPPOSITE direction (a trailing newline AWS does not send) for the no-matching-resource refusal on a plain execute-api stage, so the terminator is per-path and the custom-domain invoke path must be corrected on its own.

Fix: the custom-domain leg of the data-plane gateway-response serializer for uncustomized built-in response types — it must emit this response type's default body exactly as AWS does for that path, terminator included, rather than sharing a body constant with the execute-api stage path.

Traces: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime.

## Evidence
acm__apigateway.rest-custom-domain-base-path-routing-at-runtime, check_acm__apigateway_rest_custom_domain_base_path_routing_at_runtime.py line 248:
  assert got == want, f"an unmapped path on the custom domain answered {got!r}, expected {want!r}"
  AssertionError: an unmapped path on the custom domain answered (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}'), expected (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}\n')

Expected (AWS):     403, x-amzn-ErrorType MissingAuthenticationTokenException, body `{"message":"Missing Authentication Token"}\n`  (42 bytes, trailing LF)
Actual (emulator):  403, x-amzn-ErrorType MissingAuthenticationTokenException, body `{"message":"Missing Authentication Token"}`    (41 bytes, no terminator)
Status and error type both matched; the sole divergence is the missing 0x0A.

## Steps to Reproduce
1. ImportCertificate an RSA-2048 certificate/key for the domain name, then apigateway CreateDomainName for a REGIONAL endpoint using it.
2. CreateRestApi (endpointConfiguration types=[REGIONAL]) with a MOCK GET resource, CreateDeployment to a stage, and CreateBasePathMapping binding one base path to that stage.
3. Over TLS to the custom domain, GET a base path that has NO mapping.
4. Read the 403 response body byte-for-byte: the emulator returns `{"message":"Missing Authentication Token"}` with no line terminator; AWS returns the same document followed by a single 0x0A.
