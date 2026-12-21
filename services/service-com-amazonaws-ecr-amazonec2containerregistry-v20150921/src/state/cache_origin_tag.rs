// SPDX-License-Identifier: CC0-1.0

//! What the tag a pull through cache publishes a cached image under carries.
//!
//! A repository Amazon ECR creates while populating a pull through cache is created FROM the
//! repository creation template covering its name whose `appliedFor` names
//! `PULL_THROUGH_CACHE` ([`super::creation_template`]), so the tag that import writes lives in
//! a repository carrying the `imageTagMutability` that template authored and the exclusion
//! filters that go with it — which is what decides whether a later push may aim another
//! manifest at that tag.
//!
//! These tests pin that reading at the level the import itself writes: which template the
//! created repository is born from, and what the repository then answers about the tag the
//! cached image is published under.

use super::*;

/// The Region whose registry the rule and the template below belong to.
const REGION: &str = "us-east-1";

/// The prefix the rule caches under, which is also the template's prefix.
const PREFIX: &str = "hub";

/// The repository the cached reference names under [`PREFIX`], and the release of it the pull
/// asks for: a repository the mirrored namespace publishes, so the upstream has an image to
/// cache (`super::registry_pull`).
const CACHED_REPOSITORY: &str = "hub/library/busybox";

/// See [`CACHED_REPOSITORY`].
const CACHED_TAG: &str = "1";

/// A store holding the pull through cache rule for [`PREFIX`], and the template `template`
/// where a row authors one.
fn store_with(
    template: Option<CreationTemplate>,
) -> ComAmazonawsEcrAmazonec2containerregistryV20150921State {
    let mut store = ComAmazonawsEcrAmazonec2containerregistryV20150921State::default();
    store.pull_through_cache_rules.insert(
        cache_rule_key(REGION, PREFIX),
        PullThroughCacheRule {
            ecr_repository_prefix: Some(PREFIX.to_string()),
            upstream_registry_url: Some("registry-1.docker.io".to_string()),
            ..PullThroughCacheRule::default()
        },
    );
    if let Some(template) = template {
        store
            .creation_templates
            .insert(template.prefix.clone(), template);
    }
    store
}

/// A template of [`PREFIX`] applying to `applied_for`, authoring the tag mutability `setting`
/// with `filters`, and tagging what it creates.
fn template(
    applied_for: &[&str],
    setting: &str,
    filters: Vec<ImageTagMutabilityExclusionFilter>,
) -> CreationTemplate {
    CreationTemplate {
        prefix: PREFIX.to_string(),
        description: None,
        encryption_config: default_template_encryption(),
        resource_tags: vec![Tag {
            key: "cached-by".to_string(),
            value: "template".to_string(),
        }],
        image_tag_mutability: setting.to_string(),
        image_tag_mutability_exclusion_filters: filters,
        repository_policy: None,
        lifecycle_policy: None,
        applied_for: applied_for.iter().map(|value| value.to_string()).collect(),
        custom_role_arn: None,
        created_at: SystemTime::UNIX_EPOCH,
        updated_at: SystemTime::UNIX_EPOCH,
    }
}

/// One exclusion filter naming the tags `filter` covers.
fn wildcard(filter: &str) -> ImageTagMutabilityExclusionFilter {
    ImageTagMutabilityExclusionFilter {
        filter_type: "WILDCARD".to_string(),
        filter: filter.to_string(),
    }
}

/// Cache the covered reference and answer the repository it was cached into.
fn given_cached_repository(
    store: &mut ComAmazonawsEcrAmazonec2containerregistryV20150921State,
    case: &str,
) -> Repo {
    let imported = registry_pull::import_covered_image(
        store,
        REGION,
        CACHED_REPOSITORY,
        Some(CACHED_TAG),
        SystemTime::UNIX_EPOCH,
    );
    assert!(
        matches!(imported, registry_pull::CacheImport::Imported(_)),
        "case {case:?}: expected the upstream image to be cached, got {imported:?}"
    );
    store
        .repository(REGION, CACHED_REPOSITORY)
        .unwrap_or_else(|_| panic!("case {case:?}: the import must have created the repository"))
        .clone()
}

#[test]
fn the_repository_a_cache_creates_is_born_from_the_template_covering_it() {
    // (case, the template the registry holds, the tag mutability the created repository
    // carries, whether a push may then move the tag the cached image is published under)
    let cases: Vec<(&str, Option<CreationTemplate>, &str, bool)> = vec![
        (
            "no template at all",
            None,
            DEFAULT_IMAGE_TAG_MUTABILITY,
            true,
        ),
        (
            "a template applying to this scenario",
            Some(template(
                &[creation_template::PULL_THROUGH_CACHE],
                "IMMUTABLE",
                Vec::new(),
            )),
            "IMMUTABLE",
            false,
        ),
        (
            "a template applying to another scenario alone",
            Some(template(
                &[creation_template::CREATE_ON_PUSH],
                "IMMUTABLE",
                Vec::new(),
            )),
            DEFAULT_IMAGE_TAG_MUTABILITY,
            true,
        ),
        (
            "a template whose exclusion filter covers the cached tag",
            Some(template(
                &[creation_template::PULL_THROUGH_CACHE],
                "IMMUTABLE_WITH_EXCLUSION",
                vec![wildcard("1*")],
            )),
            "IMMUTABLE_WITH_EXCLUSION",
            true,
        ),
        (
            "a template whose exclusion filter covers another tag",
            Some(template(
                &[creation_template::PULL_THROUGH_CACHE],
                "IMMUTABLE_WITH_EXCLUSION",
                vec![wildcard("snap-*")],
            )),
            "IMMUTABLE_WITH_EXCLUSION",
            false,
        ),
    ];

    for (case, authored, expected_mutability, expected_movable) in cases {
        let mut store = store_with(authored.clone());
        let repository = given_cached_repository(&mut store, case);

        assert_eq!(
            repository.image_tag_mutability, expected_mutability,
            "case {case:?}: expected the created repository to carry {expected_mutability}, got \
             {:?}",
            repository.image_tag_mutability
        );
        let tagged = repository.digest_of_tag(CACHED_TAG).cloned();
        assert!(
            tagged.is_some_and(|digest| repository.images.contains_key(&digest)),
            "case {case:?}: the cached image must be published under the tag the pull asked \
             for, got {:?}",
            repository.tag_index
        );
        let movable = repository.tag_is_mutable(CACHED_TAG);
        assert_eq!(
            movable, expected_movable,
            "case {case:?}: expected a push to be able to move the cached tag = \
             {expected_movable}, got {movable}"
        );
        // The settings a template defines are applied TOGETHER with its mutability, so the
        // metadata tags it states are on the created repository too.
        let expected_tags = authored.map_or_else(Vec::new, |authored| {
            if authored
                .applied_for
                .iter()
                .any(|value| value == creation_template::PULL_THROUGH_CACHE)
            {
                authored.resource_tags
            } else {
                Vec::new()
            }
        });
        assert_eq!(
            repository
                .tags
                .iter()
                .map(|tag| (tag.key.clone(), tag.value.clone()))
                .collect::<Vec<_>>(),
            expected_tags
                .iter()
                .map(|tag| (tag.key.clone(), tag.value.clone()))
                .collect::<Vec<_>>(),
            "case {case:?}: expected the created repository to carry the template's resource \
             tags, got {:?}",
            repository.tags
        );
    }
}
