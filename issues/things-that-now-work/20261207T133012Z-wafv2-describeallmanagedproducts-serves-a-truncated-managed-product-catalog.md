Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-catalog-describe-all-managed-products
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-catalog-describe-all-managed-products wafv2-catalog-describe-all-managed-products-cloudfront
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|DescribeAllManagedProducts|2xx->2xx|$.ManagedProducts[*]
Issue-Commit: ea819f9ab2b5730e5d167692061c3ca4a3249681

# wafv2 DescribeAllManagedProducts serves a truncated managed-product catalog: the Amazon Web Services Marketplace vendor entries are absent and ProductLink is never populated

> _Note: this issue was identified against the code base at commit `ea819f9ab2b5730e5d167692061c3ca4a3249681`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAllManagedProducts

## Description
Cause 1 of 1: DescribeAllManagedProducts returns only a short, AWS-vendor-only slice of the managed-product catalog, so every Amazon Web Services Marketplace entry (and with it the ProductLink member) is missing from the response.

AWS: Smithy: DescribeAllManagedProducts(Scope: Scope, required) -> DescribeAllManagedProductsResponse.ManagedProducts: ManagedProductDescriptors; errors WAFInternalErrorException(500), WAFInvalidOperationException(400), WAFInvalidParameterException(400). ManagedProductDescriptor members: VendorName, ManagedRuleSetName, ProductId, ProductLink ("For Amazon Web Services Marketplace managed rule groups only, the link to the rule group product page"), ProductTitle, ProductDescription, SnsTopicArn, IsVersioningSupported (boolean, default false), IsAdvancedManagedRuleSet (boolean, default false). The operation is a catalog read: it enumerates BOTH the Amazon Web Services Managed Rules rule groups and the Amazon Web Services Marketplace (third-party vendor) managed rule groups available for the requested Scope. Recorded behavior (the model does not fix the catalog contents): the real service answers 200 with a catalog of 46 descriptors; from index 7 onward the recording is dominated by Marketplace vendor entries, e.g. VendorName 'Imperva' / ManagedRuleSetName 'Imperva-IP-Reputation' / ProductId 'fc714dc4-09c5-4a5d-bbf5-122d55785bc0' with a ProductLink under https://aws.amazon.com/marketplace/pp/... and SnsTopicArn 'n/a', and VendorName 'F5' / ManagedRuleSetName 'API_Managed' / ProductId '1229839b-ff6a-4a50-9e78-45d5721120c4'. The requirement is the SHAPE of that catalog — every vendor the account can subscribe to is listed, Marketplace entries carry ProductLink and may carry the literal SnsTopicArn 'n/a', AWS-vendor entries carry a real sns ARN — not the specific ids, titles or wording of any one recording.

Emulator: answers 200 but its ManagedProducts list diverges from expected index 7 onward: the replay reports $.ManagedProducts[7] through $.ManagedProducts[45] (39 entries) as missing, i.e. the emulator's list is a short AWS-only catalog. At the positions where the recording has Marketplace descriptors the emulator either has nothing or has an AWS-vendor descriptor instead (at [7] it has VendorName 'AWS' / 'AWSManagedRulesCommonRuleSet' / ProductTitle 'Core rule set (CRS)', at [8] VendorName 'AWS' / 'AWSManagedRulesAdminProtectionRuleSet'), so no entry with a non-AWS VendorName and no entry carrying ProductLink is served at all. Identical divergence for Scope CLOUDFRONT.

Why: a client that discovers available protections through this catalog sees only the AWS Managed Rules set. Code that filters the result by VendorName to offer Marketplace rule groups, that resolves a ProductId to a subscribable product, or that renders ProductLink for a Marketplace group gets an empty selection and silently concludes no third-party managed rule groups exist; console-like flows and any test asserting a vendor/product is listed fail against the emulator while succeeding on AWS. Because the status is 200 and the member is present but short, the shortfall is indistinguishable from a legitimately smaller catalog.

Fix: the DescribeAllManagedProducts handler's catalog data/state for the wafv2 service — the seeded managed-product list it enumerates must cover the Marketplace vendor descriptors as well as the AWS ones, populate ProductLink for Marketplace entries, and be returned for both REGIONAL and CLOUDFRONT scope (DescribeManagedProductsByVendor reads the same catalog and should stay consistent with it).

Traces: wafv2-catalog-describe-all-managed-products#task#1 (representative) and wafv2-catalog-describe-all-managed-products-cloudfront#task#1 are examples of this one cause.

## Evidence
Replay cluster divergence_key=service=wafv2|DescribeAllManagedProducts|status=200->200|keys=$.ManagedProducts[7]..$.ManagedProducts[45], verdict=mismatch, expected_status=200, actual_status=200, affected_count=2.

Expected (recorded AWS response), $.ManagedProducts[7]: {'VendorName': 'Imperva', 'ManagedRuleSetName': 'Imperva-IP-Reputation', 'ProductId': 'fc714dc4-09c5-4a5d-bbf5-122d55785bc0', 'ProductLink': 'https://aws.amazon.com/marketplace/pp/B07784QN39', 'ProductTitle': 'Imperva - Managed Rules for IP Reputation on AWS WAF', 'ProductDescription': "Imperva's Managed Rules for IP Reputation ...", 'SnsTopicArn': 'n/a', 'IsVersioningSupported': False, 'IsAdvancedManagedRuleSet': False}; $.ManagedProducts[8]: {'VendorName': 'F5', 'ManagedRuleSetName': 'API_Managed', 'ProductId': '1229839b-ff6a-4a50-9e78-45d5721120c4', 'ProductLink': 'https://aws.amazon.com/marketplace/pp/B07M948X2H', 'ProductTitle': 'API Security Rules', ...}.

Actual (emulator), same positions: {'VendorName': 'AWS', 'ManagedRuleSetName': 'AWSManagedRulesCommonRuleSet', 'ProductId': 'be970441-e25f-48c9-a2a2-86b87dea319e', 'ProductTitle': 'Core rule set (CRS)', 'SnsTopicArn': 'arn:aws:sns:us-east-1:248400274283:aws-managed-waf-rule-notifications', 'IsVersioningSupported': True, 'IsAdvancedManagedRuleSet': False} and {'VendorName': 'AWS', 'ManagedRuleSetName': 'AWSManagedRulesAdminProtectionRuleSet', ...}; indices [7]-[45] of the recorded catalog have no counterpart. No served descriptor has a non-AWS VendorName and none carries ProductLink.

Note: the ProductIds, titles, descriptions and SNS ARNs quoted above are the recording's values filling the template; the requirement is that Marketplace vendor descriptors exist in the catalog with ProductLink populated, not these literal strings.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture wafv2-catalog-describe-all-managed-products, step task#1: POST the wafv2 JSON-1.1 target AWSWAF_20190729.DescribeAllManagedProducts with {"Scope":"REGIONAL"}.
3. Inspect $.ManagedProducts: count the entries and select those whose VendorName is not 'AWS'. The emulator returns a short AWS-only list (expected indices 7..45 absent) and no entry carrying a ProductLink; AWS returns a catalog that also enumerates Amazon Web Services Marketplace vendor products with ProductLink set.
4. Repeat with {"Scope":"CLOUDFRONT"} (fixture wafv2-catalog-describe-all-managed-products-cloudfront, step task#1) for the same divergence.

## Resolution

FIXED as to the rule, for every product a source available here states the published identity of;
the catalogue's MEMBERSHIP stays limited to those products.

The claim that no non-AWS vendor and no `ProductLink` is served at all is stale: both vendor
families are published and reported, each seller's listing with its own product page and with the
published no-topic value where its seller announces nothing for it. What was missing is two
SELLERS.

The rule: the managed-product catalogue carries one descriptor per product each publisher
publishes, keyed on that publisher's `(VendorName, ManagedRuleSetName)` pair, and a published
product is REPORTED rather than dropped because one of its texts is stated nowhere here — a member
the catalogue publishes no value of carries what it publishes in place of one, the way a product
nobody announces carries the no-topic value and an Amazon Web Services Managed Rules product
carries no product link.

`src/state/managed_products.rs` required a seller-authored SUMMARY of every listing, so a product
whose identity, vendor-assigned identifier and product page are published but whose summary no
source available here states could not be catalogued at all — and with it, its whole seller was
absent from both describes. Such a listing is now catalogued (`unsummarised_listing`) and reported
with its own published title in place of a summary this emulator would otherwise have worded on a
vendor's behalf. Two sellers are catalogued on that basis — the Imperva IP-reputation product and
the F5 API-security product, with the identifier, product page, title and both flags the recorded
evidence states for them — so the report now spans five Marketplace sellers beside the Amazon Web
Services Managed Rules family, `DescribeManagedProductsByVendor` answers for both new sellers from
the same table, and a rule that runs either group is refused as the subscription this account
lacks.

The rest of AWS's 46-entry membership is NOT served, for the reason the earlier issues of this
cluster key record: those positions are a snapshot of third-party seller inventory — vendor names,
rule-set names, Marketplace listing codes, vendor-assigned product ids and seller-authored listing
text — that no rule of the service produces and no source available here states. Adding a seller's
product remains a data change in that one list.
