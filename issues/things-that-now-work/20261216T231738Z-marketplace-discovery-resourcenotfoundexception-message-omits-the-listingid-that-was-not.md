Issue-Source: trace-sweep-divergence
Issue-Trace: marketplace-discovery-listing-attributes-of-trust-center-listing
Issue-Step: task#3
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: marketplace-discovery-listing-attributes-of-trust-center-listing
Issue-Shape-Id: com.amazonaws.marketplacediscovery#AWSMarketplaceDiscovery
Issue-Key: marketplace-discovery|ListListingAttributes|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.marketplacediscovery#AWSMarketplaceDiscovery
Issue-Trace-Services: com.amazonaws.marketplacediscovery#AWSMarketplaceDiscovery
Issue-Commit: 038f82fb99d245fae47d1cda29fcee2cc5dc8719

# ResourceNotFoundException message omits the listingId that was not found

> _Note: this issue was identified against the code base at commit `038f82fb99d245fae47d1cda29fcee2cc5dc8719`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListListingAttributes

## Description
One cause.

Cause 1 of 1: ListListingAttributes against a listingId the catalog does not hold returns the right status (404) and the right error shape, but the exception's `message` member drops the identifier that was not found.

AWS: Smithy model services/service-com-amazonaws-marketplacediscovery-awsmarketplacediscovery/smithy-model/com-amazonaws-marketplacediscovery-awsmarketplacediscovery.json binds ListListingAttributes (POST /2026-02-05/listListingAttributes) to ResourceNotFoundException (errorKind client, httpError 404, doc "The specified resource doesn't exist. Verify that the identifier is correct."), whose only member is `message` (target ExceptionMessage). The model does not state the message text, so the requirement comes from the recorded response (recorded behavior only): AWS answers 404 with a message whose FIXED text is "Listing not found: " followed by ONE variable part - the `listingId` taken verbatim from the request. In the recording the request named an absent listing and the response read `Listing not found: sim2real-probe-mpd-absent-b43f9bd4`; `sim2real-probe-mpd-absent-b43f9bd4` is that one run's request value filling the template, not part of it. The rule is: the message always names the listingId the caller asked for.

Emulator: the replay shows status 404 as expected, but `$.message` is the bare string `Listing not found` - the ": <listingId>" suffix is absent entirely, so the message carries no identifier at all, whatever listingId was requested.

Why: ResourceNotFoundException's documented remedy is "Verify that the identifier is correct", and the identifier is exactly what the emulator withholds. A client that logs or surfaces the exception message - or that fans out ListListingAttributes over several listingIds and relies on the message to say WHICH one was missing - gets an unattributable error, and operators debugging against the emulator see a different diagnostic string than they see in production.

Fix: the ListListingAttributes handler's not-found path in the marketplace-discovery service - where the ResourceNotFoundException is constructed - must format its message from the requested listingId ("Listing not found: " + listingId) instead of emitting a constant. The status code and error shape selection are already correct and need no change. Other operations in this service that resolve a listing by id should construct the same message from the same helper so the text stays consistent.

Traces: marketplace-discovery-listing-attributes-of-trust-center-listing#task#3 (expected $.message 'Listing not found: <listingId>', got 'Listing not found'). No open issue covers this: the five open marketplace-discovery issues all concern 200-status catalog read payloads (seeded-row substitution, truncated resource lists, empty purchase-option pages, emulator-hosted review links, SaaS fulfillment options), none of them the 404 error message of ListListingAttributes.

## Evidence
Fixture marketplace-discovery-listing-attributes-of-trust-center-listing, step task#3, operation ListListingAttributes, verdict mismatch.
Expected status 404, actual status 404 - status agrees.
Diverging key: $.message
  Expected: "Listing not found: sim2real-probe-mpd-absent-b43f9bd4"  (fixed text "Listing not found: "; variable part "sim2real-probe-mpd-absent-b43f9bd4" = the listingId sent in the request)
  Actual:   "Listing not found"  (fixed text only; the ": <listingId>" portion is missing)
Error shape per model: ResourceNotFoundException, errorKind client, httpError 404, member `message` (ExceptionMessage).
No stub_path and no owned_by on this divergence cluster, so it is net-new.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Observe fixture marketplace-discovery-listing-attributes-of-trust-center-listing, step task#3: POST /2026-02-05/listListingAttributes with a listingId the catalog does not hold (the recording uses an absent probe id) plus the required attributeTypes list.
3. The emulator answers 404 with ResourceNotFoundException whose message is the constant "Listing not found".
4. Compare with the recorded AWS response, whose message is "Listing not found: <the listingId from the request>". Repeating the call with a different absent listingId shows the emulator's message never varies.
