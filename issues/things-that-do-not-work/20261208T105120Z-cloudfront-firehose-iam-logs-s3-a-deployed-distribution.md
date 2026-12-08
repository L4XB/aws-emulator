Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__firehose__iam__logs__s3.standard-logging-v2-joins-s3-and-firehose-deliveries-on-edge-request-id
Issue-Key: cloudfront__firehose__iam__logs__s3.standard-logging-v2-joins-s3-and-firehose-deliveries-on-edge-request-id|_poll_until#64|Timeout|time.sleep(interval_s)
Issue-Commit: e583e5a203fec3f31bb3f6baf53952184cd25de8

# cloudfront__firehose__iam__logs__s3: a Deployed distribution's published edge domain answers nothing, so the standard-logging-v2 S3+Firehose join never reaches a verdict and the check consumes its whole budget

> _Note: this issue was identified against the code base at commit `e583e5a203fec3f31bb3f6baf53952184cd25de8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution

## Description
Cause 1 of 1: the edge address a CloudFront distribution publishes in `Distribution$DomainName` is not an address the emulator answers viewer requests on, so no request through the edge ever returns a response; the check's edge-request stage polls to its deadline and the check is cut at the per-check cap (60.0 s) before the standard-logging-v2 join is ever evaluated. Failing check: cloudfront__firehose__iam__logs__s3.standard-logging-v2-joins-s3-and-firehose-deliveries-on-edge-request-id.

AWS: Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31) `Distribution$DomainName` is the domain name a viewer uses to reach the distribution's content; once `Distribution$Status` is `Deployed`, a GET of an object key through that domain is answered by the edge with the origin's status and the CloudFront response headers `X-Amz-Cf-Id` (a distinct id minted per request) and `X-Cache` (whose first word is the result type and which ends with ` from cloudfront`). For this scenario AWS answers: HTTP 200 / `X-Cache: Miss from cloudfront` for the first fetch of a present key, HTTP 200 / `Hit from cloudfront` for a repeat of the same key under the managed CachingOptimized cache policy, and HTTP 403 / `Error from cloudfront` for an absent key behind an OAC-signed S3 origin whose bucket policy grants only `s3:GetObject` (no `s3:ListBucket`). Each of those three requests then appears, joined on `x-edge-request-id`, in BOTH standard-logging-v2 deliveries (`CreateDelivery` from one `ACCESS_LOGS` delivery source to an S3 destination and to a Firehose (`FH`) destination), each record carrying exactly the configured `recordFields`.

Emulator: every control-plane call in the scenario is served — CreateOriginAccessControl, CreateDistribution, TagResource, Firehose CreateDeliveryStream/DescribeDeliveryStream, and CloudWatch Logs PutDeliverySource / PutDeliveryDestination / CreateDelivery — but a GET against the published `DomainName` (through `ctx.endpoint_route(domain)`) never yields a response carrying `X-Amz-Cf-Id`, so `_request_until_result` keeps polling and the runner cuts the check with `Check timed out after 60.0s`. No HTTP status, error code or error message is produced at the edge at all: the viewer request is answered by nothing on the announced address.

Why: a client that does what the field documents — resolve `DomainName` and fetch content through the edge — gets no answer, so nothing downstream of the edge is observable: cache Miss/Hit result types, the 403-not-404 behaviour of an OAC-only S3 origin, the `X-Amz-Cf-Id` request id, and every access-log consumer (standard logging v2 fan-out to S3 and to Firehose, the `recordFields` projection, and the per-request join across both destinations) are all unreachable. A log pipeline built against the emulator can never be exercised end to end.

Fix: the CloudFront edge data plane — the component that serves viewer requests for a distribution and the component that computes the `DomainName` it announces — must agree: either publish an authority the emulator is actually reached on, or serve the `<id>.cloudfront.net`-form authority it publishes. Downstream, the access-log delivery path must then emit a record per edge request into each delivery's destination.

Related already-open issues, none of which carries this check's replay key: 20261025T174921Z-logs-cloudfront-cloudfront-vended-access-logs-are-never.md (vended access logs never delivered because the edge serves nothing), 20261207T222702Z-acm-cloudfront-iam-lambda-route53-s3-a-deployed--r2.md, 20261126T004507Z-cloudfront-ec2-elbv2-a-vpc-origin-distribution-announces.md and 20261125T173623Z-cloudformation-cloudfront-s3-a-cloudformation-provisioned-distribution-publishes.md. They describe the same unserved-edge root cause for other scenarios; this check is covered by none of them.

Traces: cloudfront__firehose__iam__logs__s3.standard-logging-v2-joins-s3-and-firehose-deliveries-on-edge-request-id — cut in run() at `_request_until_result(base, f"/{key}", route_headers, 200, "Miss", ...)`, which polls `_get(base_url + path, ...)` for a response whose headers contain `x-amz-cf-id`.

## Evidence
Suite: group `cloudfront__firehose__iam__logs__s3` scored 1/2 (50%); this check is the failure and it is not owned by any open issue.

[mismatch] cloudfront__firehose__iam__logs__s3.standard-logging-v2-joins-s3-and-firehose-deliveries-on-edge-request-id
  Error: Check timed out after 60.0s

The stage reached is the edge-request stage, after all control-plane wiring succeeded:
    base, route_headers = ctx.endpoint_route(domain)
    rid, result = _request_until_result(base, f"/{key}", route_headers, 200, "Miss", verify=ctx.http_verify)
where `_request` polls until `r[0] == expect_status and "x-amz-cf-id" in r[1]` and `_get` returns `(None, {})` on any transport failure.

Expected (AWS), for a distribution whose Status is Deployed, per request through `DomainName`:
  - GET /<present-key>  -> HTTP 200, `X-Cache: Miss from cloudfront`, an `X-Amz-Cf-Id` header
  - GET /<same key>     -> HTTP 200, `X-Cache: Hit from cloudfront`, a different `X-Amz-Cf-Id`
  - GET /<absent-key>   -> HTTP 403, `X-Cache: Error from cloudfront` (OAC grants s3:GetObject only, so S3 does not disclose absence with a 404)
  and then a JSON record for each of those three `x-edge-request-id` values in BOTH the S3 destination bucket and the Firehose destination bucket, each record's keys equal exactly to the configured recordFields ["x-edge-request-id","cs-uri-stem","sc-status","x-edge-result-type"], with the two destinations' records for one request identical.
Actual (emulator): no response at all is obtained from the published edge address — no status, no error code, no `X-Amz-Cf-Id` — so the poll never satisfies its predicate and the runner cuts the check at its cap. The 60.0 s cap, the generated bucket/distribution names and the per-run edge host/port are environment values, not the requirement; the requirement is that the announced `DomainName` answers the viewer request.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create a private S3 origin bucket, put a text object in it, and create a CloudFront OriginAccessControl (s3 / always / sigv4).
3. CreateDistribution with that bucket as an S3 origin referencing the OAC, Enabled=true, ViewerProtocolPolicy=allow-all and the managed CachingOptimized cache policy; grant the bucket policy `s3:GetObject` to `cloudfront.amazonaws.com` conditioned on the distribution ARN. Note `Distribution.DomainName`.
4. In us-east-1, create an S3 destination bucket and a DirectPut Firehose stream with an ExtendedS3Destination, then CloudWatch Logs PutDeliverySource(resourceArn=<distribution ARN>, logType=ACCESS_LOGS), PutDeliveryDestination for the bucket (type S3) and for the stream (type FH), and CreateDelivery from the source to each destination with recordFields [x-edge-request-id, cs-uri-stem, sc-status, x-edge-result-type].
5. Poll GetDistribution until Status=Deployed, then GET `https://<DomainName>/<key>`.
   -> AWS: HTTP 200 with `X-Cache: Miss from cloudfront` and an `X-Amz-Cf-Id` header; a repeat is a `Hit`; an absent key is a 403 `Error`.
   -> Emulator: the request to the published edge address returns no response at all, so the poll never terminates and the check is cut at its per-check cap.
6. (Blocked by step 5) List the two destination buckets and confirm each carries one JSON record per edge request, keyed by x-edge-request-id, with exactly the configured fields and identical across both destinations.
7. Re-replay check cloudfront__firehose__iam__logs__s3.standard-logging-v2-joins-s3-and-firehose-deliveries-on-edge-request-id to confirm the fix.
