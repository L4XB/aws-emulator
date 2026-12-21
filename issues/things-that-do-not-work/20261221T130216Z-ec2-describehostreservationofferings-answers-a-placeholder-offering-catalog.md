Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-host-reservation-offerings
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-host-reservation-offerings
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeHostReservationOfferings|2xx->2xx|$.DescribeHostReservationOfferingsResponse.offeringSet.item[*]
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: dba5b70597de77e326b5ce82b40ed79386210da6

# ec2 DescribeHostReservationOfferings answers a placeholder offering catalog

> _Note: this issue was identified against the code base at commit `dba5b70597de77e326b5ce82b40ed79386210da6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeHostReservationOfferings

## Description
Cause 1 of 1: DescribeHostReservationOfferings returns 200 OK with a generated offering list instead of the Dedicated Host reservation offerings AWS publishes (representative: fixture ec2-catalog-describe-host-reservation-offerings, step task#1; the same cluster also fails at step task#2).
  AWS: DescribeHostReservationOfferings returns OfferingSet, a list of HostOffering (Smithy: output member OfferingSet -> HostOfferingSet, xmlName offeringSet; input Filter/MaxDuration/MinDuration/OfferingId, paginated on NextToken; the operation models no errors). Each offering carries an offeringId, the instanceFamily it applies to, duration, paymentOption and the upfrontPrice/hourlyPrice published for that family and payment option - the recording returns offerings for the instanceFamily values the request asks about (p3dn, i3en) with real offering ids and the prices published for AllUpfront, NoUpfront and PartialUpfront (recorded behavior only).
  Emulator: it answers an offering list of its own making, in the same positions: instanceFamily 'a1' and 'c3' where the request's families are p3dn and i3en, sequential synthetic offering ids of the form hro-0000000000000000N instead of the published ids, and placeholder prices (upfrontPrice 8760.000 / 4380.000 and hourlyPrice 1.000 / 0.500) instead of the published ones, while duration and paymentOption happen to line up.
  Why: the offering id is the handle a client passes to PurchaseHostReservation, so a client that reads this catalog purchases against an id AWS does not know, and a client that compares payment options is costing the reservation off invented prices. Because the families served do not even match the ones queried, a client filtering by instanceFamily is offered reservations for hardware it did not ask for.
  Fix: the DescribeHostReservationOfferings handler and the host-reservation offering catalog it reads - the offerings must be keyed by the requested instanceFamily and carry the published ids and prices rather than being generated per index.
  Traces: ec2-catalog-describe-host-reservation-offerings#task#1, ec2-catalog-describe-host-reservation-offerings#task#2.

## Evidence
Step ec2-catalog-describe-host-reservation-offerings#task#1 (expected 200, got 200): $.DescribeHostReservationOfferingsResponse.offeringSet.item[0] expected {'duration': '31536000', 'hourlyPrice': '0.000', 'instanceFamily': 'p3dn', 'offeringId': 'hro-0857fcd5e88207a49', 'paymentOption': 'AllUpfront', 'upfrontPrice': '172808.000'}, got {'duration': '31536000', 'hourlyPrice': '0.000', 'instanceFamily': 'a1', 'offeringId': 'hro-00000000000000001', 'paymentOption': 'AllUpfront', 'upfrontPrice': '8760.000'}; item[1] expected instanceFamily 'p3dn', offeringId 'hro-07e491239d3baa906', hourlyPrice '21.136', got instanceFamily 'a1', offeringId 'hro-00000000000000002', hourlyPrice '1.000'; item[3] expected instanceFamily 'i3en', upfrontPrice '66445.000', got instanceFamily 'c3', upfrontPrice '8760.000'. The whole offeringSet diverges the same way (every item index is reported as a mismatched key).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Replay fixture ec2-catalog-describe-host-reservation-offerings steps task#1 and task#2: call DescribeHostReservationOfferings as recorded.
3. Compare offeringSet item by item with the recorded response - the instanceFamily, offeringId, upfrontPrice and hourlyPrice of every item differ, and the families returned are not the ones the request asks about.
