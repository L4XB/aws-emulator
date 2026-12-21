Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__rds.obs-rds-1-connection-load-drives-alarm-through-sns-to-sqs
Issue-Key: cloudwatch__rds.obs-rds-1-connection-load-drives-alarm-through-sns-to-sqs|run#41|PublishedUrlRejected|address_dial, port_dial = ctx.endpoint_host(address, int(port))
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 1982c74dff3c43ed8b541d1e2bcdd9b3dd6b54c8

# cloudwatch__rds: the connection-load alarm scenario cannot drive any load — the DB instance Endpoint.Address is an unserved *.rds.amazonaws.com host

> _Note: this issue was identified against the code base at commit `1982c74dff3c43ed8b541d1e2bcdd9b3dd6b54c8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBInstances

## Description
Cause 1 of 1: the DB instance publishes Endpoint.Address as a synthesized `<identifier>.<12-char-label>.<region>.rds.amazonaws.com` host the emulator does not serve, so the check cannot open the database connections that are supposed to raise DatabaseConnections, and the CloudWatch alarm -> SNS -> SQS path is never driven. Failing check: cloudwatch__rds.obs-rds-1-connection-load-drives-alarm-through-sns-to-sqs.

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json), com.amazonaws.rds#Endpoint — `Address` is "Specifies the DNS address of the DB instance", `Port` "Specifies the port that the database engine is listening on"; the shape "represents the information you need to connect to an Amazon RDS DB instance". On AWS the address resolves to the live engine listener. Recorded behavior: the check opens concurrent sessions at Endpoint.Address:Endpoint.Port, the DatabaseConnections metric rises, the alarm goes to ALARM and the notification lands on the SQS queue subscribed to the SNS topic.

Emulator: publishes an AWS-shaped public RDS hostname it is not reached on, so the published target is refused before any session is opened:
  simparity.published.PublishedUrlRejected: endpoint_host was given <identifier>.<label>.<region>.rds.amazonaws.com:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address
That sentence is the fixed requirement text; the identifier, label, region and port are per-run values from the request and the emulator's state.

Why: an operator wiring RDS metrics to an alarm and a notification pipeline cannot generate any real load against the instance, so no RDS-driven alarm can ever be validated end to end.

Fix: the DB-instance endpoint projection in the rds service (the component that mints Endpoint.Address at CreateDBInstance and answers DescribeDBInstances) must publish an own host of the emulator with an engine listener bound to Endpoint.Port.

Related open issues, named rather than assumed to cover this: 20261217T020504Z-rds-4-net-new-causes-the-db-instance.md and 20261221T111018Z-rds-db-instance-endpoint-address-and-endpoint-port.md. The suite does not mark this check as owned.

Traces: cloudwatch__rds.obs-rds-1-connection-load-drives-alarm-through-sns-to-sqs, failing in context.py endpoint_host with PublishedUrlRejected.

## Evidence
Expected (AWS): concurrent client sessions to Endpoint.Address:Endpoint.Port raise the DatabaseConnections metric, the CloudWatch alarm transitions to ALARM and SNS delivers the notification to the subscribed SQS queue.

Actual (emulator):
  File "context.py", line 804, in endpoint_host
    self._published_target(f"{published_host}:{port}", "endpoint_host")
  simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-xsvc-inst-e9cc4223ade1.5spvetpab142.us-west-2.rds.amazonaws.com:42883 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address

The identifier, label and port are per-run values; the defect is that the published host is not one the emulator serves.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create a DB instance, an SNS topic, an SQS queue subscribed to it, and a CloudWatch alarm on DatabaseConnections with the topic as its alarm action.
3. Read Endpoint.Address/Port from DescribeDBInstances — it is <identifier>.<label>.<region>.rds.amazonaws.com on the emulator's listener port.
4. Attempt to open several concurrent sessions there to raise the metric: the host does not resolve to the emulator, so no connection can be made.
5. Replay cloudwatch__rds.obs-rds-1-connection-load-drives-alarm-through-sns-to-sqs to confirm.
