Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-catalog-describe-all-managed-products
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-catalog-describe-all-managed-products wafv2-catalog-describe-all-managed-products-cloudfront
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|DescribeAllManagedProducts|2xx->2xx|$.ManagedProducts[*]
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: e180db0f6c983ad3cb56e8817ee578318d3c838a

# wafv2 DescribeAllManagedProducts omits Marketplace managed products past the eleventh listing

> _Note: this issue was identified against the code base at commit `e180db0f6c983ad3cb56e8817ee578318d3c838a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAllManagedProducts

## Description
Cause 1 of 1 (recorded in both Scope namespaces; the CLOUDFRONT recording is the second replay unit named under Traces).

AWS: Smithy: DescribeAllManagedProducts takes only Scope (required) and answers ManagedProducts, a list of ManagedProductDescriptor; the operation is documented as providing "high-level information for the AWS Managed Rules rule groups AND AWS Marketplace managed rule groups", and ManagedProductDescriptor$ProductLink is "for AWS Marketplace managed rule groups only". The model places no bound on how many descriptors the list carries, so beyond that the recorded behaviour is the requirement: the recorded answer is the UNION of the two product families, and its Marketplace family is longer than eleven listings — it continues with sellers' listings the emulator publishes none of, e.g. VendorName "F5" / ManagedRuleSetName "OWASP_Managed" (ProductTitle "Web Exploits OWASP Rules", SnsTopicArn "n/a") and VendorName "ThreatSTOP" / ManagedRuleSetName "Managed_ITAR_OFAC" — before the AWS Managed Rules family begins. The recorded list is ~49 descriptors in the REGIONAL scope and ~50 in CLOUDFRONT.

Emulator: the Marketplace family stops at eleven listings (three Cyber Security Cloud, two Fortinet, two GeoGuard, one Imperva, three F5), which is why descriptors 0..10 agree; from position 11 onward the emulator is already serving the AWS Managed Rules family, so position 11 answers VendorName "AWS" / ManagedRuleSetName "AWSManagedRulesCommonRuleSet" where the recording has the F5 OWASP listing, and every later position is shifted by the missing listings. The status is 200 in both cases; nothing is refused, the catalogue is simply short. The same short list is served for Scope=REGIONAL and Scope=CLOUDFRONT.

Why: a client that enumerates the managed-product catalogue — a product picker, a subscription check, or any code that resolves a (VendorName, ManagedRuleSetName) pair it read from this answer — concludes that the listings AWS publishes for F5 (OWASP_Managed), ThreatSTOP and the other absent sellers do not exist, and anything that reads the catalogue positionally reads the wrong descriptor for every index at or after 11.

Fix: the Marketplace half of the managed-product catalogue data — the MARKETPLACE_MANAGED_PRODUCT_CATALOGUE list and the MarketplaceSeller constants it is built from — in the wafv2 crate's managed-products state, which is a data change in that one list; the DescribeAllManagedProducts handler already answers the union of the two families, so no serializer change is implied. Note the open issue "Managed rule group catalog is missing the API and AI Security rule sets and CheckCapacity undercounts" (20261217T011258Z-wafv2-managed-rule-group-catalog-is-missing-the-api.md) covers a DIFFERENT gap — two AWS-vendored rule sets missing from ListAvailableManagedRuleGroups — and does not cover the Marketplace listings missing from DescribeAllManagedProducts.

Traces: wafv2-catalog-describe-all-managed-products#task#1 (Scope=REGIONAL) and wafv2-catalog-describe-all-managed-products-cloudfront#task#1 (Scope=CLOUDFRONT). Catalogue data: services/service-com-amazonaws-wafv2-awswaf-20190729/src/state/managed_products.rs lines 329-472.

## Evidence
Replay of wafv2-catalog-describe-all-managed-products#task#1: expected 200, got 200, but $.ManagedProducts[11] expected {'VendorName': 'F5', 'ManagedRuleSetName': 'OWASP_Managed', 'ProductTitle': 'Web Exploits OWASP Rules', 'ProductLink': 'https://aws.amazon.com/marketplace/pp/B077PJGPWH', 'SnsTopicArn': 'n/a', 'IsVersioningSupported': False, 'IsAdvancedManagedRuleSet': False, ...} and got {'VendorName': 'AWS', 'ManagedRuleSetName': 'AWSManagedRulesCommonRuleSet', 'ProductId': 'be970441-e25f-48c9-a2a2-86b87dea319e', 'ProductTitle': 'Core rule set (CRS)', ...}; $.ManagedProducts[12] expected {'VendorName': 'ThreatSTOP', 'ManagedRuleSetName': 'Managed_ITAR_OFAC', 'ProductTitle': 'ThreatSTOP Managed Rules - ITAR and OFAC for AWS WAF', ...} and got {'VendorName': 'AWS', 'ManagedRuleSetName': 'AWSManagedRulesAdminProtectionRuleSet', ...}. The divergence spans $.ManagedProducts[11] through $.ManagedProducts[48] (REGIONAL) and through $.ManagedProducts[49] (CLOUDFRONT). The emulator's Marketplace family is exactly the eleven listings held in state/managed_products.rs; descriptors 0..10 match, so the mismatch is the missing tail of that family and the resulting shift, not a reordering of the first eleven.

## Steps to Reproduce
1. Boot the emulator and call wafv2 DescribeAllManagedProducts with Scope=REGIONAL (replay fixture wafv2-catalog-describe-all-managed-products, step task#1).
2. Count the entries in ManagedProducts and read the entries from index 11 onward: every descriptor from there is an AWS-vendored product, and no descriptor carries VendorName 'F5' with ManagedRuleSetName 'OWASP_Managed' or VendorName 'ThreatSTOP'.
3. Repeat with Scope=CLOUDFRONT (fixture wafv2-catalog-describe-all-managed-products-cloudfront, step task#1) for the same short list.
