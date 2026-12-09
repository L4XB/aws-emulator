Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__route53.cfn-route53-recordset-hostedzoneid-change-into-a-zone-holding-the-record-rejected cloudformation__route53.deploy-route53-healthcheck-measure-latency-change-replaces-the-health-check cloudformation__route53.deploy-route53-healthcheck-type-change-replaces-the-health-check cloudformation__route53.deploy-route53-hostedzone-name-change-replaces-the-zone cloudformation__route53.deploy-route53-recordset-hostedzoneid-change-recreates-the-record-and-keeps-the-old-copy
Issue-Key: cloudformation__route53.cfn-route53-recordset-hostedzoneid-change-into-a-zone-holding-the-record-rejected|run#33|AssertionError|assert retried == "UPDATE_COMPLETE", f"the same move into an empty West ended {retried!r}"
Issue-Key: cloudformation__route53.deploy-route53-healthcheck-measure-latency-change-replaces-the-health-check|_endpoint_host#3|AssertionError|assert urlparse(url).scheme == "https" and ".lambda-url." in host, f"function URL: {url!r}"
Issue-Key: cloudformation__route53.deploy-route53-healthcheck-type-change-replaces-the-health-check|_endpoint_host#3|AssertionError|assert urlparse(url).scheme == "https" and ".lambda-url." in host, f"function URL: {url!r}"
Issue-Key: cloudformation__route53.deploy-route53-hostedzone-name-change-replaces-the-zone|run#17|AssertionError|assert updated == "UPDATE_COMPLETE", f"stack update ended {updated!r}"
Issue-Key: cloudformation__route53.deploy-route53-recordset-hostedzoneid-change-recreates-the-record-and-keeps-the-old-copy|run#20|AssertionError|assert updated == "UPDATE_COMPLETE", f"stack update ended {updated!r}"
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# Route 53 CloudFormation: replacement/in-place updates of RecordSet, RecordSetGroup, HostedZone and HealthCheck all roll back as NotImplemented, and the published Lambda function URL is path-style

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Two net-new root causes in the Route 53 + CloudFormation surface. The open issues 20261127T125033Z-cloudformation-route53-3-net-new-causes-aws-route53.md and 20261113T201216Z-cloudformation-route53-the-emulator-s-ambient-aws-account-identifier-is.md own other route53 checks; neither cause below is carried by them.

Cause 1 of 3... (3 causes follow; count is 3).

Cause 1 of 3: a stack update that changes an AWS::Route53::RecordSet's or RecordSetGroup's HostedZoneId rolls back instead of recreating the record in the new zone.
AWS: HostedZoneId is a create-only property of AWS::Route53::RecordSet, so the update replaces the record — the new copy is created in the target zone and (per the recording) the superseded copy is left in the former zone; the stack reaches UPDATE_COMPLETE. Moving a record into a zone that already holds the same name/type is refused with Route 53's own reason.
Emulator: the update settles at `UPDATE_ROLLBACK_COMPLETE`, with resource reasons of the form `NotImplemented: this emulator does not change the properties of an existing AWS::Route53::RecordSet in place; the resource was left as it is.` (and the same for AWS::Route53::RecordSetGroup).
Why: a client can never move a DNS record between hosted zones with CloudFormation; the deploy appears to fail, nothing changes, and the collision refusal that should distinguish the bad case from the good one never happens.
Fix: the AWS::Route53::RecordSet and AWS::Route53::RecordSetGroup providers' replacement path (delete-then-create on a create-only property change) in the CloudFormation provisioning engine.
Traces: cloudformation__route53.cfn-route53-recordset-hostedzoneid-change-into-a-zone-holding-the-record-rejected, cloudformation__route53.deploy-route53-recordset-hostedzoneid-change-recreates-the-record-and-keeps-the-old-copy.

Cause 2 of 3: a stack update that changes an AWS::Route53::HostedZone's Name rolls back instead of replacing the zone.
AWS: Name is create-only on AWS::Route53::HostedZone, so the update replaces the zone (new zone created, old one deleted) and the stack reaches UPDATE_COMPLETE.
Emulator: the update settles at `UPDATE_ROLLBACK_COMPLETE`.
Why: a client cannot rename a hosted zone through CloudFormation; the stack is stuck on the original zone and every deploy of the new name reports failure.
Fix: the AWS::Route53::HostedZone provider's replacement path.
Traces: cloudformation__route53.deploy-route53-hostedzone-name-change-replaces-the-zone.

Cause 3 of 3: a Lambda function URL used as the health-check target is published as a shared path-style URL.
AWS: a Lambda function URL is `https://<url-id>.lambda-url.<region>.on.aws/` — the url id is the leading host label and the path is `/`. Recorded behavior only for the host template; the recordings show that host form.
Emulator: publishes `https://127.0.0.1:<port>/_aws/lambda-url/<url-id>/` — the url id is a path segment and the host carries no url id or region, so the health-check replacement checks cannot use it as a target host.
Why: a client that points a Route 53 health check (or any Host-header- or TLS-SNI-sensitive consumer) at a function URL gets an address that is not a function URL; the health check cannot be built, so the MeasureLatency and Type replacement behaviours are unreachable.
Fix: the Lambda function-URL publisher (the FunctionUrl serializer) — announce a per-url own host rather than a shared path prefix.
Traces: cloudformation__route53.deploy-route53-healthcheck-measure-latency-change-replaces-the-health-check, cloudformation__route53.deploy-route53-healthcheck-type-change-replaces-the-health-check.

## Evidence
Cause 1 — `AssertionError: the same move into an empty West ended 'UPDATE_ROLLBACK_COMPLETE'`; `AssertionError: stack update ended 'UPDATE_ROLLBACK_COMPLETE'`; resource reasons `NotImplemented: this emulator does not change the properties of an existing AWS::Route53::RecordSetGroup in place; the resource was left as it is.` and `... AWS::Route53::RecordSet in place ...`.
Cause 2 — `AssertionError: stack update ended 'UPDATE_ROLLBACK_COMPLETE'`.
Cause 3 — `AssertionError: function URL: 'https://127.0.0.1:36967/_aws/lambda-url/012507e5d398423ab12d6f937e11b17b/'` and `... 'https://127.0.0.1:37869/_aws/lambda-url/017ed2ded38d422ebe3372f4400fe0b8/'` (expected `https://<url-id>.lambda-url.<region>.on.aws/`).

## Steps to Reproduce
1. Replay the five checks in trace_ids.
2. Cause 1: deploy two AWS::Route53::HostedZone resources and a RecordSet in the first; UpdateStack moving the RecordSet's HostedZoneId to the second zone.
3. Cause 2: deploy an AWS::Route53::HostedZone, then UpdateStack changing its Name.
4. Cause 3: deploy an AWS::Lambda::Url and read its FunctionUrl; compare to `https://<url-id>.lambda-url.<region>.on.aws/`.
