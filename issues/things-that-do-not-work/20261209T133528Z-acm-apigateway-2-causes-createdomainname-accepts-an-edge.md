Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigateway.edge-domain-name-rejects-certificate-outside-us-east-1 acm__apigateway.rest-custom-domain-base-path-routing-at-runtime
Issue-Key: acm__apigateway.edge-domain-name-rejects-certificate-outside-us-east-1|run#12|AssertionError|assert refused == want, f"an EDGE domain with a {cert_region} certificate got {refused!r}"
Issue-Key: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime|_https_get#20|PublishedUrlRejected|url = urlsplit(ctx.endpoint_url(gateway_host))
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# acm__apigateway: 2 causes — CreateDomainName accepts an EDGE certificate outside us-east-1, and a custom domain's base-path routing is unreachable because the published endpoint host is not served

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomainName

## Description
TWO net-new causes on the API Gateway custom-domain surface exercised with ACM. Both must be closed before this issue is submitted; each cause names its own failing checks.

Cause 1 of 2: CreateDomainName creates an EDGE (edge-optimized) domain whose certificateArn lives outside us-east-1 instead of refusing it.
AWS: Smithy CreateDomainName — POST /domainnames, success code 201, input domainName (required), certificateArn, regionalCertificateArn, endpointConfiguration; modeled errors BadRequestException 400, ConflictException 409, LimitExceededException/TooManyRequestsException 429, NotFoundException 404, UnauthorizedException 401. An edge-optimized domain is served through CloudFront, which reads certificates only from us-east-1, so a certificateArn in any other Region is refused 400 BadRequestException. Message: fixed text "Invalid certificate ARN: " + the certificateArn taken from the request + ". Certificate must be in 'us-east-1'." (the ARN is a request value; the sentence and the Region name are the fixed parts). No domain name is created, so a following GetDomainName answers 404 NotFoundException.
Emulator: the call succeeds — the check recorded no refusal at all (refused is None) for an EDGE domain pointed at a us-west-2 certificate, and the domain enters state.
Why: a client (or IaC template) that points an edge-optimized domain at a same-Region certificate gets a working domain on the emulator and a hard 400 on real AWS; the us-east-1 certificate rule is exactly the constraint this call exists to enforce, and losing it means the emulator cannot be used to validate custom-domain templates.
Fix: the CreateDomainName handler's certificate validation (and the equivalent path in UpdateDomainName) — when the endpointConfiguration types include EDGE, resolve certificateArn's Region and refuse anything other than us-east-1 with the BadRequestException above before committing the domain.
Traces: acm__apigateway.edge-domain-name-rejects-certificate-outside-us-east-1.

Cause 2 of 2: a REST custom domain's runtime base-path routing cannot be exercised because the address the emulator publishes for the domain is not an address the emulator serves.
AWS: recorded behavior only — a custom domain name created with CreateDomainName plus a BasePathMapping is reachable at the domain name itself, and the host the service publishes for it (distributionDomainName / regionalDomainName) is a name a client can actually connect to, where the base path selects the mapped API and stage.
Emulator: publishes endpoint_url https://d-<id>.execute-api.<region>.localhost for the domain. The replay refuses it (simparity.published.PublishedUrlRejected: "its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener"), so no request can be sent and base-path routing is unobservable.
Why: every client of a custom domain dials the published host. Announcing a host the emulator does not answer on makes the whole custom-domain feature unusable from a customer's point of view — the domain exists in state but nothing can reach it.
Fix: the custom-domain read/serialize path that composes the published domain address, plus the front door's host routing, so the published value is an address the emulator serves (its own host:port, or a per-resource listener) and base-path mappings dispatch on it. Related but NOT covering: open issue 20261209T020246Z-apigateway-custom-domain-and-portal-responses-publish-unroutable.md reports the same family for the apigateway heading; this check is reported under acm__apigateway with no owner.
Traces: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime.

## Evidence
Behavioral suite: 1305/1472 passed; both checks below are listed under '### acm__apigateway' with no 'ALREADY FILED' and no 'OWNED by' marker.

Cause 1 — [mismatch] acm__apigateway.edge-domain-name-rejects-certificate-outside-us-east-1:
  assert refused == want -> AssertionError: "an EDGE domain with a us-west-2 certificate got None"
  want = (400, 'BadRequestException', "Invalid certificate ARN: <cert-arn>. Certificate must be in 'us-east-1'.")
  got  = no exception; CreateDomainName returned success and the domain was created (the check then expects GetDomainName -> NotFoundException).
  The certificate ARN and the domain name in the recording are per-run values and are not part of the requirement; the status 400, the code BadRequestException and the sentence are.

Cause 2 — [mismatch] acm__apigateway.rest-custom-domain-base-path-routing-at-runtime:
  simparity.published.PublishedUrlRejected: endpoint_url was given https://d-41f6nkutzb.execute-api.us-west-2.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:42469/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener.
  The d-<id> label, host and port are per-run values; the requirement is that the published host is one the emulator answers on.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite().
2. Cause 1: import a certificate into ACM in a Region other than us-east-1, then CreateDomainName(domainName=<name>, certificateArn=<that ARN>, endpointConfiguration={types:[EDGE]}). Expect 400 BadRequestException "Invalid certificate ARN: <arn>. Certificate must be in 'us-east-1'." and GetDomainName -> 404 NotFoundException; actual: the create succeeds and the domain exists.
3. Cause 2: create a REGIONAL custom domain with an ISSUED certificate, add a BasePathMapping to a deployed REST stage, read the domain back and dial the published domain address. Expect the published host to be reachable and the base path to select the mapped API/stage; actual: the published host is d-<id>.execute-api.<region>.localhost, which the emulator does not serve, so no request can be made.
