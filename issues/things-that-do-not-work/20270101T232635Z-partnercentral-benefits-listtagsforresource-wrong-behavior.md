Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.partnercentralbenefits#PartnerCentralBenefitsService
Issue-Commit: 19c028314f8cc1a6c57e5d407b06331d48039680

# The catalog census states every operation binds a required Catalog, while the crate's own tagging lookup states the three tagging operations bind none

_Filed: 2027-01-01T23:26:35Z_
_Operation: ListTagsForResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `19c028314f8cc1a6c57e5d407b06331d48039680`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state::catalog` is the single catalog resolution of this crate, and the rule it publishes for itself opens with a census of the whole service: "Every operation binds a required `Catalog` and every resource this service holds lives inside one, so a request whose catalog does not exist has NO resource to look up: the missing resource is the catalog, and that is what the answer names". The same claim is restated as the justification for the fixed catalog set on `SEEDED_CATALOGS`: "PartnerCentral models `Catalog` as a required input on every operation".

That census is false for three of this service's seventeen operations, and the crate says so itself, twice, in the very code paths those three operations take. `taggable_resource` — the lookup `ListTagsForResource`, `TagResource` and `UntagResource` all resolve their resource through — states "The tagging operations (`TagResource`, `UntagResource`, `ListTagsForResource`) name their resource by ARN alone — they bind no `Catalog` member", and `catalog_not_found_message` states "`None` is the tagging operations' case — they bind no `Catalog` member". The Smithy model agrees: `ListTagsForResourceRequest` binds `resourceArn` only.

So the one doc a reader consults to learn which requests the catalog resolution governs over-claims by three operations — exactly the three whose lookup is NOT a catalog resolution at all (they resolve an ARN through the `arns` index and answer `taggable_resource_not_found`, whose message renders the catalog as the `CATALOG_ABSENT` literal `null` because the request named none). The crate is internally inconsistent about the same model fact: the census sentence and the tagging sentences cannot both be true, and a reader who trusts the census will look for a `Catalog` member on `ListTagsForResource` that the model does not declare and the handler does not read.

## Evidence

The census, on the single catalog resolution — services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/state.rs:1810-1813:
    /// Every operation binds a required `Catalog` and every resource this service holds
    /// lives inside one, so a request whose catalog does not exist has NO resource to look
    /// up: the missing resource is the catalog, and that is what the answer names — through
    /// [`not_found_message`], the one construction.

The same claim restated — src/state.rs:609-611:
    /// PartnerCentral models `Catalog` as a required input on every operation and offers no
    /// operation that creates one, so the set is fixed: `AWS` is the production catalog and
    /// `Sandbox` the test catalog that PartnerCentral's APIs document.

The crate's own contradiction of it, on the lookup the three tagging operations take — src/state.rs:2263-2264:
    /// The tagging operations (`TagResource`, `UntagResource`, `ListTagsForResource`)
    /// name their resource by ARN alone — they bind no `Catalog` member — so the lookup

and again on the message construction — src/state.rs:3980-3982:
    /// `None` is the tagging operations' case — they bind no `Catalog` member — and renders
    /// as [`CATALOG_ABSENT`], which is what the service reports for a tagging call whose
    /// `resourceArn` resolves to no resource

The model settles it: `smithy_query(query="operation",operation="ListTagsForResource")` gives `input: {"resourceArn": {...required...}}` — one member, no `Catalog`; `TagResource` gives `{resourceArn, tags}` and `UntagResource` `{resourceArn, tagKeys}`. Every other operation of the checklist does carry `Catalog` (required, pattern `^[A-Za-z0-9_-]+$`).

The handler proving the three take no catalog path — src/ops/list_tags_for_resource.rs:192-194:
        let resource = store
            .require_taggable_resource(&input.resource_arn)
            .map_err(ListTagsForResourceErrorModeled::ResourceNotFoundException)?;
(no `catalog`/`catalog_refusal` call anywhere in list_tags_for_resource.rs, tag_resource.rs or untag_resource.rs).

An existing issue in this crate counts the class correctly, confirming the divergence is a census error and not a reading of mine: issue 20261228T074453Z-…-amendbenefitapplication-error-response--r5 cites "all fourteen catalog-bound operations" for the same service.

Test coverage: `tests/all/unknown_catalog_lookup.rs` drives the catalog-not-found rule over the catalog-bound operations only, and `tests/all/resource_tagging.rs` / `tests/all/resource_tags.rs` drive the tagging trio by `resourceArn` alone — no test asserts the census sentence, so nothing pins the over-claim.

## Steps to Reproduce

1. Open services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/state.rs:1810 and read the rule `state::catalog` publishes: "Every operation binds a required `Catalog` and every resource this service holds lives inside one"; see the same claim restated at src/state.rs:609.
2. Open src/state.rs:2263 (`taggable_resource`) and src/state.rs:3980 (`catalog_not_found_message`) in the same file and read "The tagging operations (`TagResource`, `UntagResource`, `ListTagsForResource`) name their resource by ARN alone — they bind no `Catalog` member".
3. Ask the model: `smithy_query(query="operation",operation="ListTagsForResource,TagResource,UntagResource")` — each input binds `resourceArn` (plus `tags`/`tagKeys`) and no `Catalog` member, so three of the service's seventeen operations bind none.
4. Confirm the handlers take no catalog path: `rg -n 'catalog' src/ops/list_tags_for_resource.rs src/ops/tag_resource.rs src/ops/untag_resource.rs` returns only prose about the tagging ARN and the `Catalog `null` not found` message — no call to `catalog`/`catalog_refusal`/`write_request_refusal`.
5. Conclude the two sentences cannot both hold: the census at state.rs:1810 and state.rs:609 over-claims by exactly the three operations its own siblings at state.rs:2264 and state.rs:3981 exclude.
