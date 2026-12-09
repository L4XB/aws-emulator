Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__s3.log-vpc-flow-logs-custom-format-field-order-follows-config ec2__s3.log-vpc-flow-logs-s3-accept-and-rejected-records
Issue-Key: ec2__s3.log-vpc-flow-logs-custom-format-field-order-follows-config|_poll_s3_records#24|Timeout|time.sleep(20)
Issue-Key: ec2__s3.log-vpc-flow-logs-s3-accept-and-rejected-records|_poll_s3_records#29|Timeout|time.sleep(20)
Issue-Commit: ecbeca7dd842c6a55bc809606e39d3da9d04c1a4

# ec2__s3: VPC flow logs with an S3 destination still deliver no log file objects (re-report — the replay key of open issue 20261111T040849Z has drifted off these checks)

> _Note: this issue was identified against the code base at commit `ecbeca7dd842c6a55bc809606e39d3da9d04c1a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFlowLogs

## Description
This re-reports the cause already described by open issue 20261111T040849Z-ec2-s3-vpc-flow-logs-with-an-s3-destination-never.md. That issue names these same two checks in its Issue-Trace-Ids, but its Issue-Keys pin the poll helper's line numbers (ec2__s3.log-vpc-flow-logs-custom-format-field-order-follows-config|_poll_s3_records#24|Timeout and ...-s3-accept-and-rejected-records|_poll_s3_records#29|Timeout) and no longer match the checks as replayed, so the suite reported BOTH failures as unowned (neither 'OWNED by' nor 'ALREADY FILED'). It is filed here so the cause is not lost; a fixer closing 20261111T040849Z should close this with it. Its sibling for the other destination, 20261124T052905Z-ec2-iam-logs-vpc-flow-logs-with-a.md (cloud-watch-logs destination), covers different checks.

Cause 1 of 1: a flow log whose LogDestinationType is s3 is accepted and reported ACTIVE but never writes a single log file object to the destination bucket, so no flow record is ever observable.
  AWS: Smithy (services/service-com-amazonaws-ec2-amazonec2) models CreateFlowLogs input {ResourceIds (required), ResourceType (required), TrafficType, LogDestinationType, LogDestination, LogFormat, MaxAggregationInterval, DestinationOptions{FileFormat, HiveCompatiblePartitions, PerHourPartition}, TagSpecifications, ...} -> {FlowLogIds, Unsuccessful} with no modeled errors, and DescribeFlowLogs reports FlowLogStatus / DeliverLogsStatus / DeliverLogsErrorMessage; the PUBLICATION itself is not modeled, so it is recorded behavior only. The recording shows that, within roughly one MaxAggregationInterval plus the publication buffer, objects land under the destination prefix in the AWSLogs/<account>/vpcflowlogs/<region>/... layout (plain key layout, or Hive-compatible per-hour partitions when DestinationOptions asks for them); each line carries exactly the fields named by LogFormat IN THE CONFIGURED ORDER, and the set includes both an ACCEPT record for a flow a security group allowed and a REJECT record for one it dropped, with log-status OK and start/end inside the capture window.
  Emulator: CreateFlowLogs is accepted (a FlowLogId, no Unsuccessful entry), but ListObjectsV2/GetObject on the destination bucket return no flow-log object for the whole poll window, so neither the configured field order nor the ACCEPT/REJECT content can be read. Both checks are cut off by the harness cap with no assertion reached: 'Error: Check timed out after 600.0s'.
  Why: flow logs are unusable as an audit surface. A client creates a flow log, sees it accepted, and then reads an empty bucket forever — traffic auditing, reject-rule diagnosis and per-ENI attribution all read 'no traffic' instead of the real flows, and a custom LogFormat (including one that swaps field positions) is accepted at create time with no observable effect.
  Fix: the EC2 flow-log delivery path for the s3 destination — the component that aggregates observed per-ENI flows over MaxAggregationInterval and publishes them as objects under LogDestination, honouring the flow log's scope (NetworkInterface / Subnet / VPC), its TrafficType filter, the LogFormat field order and the DestinationOptions key layout, and emitting both ACCEPT and REJECT actions.
  Traces: ec2__s3.log-vpc-flow-logs-custom-format-field-order-follows-config, ec2__s3.log-vpc-flow-logs-s3-accept-and-rejected-records.

## Evidence
Check ec2__s3.log-vpc-flow-logs-custom-format-field-order-follows-config [mismatch]: 'Error: Check timed out after 600.0s'.
Check ec2__s3.log-vpc-flow-logs-s3-accept-and-rejected-records [mismatch]: 'Error: Check timed out after 600.0s'.
Neither was marked 'OWNED by' or 'ALREADY FILED' by the replay report, although 20261111T040849Z-ec2-s3-vpc-flow-logs-with-an-s3-destination-never.md lists both ids in Issue-Trace-Ids — its Issue-Keys name _poll_s3_records#24 / #29, line-numbered anchors that no longer bind.

Setup the first check performs (from the replayed source): a bucket created in the request's Region; a VPC 10.82.0.0/16 with one subnet 10.82.1.0/24; a client SG and a server SG with tcp ingress on one port from the client SG; two ENIs in that subnet; then TWO CreateFlowLogs on the SAME server ENI with ResourceType='NetworkInterface', TrafficType='ALL', LogDestinationType='s3', LogDestination='arn:aws:s3:::<bucket>/fmt-a' and '/fmt-b', MaxAggregationInterval=60, and LogFormats that differ only by swapping ${srcaddr} and ${dstport} — format A '${interface-id} ${srcaddr} ${dstaddr} ${srcport} ${dstport} ${protocol} ${action} ${packets} ${bytes} ${start} ${end} ${log-status}', format B the same list with dstport and srcaddr exchanged — with DestinationOptions FileFormat='plain-text' and HiveCompatiblePartitions/PerHourPartition false for A and true for B.
Expected (AWS): objects under each prefix within the aggregation interval, A's lines carrying an IP in the srcaddr slot and a port in the dstport slot and B's carrying the two values exchanged (so a fixed-layout implementation puts a value of the wrong TYPE in both slots), plus ACCEPT and REJECT records for the allowed and dropped flows in the second check.
Actual (emulator): no object is delivered under either prefix for the full 600 s budget; both checks die at the cap with no assertion verdicted.

## Steps to Reproduce
1. Clone the repo and boot the emulator from the checkout; replay the simparity-behavioral-aws-v1 behavioral suite.
2. Create a destination bucket in the request's Region, a VPC with one subnet, a client SG and a server SG allowing tcp from the client SG, and two ENIs in that subnet.
3. CreateFlowLogs twice against the server ENI with ResourceType='NetworkInterface', TrafficType='ALL', LogDestinationType='s3', LogDestination='arn:aws:s3:::<bucket>/fmt-a' and '/fmt-b', MaxAggregationInterval=60, and two LogFormats over the same field set that differ only by swapping ${srcaddr} and ${dstport}; set DestinationOptions HiveCompatiblePartitions/PerHourPartition false for the first and true for the second. Both are accepted with a FlowLogId and no Unsuccessful entry.
4. Launch instances on those ENIs and drive TCP connections from the client to the allowed server port and to a blocked port.
5. Poll ListObjectsV2 on the bucket under each prefix: AWS delivers gzipped/plain log file objects within about one aggregation interval, whose lines follow each configured field order and include both ACCEPT and REJECT records; the emulator delivers no object at all, indefinitely, so both checks exhaust the 600 s cap.
