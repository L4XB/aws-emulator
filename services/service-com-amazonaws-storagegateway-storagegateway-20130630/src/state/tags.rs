// SPDX-License-Identifier: CC0-1.0

//! The tags a resource of this service carries, and which stored resource an ARN member
//! that accepts ANY taggable resource names.
//!
//! A tag is not a resource of its own: it lives on the record of the resource it was
//! created with, in the one map that resource lives in ([`super::Gateway::tags`],
//! [`super::FileShare::tags`], [`super::TapePool::tags`]). So a reading of a resource's
//! tags — and equally a change to them — is a reading or a write of that ONE record, and
//! this module holds the one step that gets there: the resource type spelled inside the
//! ARN says which map to look in, exactly as [`super::resource_arn`] reads it for a member
//! that names a single type.
//!
//! The tag keys of one resource are unique — a tag is a key-value PAIR, so a key names at
//! most one value on a resource — which is what gives a reporting operation a stable total
//! order to page its answer by: the keys themselves.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    after_marker, file_share_not_found, gateway_not_found, invalid_gateway_request,
    invalid_resource, invalid_tape_pool, names_resource, paginate, Page,
    ERROR_CODE_INVALID_PARAMETERS, FILE_SHARE_RESOURCE, GATEWAY_RESOURCE, TAPE_POOL_RESOURCE,
};
use crate::ops::types::{InvalidGatewayRequestException, Tag};

/// The most tags one resource of this service carries: `AddTagsToResource` documents "You
/// can create a maximum of 50 tags for each resource", and every create's own `Tags` member
/// "A list of up to 50 tags".
pub const MAX_TAGS_PER_RESOURCE: usize = 50;

/// The refusal an addition states when it would leave a resource carrying more than
/// [`MAX_TAGS_PER_RESOURCE`] tags: the request asked for a tag set this service does not
/// hold, so it is a malformed parameter.
///
/// The refusal states the RESULTANT tag set and the ceiling it may not pass — one fixed
/// sentence whose only variable part is that ceiling, so no value the request carried (the
/// ARN, a key, a value) appears in it. The sentence describing the allowance belongs to the
/// operation's documentation, not to the error payload: this service multiplexes nearly
/// every client-side refusal onto the one error code, so the message is what tells a caller
/// which condition it hit.
fn too_many_tags() -> InvalidGatewayRequestException {
    invalid_gateway_request(
        ERROR_CODE_INVALID_PARAMETERS,
        format!("The resultant tag set must not have more than {MAX_TAGS_PER_RESOURCE} user tags."),
    )
}

/// Which of this service's taggable resource kinds an ARN names — the one decision that
/// resolves a `ResourceARN` member, taken once for a reading and for a write alike.
#[derive(Debug, Clone, Copy)]
enum TaggedKind {
    Gateway,
    FileShare,
    TapePool,
}

/// The kind of resource `resource_arn` names, or the refusal a value naming no taggable
/// resource of this service states: a malformed parameter (see [`super::resource_arn`]).
fn tagged_kind(resource_arn: &str) -> Result<TaggedKind, InvalidGatewayRequestException> {
    if names_resource(resource_arn, GATEWAY_RESOURCE) {
        return Ok(TaggedKind::Gateway);
    }
    if names_resource(resource_arn, FILE_SHARE_RESOURCE) {
        return Ok(TaggedKind::FileShare);
    }
    if names_resource(resource_arn, TAPE_POOL_RESOURCE) {
        return Ok(TaggedKind::TapePool);
    }
    Err(invalid_resource(resource_arn))
}

impl super::ComAmazonawsStoragegatewayStoragegateway20130630State {
    /// The tags the resource `resource_arn` names carries, or the refusal that ARN states.
    ///
    /// The resource type inside the ARN decides which stored resource it addresses, and
    /// the refusals are this service's two for an ARN member, told apart by
    /// `error.errorCode` (see [`super::resource_arn`]): a gateway or a file share this
    /// service stores but holds no record of — one that was deleted, or never created — is
    /// that kind's own `<Resource>NotFound`, while a value this member does not accept is a
    /// malformed parameter with the supplied value quoted back. A tapepool ARN naming no
    /// stored pool is the latter ([`super::invalid_tape_pool`]), because this member is
    /// resolved to whichever kind the ARN spells rather than naming a pool outright.
    pub fn tags_of(&self, resource_arn: &str) -> Result<&[Tag], InvalidGatewayRequestException> {
        match tagged_kind(resource_arn)? {
            TaggedKind::Gateway => self
                .gateways
                .get(resource_arn)
                .map(|gateway| gateway.tags.as_slice())
                .ok_or_else(gateway_not_found),
            TaggedKind::FileShare => self
                .file_shares
                .get(resource_arn)
                .map(|share| share.tags.as_slice())
                .ok_or_else(file_share_not_found),
            TaggedKind::TapePool => self
                .tape_pools
                .get(resource_arn)
                .map(|pool| pool.tags.as_slice())
                .ok_or_else(|| invalid_tape_pool(resource_arn)),
        }
    }

    /// The tags of the resource `resource_arn` names, to be CHANGED in place, or the same
    /// refusal [`Self::tags_of`] states for that ARN.
    ///
    /// A tag lives on the record of its resource (see the module docs), so writing a
    /// resource's tags is writing that one record — reached here by the same single
    /// resolution a reading uses, so a write and a read can never disagree about which
    /// record an ARN addresses.
    pub fn tags_of_mut(
        &mut self,
        resource_arn: &str,
    ) -> Result<&mut Vec<Tag>, InvalidGatewayRequestException> {
        match tagged_kind(resource_arn)? {
            TaggedKind::Gateway => self
                .gateways
                .get_mut(resource_arn)
                .map(|gateway| &mut gateway.tags)
                .ok_or_else(gateway_not_found),
            TaggedKind::FileShare => self
                .file_shares
                .get_mut(resource_arn)
                .map(|share| &mut share.tags)
                .ok_or_else(file_share_not_found),
            TaggedKind::TapePool => self
                .tape_pools
                .get_mut(resource_arn)
                .map(|pool| &mut pool.tags)
                .ok_or_else(|| invalid_tape_pool(resource_arn)),
        }
    }

    /// Put on the resource `resource_arn` names every tag `tags` carries, or state the
    /// refusal that ARN states.
    ///
    /// A tag is a key-value PAIR and a key names at most one value on a resource (see the
    /// module docs), so a key the resource already carries takes the value the request
    /// brought and a key it does not carry is added — which is what makes adding the same
    /// tag twice leave the resource carrying it once. Every other tag it carries stays, and
    /// the tags stored are exactly what a reading of that record then reports.
    ///
    /// A resource carries at most [`MAX_TAGS_PER_RESOURCE`] tags, and the ceiling is
    /// applied to the RESULTANT tag set — the keys the resource would carry once the
    /// request's pairs are merged in — so an addition that only gives keys the resource
    /// already carries new values is stored even at the ceiling, while one that would leave
    /// it carrying more keys than the ceiling is refused and nothing is written at all: a
    /// refused call leaves the resource reporting exactly what it reported before.
    ///
    /// The request's own DISTINCT keys are counted first, before the resource is reached
    /// and before anything is copied: they are a lower bound on the resultant set, so a
    /// request naming more of them than a resource may carry can never be stored whatever
    /// the resource carries, and is refused without the work of merging.
    pub fn add_tags(
        &mut self,
        resource_arn: &str,
        tags: &[Tag],
    ) -> Result<(), InvalidGatewayRequestException> {
        let asked: BTreeSet<&str> = tags.iter().map(|tag| tag.key.as_str()).collect();
        if asked.len() > MAX_TAGS_PER_RESOURCE {
            return Err(too_many_tags());
        }
        let stored = self.tags_of_mut(resource_arn)?;
        // Keyed by tag key — the one total order a resource's tags have (see the module
        // docs) — so each pair the request carried costs ONE lookup rather than a walk of
        // the set, and the merge is linear in the tags the resource ends up with.
        let mut merged: BTreeMap<&str, Tag> = stored
            .iter()
            .map(|held| (held.key.as_str(), held.clone()))
            .collect();
        for tag in tags {
            merged.insert(tag.key.as_str(), tag.clone());
        }
        if merged.len() > MAX_TAGS_PER_RESOURCE {
            return Err(too_many_tags());
        }
        let merged: Vec<Tag> = merged.into_values().collect();
        *stored = merged;
        Ok(())
    }

    /// Drop from the resource `resource_arn` names exactly the tags whose key `keys` names,
    /// leaving every other tag it carries, or state the refusal that ARN states.
    ///
    /// A key is removed by its KEY alone — a tag is a key-value pair, so a key names at
    /// most one tag on a resource (see the module docs) and the value it held takes no part
    /// in the decision. A key the resource does not carry names nothing to drop, which is
    /// what makes a repeated removal of the same keys answer the same thing as the first.
    pub fn remove_tags(
        &mut self,
        resource_arn: &str,
        keys: &[String],
    ) -> Result<(), InvalidGatewayRequestException> {
        let tags = self.tags_of_mut(resource_arn)?;
        tags.retain(|tag| !keys.contains(&tag.key));
        Ok(())
    }
}

/// The page of `tags` a request asked for: the tags after `marker`, at most `limit` of
/// them, and the marker a caller passes back while tags remain.
///
/// The page is cut out of the tags ORDERED BY KEY, the one total order a resource's tags
/// have (see the module docs), so a marker positions in it the same way whatever the
/// stored order is and a walk reaches every tag exactly once. `Marker` is modelled
/// `@length(min: 1, max: 2000)` and a `TagKey` `@length(min: 1, max: 128)`, so a key is a
/// marker this operation may answer with.
pub fn tag_page(tags: &[Tag], marker: Option<&str>, limit: Option<i32>) -> Page<Tag> {
    let ordered: BTreeMap<String, Tag> = tags
        .iter()
        .map(|tag| (tag.key.clone(), tag.clone()))
        .collect();
    paginate(
        after_marker(&ordered, marker).map(|(key, tag)| (key.clone(), tag.clone())),
        limit,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{tape_pool_arn, TapePool, MAX_PAGE_LIMIT};
    use std::time::SystemTime;

    /// A region and account the ARNs below are built for: neither takes part in the
    /// reading.
    const REGION: &str = "us-west-2";

    fn tag(key: &str, value: &str) -> Tag {
        Tag {
            key: key.to_string(),
            value: value.to_string(),
        }
    }

    /// Every tag key one page carries, in the order the page reports them.
    fn keys(page: &Page<Tag>) -> Vec<String> {
        page.items.iter().map(|tag| tag.key.clone()).collect()
    }

    /// Store one custom tape pool carrying `tags` and answer its ARN: the kind of record a
    /// `ResourceARN` resolves to, chosen because a pool is keyed by its own ARN alone.
    fn stored_pool(
        store: &mut crate::state::ComAmazonawsStoragegatewayStoragegateway20130630State,
        pool_id: &str,
        tags: Vec<Tag>,
    ) -> String {
        let arn = tape_pool_arn(REGION, pool_id);
        store.tape_pools.insert(
            arn.clone(),
            TapePool {
                arn: arn.clone(),
                pool_id: pool_id.to_string(),
                name: "archive".to_string(),
                storage_class: "GLACIER".to_string(),
                retention_lock_type: "NONE".to_string(),
                retention_lock_time_in_days: 0,
                tags,
                status: "ACTIVE".to_string(),
                created_at: SystemTime::now(),
            },
        );
        arn
    }

    /// Walk `tags` one `limit`-sized page at a time, as a paginating caller does, and
    /// answer every key reached in order.
    fn walked(tags: &[Tag], limit: Option<i32>) -> Vec<String> {
        let mut reached = Vec::new();
        let mut marker: Option<String> = None;
        loop {
            let page = tag_page(tags, marker.as_deref(), limit);
            reached.extend(keys(&page));
            match page.next_marker {
                Some(next) => marker = Some(next),
                None => return reached,
            }
            assert!(
                reached.len() <= tags.len(),
                "pagination did not terminate, walked {} of {} tags",
                reached.len(),
                tags.len()
            );
        }
    }

    /// RULE: a page carries at most `Limit` tags in key order, answers a marker exactly
    /// while tags remain, and a walk of the pages reaches every tag of the resource once.
    #[test]
    fn a_tag_page_is_bounded_and_a_walk_reaches_every_tag() {
        let tags = vec![
            tag("team", "backup"),
            tag("cost-center", "4711"),
            tag("env", "prod"),
            tag("owner", "storage"),
            tag("backup:window", "02:00"),
        ];
        // The tags as a caller paging them sees them: key order, each key once.
        let mut expected: Vec<String> = tags.iter().map(|tag| tag.key.clone()).collect();
        expected.sort();

        // One tag per page, several pages, exactly as many as there are, more than there
        // are, none asked for, and a limit above the page ceiling.
        for limit in [
            Some(1),
            Some(2),
            Some(3),
            Some(tags.len() as i32),
            Some(tags.len() as i32 + 1),
            None,
            Some(MAX_PAGE_LIMIT + 1),
        ] {
            let reached = walked(&tags, limit);
            assert_eq!(
                reached, expected,
                "case Limit={limit:?}: a walk must reach every tag once in key order, got \
                 {reached:?}"
            );
            let page = tag_page(&tags, None, limit);
            let size = limit
                .unwrap_or(MAX_PAGE_LIMIT)
                .clamp(1, MAX_PAGE_LIMIT) as usize;
            assert!(
                page.items.len() <= size,
                "case Limit={limit:?}: a page carries at most {size} tags, got {:?}",
                keys(&page)
            );
            assert_eq!(
                page.next_marker.is_some(),
                tags.len() > size,
                "case Limit={limit:?}: a marker is owed exactly while tags remain, got {:?}",
                page.next_marker
            );
        }

        // A resource carrying no tag is one empty page and no marker.
        let empty = tag_page(&[], None, None);
        assert!(
            empty.items.is_empty() && empty.next_marker.is_none(),
            "case no tag: expected an empty page and no marker, got {:?}",
            keys(&empty)
        );
    }

    /// RULE: the tags read are the ones stored on the record the ARN names, and an ARN
    /// naming no stored resource states a refusal rather than an empty answer.
    #[test]
    fn the_tags_read_are_the_ones_on_the_named_record() {
        let mut store =
            crate::state::ComAmazonawsStoragegatewayStoragegateway20130630State::default();
        let tags = vec![tag("team", "backup"), tag("env", "prod")];
        let arn = stored_pool(&mut store, "pool-00001111", tags.clone());

        let read = store.tags_of(&arn).expect("the stored pool answers its tags");
        assert_eq!(
            read.iter().map(|tag| tag.key.clone()).collect::<Vec<_>>(),
            tags.iter().map(|tag| tag.key.clone()).collect::<Vec<_>>(),
            "case a stored pool: expected the tags the record carries, got {read:?}"
        );

        // A `ResourceARN` is resolved to whichever kind the ARN spells, so a tapepool ARN
        // naming no stored pool leaves that member holding a value it does not accept: the
        // malformed-parameter code, with the supplied ARN quoted back. Two pool ids, so the
        // message is the request's own value and not a constant.
        for pool_id in ["pool-0000FFFF", "pool-FFFFFFFFFFFFFFFFF"] {
            let missing = tape_pool_arn(REGION, pool_id);
            let refusal = store
                .tags_of(&missing)
                .expect_err("an ARN naming no stored pool is refused");
            let code = refusal
                .error
                .as_ref()
                .and_then(|error| error.error_code.clone());
            assert_eq!(
                code.as_deref(),
                Some(crate::state::ERROR_CODE_INVALID_PARAMETERS),
                "case the pool {pool_id}, which nothing created: expected the \
                 malformed-parameter code, got {refusal:?}"
            );
            assert_eq!(
                refusal.message.as_deref(),
                Some(format!("{missing} is not a valid tape pool").as_str()),
                "case the pool {pool_id}, which nothing created: expected the supplied ARN \
                 quoted back, got {:?}",
                refusal.message
            );
        }
    }

    /// RULE: adding tags puts every pair the request carried on the record the ARN names —
    /// a key it already carries takes the new value, a key it does not is added, and every
    /// other tag it carries stays — so a reading of that record then reports exactly those.
    #[test]
    fn adding_tags_puts_them_on_the_named_record_by_key() {
        let mut store =
            crate::state::ComAmazonawsStoragegatewayStoragegateway20130630State::default();
        let arn = stored_pool(&mut store, "pool-00002222", vec![tag("team", "backup")]);

        // (case, the tags added, what the record must carry afterwards)
        let rows: &[(&str, Vec<Tag>, Vec<Tag>)] = &[
            (
                "a key the record does not carry",
                vec![tag("env", "prod")],
                vec![tag("env", "prod"), tag("team", "backup")],
            ),
            (
                "a key it already carries, with another value",
                vec![tag("team", "archive")],
                vec![tag("env", "prod"), tag("team", "archive")],
            ),
            (
                "the same pair twice over, and a new one beside it",
                vec![tag("team", "archive"), tag("owner", "storage")],
                vec![
                    tag("env", "prod"),
                    tag("owner", "storage"),
                    tag("team", "archive"),
                ],
            ),
            (
                "no tag at all",
                Vec::new(),
                vec![
                    tag("env", "prod"),
                    tag("owner", "storage"),
                    tag("team", "archive"),
                ],
            ),
        ];
        for (case, added, expected) in rows {
            store
                .add_tags(&arn, added)
                .unwrap_or_else(|refusal| panic!("case {case}: expected a write, got {refusal:?}"));
            let read: Vec<Tag> = {
                let page = tag_page(
                    store.tags_of(&arn).expect("the stored pool answers its tags"),
                    None,
                    None,
                );
                page.items
            };
            let pairs: Vec<(String, String)> = read
                .iter()
                .map(|tag| (tag.key.clone(), tag.value.clone()))
                .collect();
            let wanted: Vec<(String, String)> = expected
                .iter()
                .map(|tag| (tag.key.clone(), tag.value.clone()))
                .collect();
            assert_eq!(
                pairs, wanted,
                "case {case}: expected the record to carry {wanted:?}, got {pairs:?}"
            );
        }
    }

    /// RULE: a resource carries at most the published maximum of tags, so an addition that
    /// would leave it carrying more is refused and writes nothing, while one that fills it
    /// to the maximum — and one that only changes a key it already carries — is stored.
    #[test]
    fn a_resource_carries_at_most_the_published_maximum_of_tags() {
        let mut store =
            crate::state::ComAmazonawsStoragegatewayStoragegateway20130630State::default();
        let arn = stored_pool(&mut store, "pool-00003333", Vec::new());

        // Exactly the maximum: the last tag the resource may carry is stored.
        let filled: Vec<Tag> = (0..MAX_TAGS_PER_RESOURCE)
            .map(|index| tag(&format!("key-{index:03}"), "v"))
            .collect();
        store
            .add_tags(&arn, &filled)
            .expect("an addition up to the maximum is stored");
        assert_eq!(
            store.tags_of(&arn).map(<[Tag]>::len).unwrap_or_default(),
            MAX_TAGS_PER_RESOURCE,
            "case at the maximum: expected {MAX_TAGS_PER_RESOURCE} tags stored, got {:?}",
            store.tags_of(&arn)
        );

        // One key past it, a key it carries beside one past it, a whole set past it on its
        // own, and the same set with a key repeated so that it still names more than the
        // maximum: each is refused in the service's own words for the refusal, and the tags
        // the resource carried are left exactly as they were.
        let before = store.tags_of(&arn).unwrap_or_default().to_vec();
        let whole_set_past: Vec<Tag> = (0..=MAX_TAGS_PER_RESOURCE)
            .map(|index| tag(&format!("over-{index:03}"), "v"))
            .collect();
        let mut repeated_past = whole_set_past.clone();
        repeated_past.push(tag("over-000", "again"));
        for (case, added) in [
            ("one key past the maximum", vec![tag("one-too-many", "v")]),
            (
                "a key it carries beside one past the maximum",
                vec![tag("key-000", "changed"), tag("one-too-many", "v")],
            ),
            ("a whole set past the maximum", whole_set_past),
            (
                "a set past the maximum with one key repeated",
                repeated_past,
            ),
        ] {
            let refusal = store
                .add_tags(&arn, &added)
                .expect_err("an addition past the maximum is refused");
            assert_eq!(
                refusal
                    .error
                    .as_ref()
                    .and_then(|error| error.error_code.clone())
                    .as_deref(),
                Some(crate::state::ERROR_CODE_INVALID_PARAMETERS),
                "case {case}: expected the malformed-parameter code, got {refusal:?}"
            );
            // The refusal states the resultant tag set and the ceiling it may not pass,
            // with no value the request carried in it — not the sentence the operation's
            // documentation states the allowance with.
            assert_eq!(
                refusal.message.as_deref(),
                Some(
                    format!(
                        "The resultant tag set must not have more than \
                         {MAX_TAGS_PER_RESOURCE} user tags."
                    )
                    .as_str()
                ),
                "case {case}: expected the tag-cap refusal sentence, got {:?}",
                refusal.message
            );
            let after = store.tags_of(&arn).unwrap_or_default().to_vec();
            assert_eq!(
                after.len(),
                before.len(),
                "case {case}: a refused addition writes nothing, got {after:?}"
            );
            assert!(
                after
                    .iter()
                    .zip(&before)
                    .all(|(now, then)| now.key == then.key && now.value == then.value),
                "case {case}: a refused addition leaves every tag as it was, got {after:?}"
            );
        }

        // A resource already at the maximum still takes a new VALUE for a key it carries:
        // that adds no tag.
        store
            .add_tags(&arn, &[tag("key-000", "changed")])
            .expect("changing a key the resource carries adds no tag");
        let changed = store
            .tags_of(&arn)
            .unwrap_or_default()
            .iter()
            .find(|held| held.key == "key-000")
            .map(|held| held.value.clone());
        assert_eq!(
            changed.as_deref(),
            Some("changed"),
            "case a key it carries at the maximum: expected the new value, got {changed:?}"
        );

        // The ceiling is the RESULTANT tag set's, so a request naming MORE pairs than the
        // maximum is stored when the keys it names, merged into the ones the resource
        // carries, still come to at most the maximum.
        let mut repeats: Vec<Tag> = (0..MAX_TAGS_PER_RESOURCE)
            .map(|index| tag(&format!("key-{index:03}"), "twice"))
            .collect();
        repeats.extend(
            (0..MAX_TAGS_PER_RESOURCE).map(|index| tag(&format!("key-{index:03}"), "thrice")),
        );
        store.add_tags(&arn, &repeats).unwrap_or_else(|refusal| {
            panic!(
                "case {} pairs naming {MAX_TAGS_PER_RESOURCE} keys: expected a write, got \
                 {refusal:?}",
                repeats.len()
            )
        });
        let held = store.tags_of(&arn).unwrap_or_default().to_vec();
        assert_eq!(
            held.len(),
            MAX_TAGS_PER_RESOURCE,
            "case a request repeating every key: the resultant set is the keys, expected \
             {MAX_TAGS_PER_RESOURCE} tags, got {held:?}"
        );
        assert!(
            held.iter().all(|tag| tag.value == "thrice"),
            "case a request repeating every key: the last pair for a key wins, got {held:?}"
        );
    }
}
