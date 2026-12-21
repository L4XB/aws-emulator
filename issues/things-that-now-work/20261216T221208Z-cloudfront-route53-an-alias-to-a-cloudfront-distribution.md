Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__route53.route53-alias-to-distribution-answers-edge-addresses-and-names-the-wrong-target-zone-is-refused
Issue-Key: cloudfront__route53.route53-alias-to-distribution-answers-edge-addresses-and-names-the-wrong-target-zone-is-refused|_refusal#23|AssertionError|raise AssertionError("the call was accepted, expected it to be refused")
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 8e81846a28a05691222aa1525cff8231fe278632

# cloudfront__route53: an alias to a CloudFront distribution that names another hosted zone as the target's zone is accepted instead of refused

> _Note: this issue was identified against the code base at commit `8e81846a28a05691222aa1525cff8231fe278632`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeResourceRecordSets

## Description
One net-new root cause under the cloudfront__route53 heading.

Cause 1 of 1: ChangeResourceRecordSets accepts an alias to a CloudFront distribution whose AliasTarget.HostedZoneId is not CloudFront's zone.
AWS: per the resource-record-sets-values-alias reference, an alias to a CloudFront distribution must carry CloudFront's own hosted zone id in AliasTarget.HostedZoneId; an alias that names a different hosted zone as the target's zone is refused and never served, while the correct alias is answered with the distribution's edge addresses by the zone's name servers.
Emulator: the malformed alias is accepted ("the call was accepted, expected it to be refused"), so a record real Route 53 rejects is stored in the zone.
Why: the zone id is how Route 53 knows which target's addresses to resolve; an alias carrying the wrong one resolves to nothing (or to the wrong target) with no error at write time, so the failure surfaces only as an outage. A client that relies on the write-time refusal to catch a copy-pasted zone id gets a success.
Fix: the ChangeResourceRecordSets validation stage — an AliasTarget whose DNSName is a CloudFront distribution domain must be validated against CloudFront's hosted zone id (the same alias-target zone validation that applies to the other alias target classes). Related but not covering: the fixed issue 20261127T105702Z-elbv2-route53-changeresourcerecordsets-accepts-an-alb-alias-declared.md addressed the equivalent refusal for an ALB alias; this check is on the CloudFront target class and is reported with no owner. Open issue 20261213T235154Z-cloudfront-route53-a-route-53-alias-record-set.md reports that the distribution's DomainName is stored verbatim as the alias DNSName, which is a different defect in the same scenario.
Traces: cloudfront__route53.route53-alias-to-distribution-answers-edge-addresses-and-names-the-wrong-target-zone-is-refused.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout (242/352 passed, bootstrap_signal=false). Heading cloudfront__route53: 1/2 passed; the failing check carries no ALREADY FILED / OWNED marker.

"AssertionError: the call was accepted, expected it to be refused" raised from the check's refusal helper at line 364, on the ChangeResourceRecordSets that creates an A alias to the distribution with AliasTarget.HostedZoneId set to another hosted zone's id. The check's graded behaviour is: the zone's name server answers an A query for the correct alias with the distribution's edge addresses, and the alias that names another hosted zone as the target's zone is refused and never served.

## Steps to Reproduce
1. git clone the project repository and boot the emulator built from that checkout.
2. Replay behavioral suite simparity-behavioral-aws-v1 and look under '### cloudfront__route53'.
3. Create a CloudFront distribution and a hosted zone, then submit an A alias whose AliasTarget is {'HostedZoneId': <some other hosted zone's id>, 'DNSName': <distribution domain name>} — it must be refused and nothing may be stored or served.
4. Submit the same alias with CloudFront's hosted zone id and confirm the zone's name servers answer it with the distribution's edge addresses.
