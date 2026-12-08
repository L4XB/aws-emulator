// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS this public registry PUBLISHES — for the registry itself and for every
//! repository in it — and the reading of a gallery host a client wrote a reference on.
//!
//! # What the two published URIs are
//!
//! `Registry$registryUri` is "The URI of a public registry. The URI contains a universal
//! prefix and the registry alias", and `Repository$repositoryUri` is "The URI for the
//! repository. You can use this URI for container image `push` and `pull` operations". The
//! UNIVERSAL PREFIX the first of those names is the whole authority: a public registry is ONE
//! global registry per account, addressed by its alias rather than by an account id and a
//! Region, so the authority is the fixed [`GALLERY_HOST_LABELS`] (`public`.`ecr`) over the
//! domain the gallery of this partition is served in ([`published_gallery_zone`]) — and
//! nothing else. No port, no account id, no `dkr` label and no Region label: that
//! `<account>.dkr.ecr.<region>` form belongs to the private registry, which is also why an
//! `ecr-public` ARN carries an empty region field.
//!
//! So what this registry publishes is composed from the partition alone
//! ([`published_gallery_authority`]), and from nothing a CALL brings with it: a `Host` or
//! `Forwarded` field is the client's own claim about where it dialled, and the socket this
//! process happens to be served on is an address of this deployment rather than the name the
//! API reports. Either of those would hand two readers of the same repository two different
//! URIs, embed a port in the registry component of an image name, and leave the value failing
//! every reading that tells a public-registry URI from a private one.
//!
//! The composition AWS documents stands over that authority: the registry's URI is the
//! authority scoped by the registry's own alias ([`registry_uri`]) — the alias AWS "displayed
//! in both the repository URL and the image URI used in the docker pull commands" — and a
//! repository's URI is the registry's URI followed by the repository name
//! ([`repository_uri`]). So a client splits registry from repository path exactly as it does
//! on AWS, recovers the alias it needs to compose a pull reference, and reads
//! `repositoryUri == registryUri + "/" + repositoryName` as a value that holds.
//!
//! # Reading a gallery host a client wrote
//!
//! A reference a client brings IN is the other side of this, and it is read no more narrowly
//! than it was before: the authority may be the universal prefix this registry publishes or a
//! public-registry name written in any other zone ([`names_the_public_gallery`], over
//! [`gallery_zone_of`]), or an address this emulator answers on
//! ([`names_this_emulator`]) — the endpoint a client pointed straight at this process, with or
//! without the fixed labels written over it. Both kinds resolve
//! ([`super::gallery_pull::parse_gallery_reference`]), so an image pushed to the URI the API
//! handed out is pulled back through a reference composed on it, and a container definition
//! written by hand in AWS's own spelling resolves to this gallery too. The alias segment that
//! follows the authority says WHICH public registry a reference names, and only this
//! registry's own alias is answered from its store.
//!
//! Nothing here is DIALLED outward: a pull is decided in process against what this registry
//! holds, so publishing the name AWS publishes costs no connection to a real endpoint — this
//! service opens no outbound client, resolves no name, and its one listener serves the catalog
//! logo assets ([`super::logo_socket`]) rather than the container-registry protocol, so no
//! `host:port` of this process is a push or pull target either. Every consumer of a published
//! URI inside this emulator resolves it through the reading above and stays inside.
//!
//! The URI is read per RESPONSE rather than stored with the repository, which keeps the
//! stored record free of any address; the owning account and the resource's identity are
//! reported beside it (`Repository$registryId`, `Repository$repositoryArn`) as LABELS built
//! from that record.

/// The two fixed labels every ECR Public registry authority AWS publishes LEADS with, as
/// `Registry$registryUri`'s "universal prefix" spells them (`public.ecr.<dns suffix>`, the
/// authority AWS serves its public gallery at).
///
/// They are fixed text rather than anything about the account or the Region: the account
/// appears only in `Repository$registryId` and the registry's alias in the path, and a
/// public registry is global, so no Region appears in the authority at all. They are what a
/// client reads to tell a public registry URI from a private
/// `<account>.dkr.ecr.<region>` one, which is why a reference written on such an authority is
/// read as naming this gallery ([`names_the_public_gallery`]).
pub const GALLERY_HOST_LABELS: [&str; 2] = ["public", "ecr"];

/// The domain AWS serves the public gallery of the commercial partition in — what follows the
/// fixed [`GALLERY_HOST_LABELS`] in [`super::GALLERY_HOST`].
pub const AWS_GALLERY_ZONE: &str = "aws";

/// The DNS domain each partition's public gallery is published in: the domain that follows the
/// fixed [`GALLERY_HOST_LABELS`] in the universal prefix of a registry in that partition.
///
/// One row, because the only public gallery AWS publishes is the commercial partition's, at
/// `public.ecr.aws`. It is a table rather than a bare constant so that a partition AWS gives a
/// gallery of its own (an isolated partition, whose services sit in a domain of that
/// partition's) is a ROW here, read by the one lookup below, rather than a second place where
/// an authority is composed.
const GALLERY_ZONES: [(&str, &str); 1] = [("aws", AWS_GALLERY_ZONE)];

/// `public.ecr.<zone>` — a public-registry host in `zone`: the authority layout AWS publishes
/// for a public registry, with the zone left open so the one reading of such a host
/// ([`gallery_zone_of`]) and the one composer of one are inverses — the gallery of this
/// partition is this layout over that partition's own domain
/// ([`published_gallery_authority`]), and a reference a client wrote may carry it over any
/// other.
pub fn gallery_host_in_zone(zone: &str) -> String {
    let [public, ecr] = GALLERY_HOST_LABELS;
    format!("{public}.{ecr}.{zone}")
}

/// The domain the public gallery this registry belongs to is published in: the domain
/// [`GALLERY_ZONES`] names for the partition this emulator serves — the partition of the ARNs
/// it mints ([`super::minted_arn_partition`]) — and the commercial partition's domain for a
/// partition AWS publishes no gallery of its own in, a public registry being one global
/// registry rather than a per-Region or per-partition resource.
pub fn published_gallery_zone() -> &'static str {
    let partition = super::minted_arn_partition();
    GALLERY_ZONES
        .iter()
        .find(|(named, _)| named.eq_ignore_ascii_case(&partition))
        .map_or(AWS_GALLERY_ZONE, |(_, zone)| *zone)
}

/// The AUTHORITY every URI this registry publishes is built on: the universal registry prefix
/// `public.ecr.<domain>` — the fixed [`GALLERY_HOST_LABELS`] over the domain this partition's
/// public gallery is served in ([`published_gallery_zone`]).
///
/// It is the SAME value for every reader and is composed from nothing a request states and
/// nothing this deployment is bound on: a public registry is addressed by its alias, so the
/// authority is a property of the service rather than of the call, and it carries no port —
/// a port in a published URI is a port in the registry component of an image name, which no
/// registry client accepts.
///
/// It is a NAME this API reports, and nothing in this emulator dials it. No code of this
/// service opens an outbound connection or resolves a name: a pull is decided in process, out
/// of what this registry holds ([`super::gallery_pull::serve_reference_pull`], which every
/// compute service in this tree asks), and that reading takes a reference composed on this
/// authority exactly as it takes one composed on an address of this process
/// ([`names_the_public_gallery`] beside [`names_this_emulator`]) — so an image pushed through
/// this API is pulled back through the URI the API handed out, without leaving the emulator.
/// Nor is the value a socket of this process in disguise: this service opens one listener, the
/// one serving the catalog logo assets ([`super::logo_socket`]), and nothing here speaks the
/// container-registry protocol, so no `host:port` of this emulator would be a push or pull
/// target either.
pub fn published_gallery_authority() -> String {
    gallery_host_in_zone(published_gallery_zone())
}

/// The host `authority` names UNDER every universal prefix it leads with — the address those
/// fixed labels were written over ([`gallery_zone_of`] applied until none is left), and the
/// host itself for an authority that leads with none.
///
/// What makes the reading of an arriving reference one question: a reference a client wrote on
/// a public-registry authority is judged by the address those labels stand over
/// ([`names_this_emulator`]), so a caller that composed the fixed labels over an address of
/// this process is talking to this gallery.
/// Any `:port` belongs to the address rather than to the name and is removed with it
/// (`service_common::data_plane_addressing::host_only`).
fn address_under_the_universal_prefix(authority: &str) -> &str {
    let mut host = ::service_common::data_plane_addressing::host_only(authority);
    // Each reading strips at least the two fixed labels, so the walk is bounded by the host's
    // own length rather than by how deeply a caller wrote them.
    while let Some(zone) = gallery_zone_of(host) {
        host = zone;
    }
    host
}

/// The zone a public-registry authority is served in — what follows the fixed
/// [`GALLERY_HOST_LABELS`] — and `None` for an authority that does not lead with them, which
/// names no public registry.
///
/// The ONE reading of such an authority, and the inverse of the one composer of one
/// ([`gallery_host_in_zone`]): the gallery AWS serves and one a client wrote in a zone of its
/// own differ only in that zone, so both read back as naming a public registry.
///
/// Any `:port` belongs to the address rather than to the name and is removed first
/// (`service_common::data_plane_addressing::host_only`); the labels are compared without
/// regard to case, as a host is.
pub fn gallery_zone_of(authority: &str) -> Option<&str> {
    let mut rest = ::service_common::data_plane_addressing::host_only(authority);
    for fixed in GALLERY_HOST_LABELS {
        let (label, tail) = rest.split_once('.')?;
        if !label.eq_ignore_ascii_case(fixed) {
            return None;
        }
        rest = tail;
    }
    (!rest.is_empty()).then_some(rest)
}

/// Whether `authority` names an ECR Public registry: an authority leading with the fixed
/// [`GALLERY_HOST_LABELS`] over a zone ([`gallery_zone_of`]).
///
/// The gallery AWS serves ([`super::GALLERY_HOST`]) is such a name, which is what lets a
/// container reference a client wrote BY HAND — the form a container definition written for
/// AWS carries, and the form every URI this registry publishes takes — be read as addressing
/// this gallery ([`super::gallery_pull::parse_gallery_reference`]) — the alias segment that
/// follows then says WHICH public registry it names, and only this registry's own alias is
/// answered.
pub fn names_the_public_gallery(authority: &str) -> bool {
    gallery_zone_of(authority).is_some()
}

/// `<authority>/<registry alias>` — `Registry$registryUri`, "The URI of a public registry. The
/// URI contains a universal prefix and the registry alias": the universal prefix this registry
/// is published on ([`published_gallery_authority`]) scoped by the account's primary alias,
/// which is what makes the value name WHICH public registry a client is talking to.
pub fn registry_uri(gallery_authority: &str, registry_alias: &str) -> String {
    format!(
        "{}/{registry_alias}",
        gallery_authority.trim_end_matches('/')
    )
}

/// `<registry URI>/<repository name>` — the URI a client pushes the repository
/// `repository_name` to and pulls it from.
///
/// The repository's own name is appended to the registry's URI exactly as AWS appends it,
/// including any `a/b/c` namespacing the modelled `RepositoryName` pattern admits, so a
/// client composes the same tag, digest or registry path on what it was handed.
pub fn repository_uri(registry_uri: &str, repository_name: &str) -> String {
    format!("{registry_uri}/{repository_name}")
}

/// Whether `host` — a `host[:port]`, with or without a universal prefix written over it —
/// names an address THIS emulator answers on.
///
/// Part of the READING of a reference a client brings in, beside
/// [`names_the_public_gallery`]: a client may have dialled this emulator's own endpoint and
/// composed a reference on that address, and such a reference names this gallery as readily as
/// one written on the universal prefix, so a push and the pull that follows it agree however
/// the client spelled the registry.
///
/// Every reading is the tree's own, and each is an address this emulator really answers on:
/// the LOOPBACK interface the core binds its listeners on
/// (`service_common::data_plane_addressing::names_the_loopback_interface`, which admits every
/// spelling of that interface and every name under the zone RFC 6761 reserves for it), the
/// host of the base this emulator reports while it is served on no
/// port at all ([`::smithy_server_runtime::UNSERVED_URL_BASE`], a name RFC 6761 reserves so
/// nothing resolves it), and the interface an operator bound this emulator on
/// ([`::emulator_server::bind_address_from_env`]) — the last only when that bind names ONE
/// address, since a wildcard bind names every interface and so says nothing about which
/// registry a reference addresses. That last point is why
/// `service_common::data_plane_addressing::host_names_the_bound_interface` is not the reading
/// here: it admits ANY host on a wildcard bind, which is right for deciding whether a request
/// reached a socket of this emulator and wrong for deciding whose registry a reference names.
///
/// Any `:port` is removed first ([`::service_common::data_plane_addressing::host_only`]): a
/// client may have dialled this emulator's own socket and written its port into a reference,
/// and it is the host that says whose registry a reference addresses.
pub fn names_this_emulator(host: &str) -> bool {
    // A PUBLIC-REGISTRY authority is an address of this emulator exactly when the zone it is
    // served in is one — the fixed labels written over an address of this emulator
    // ([`address_under_the_universal_prefix`]) — while the gallery AWS serves and any other
    // registry's name are served in a zone that names nothing here.
    let host = address_under_the_universal_prefix(host);
    if ::service_common::data_plane_addressing::names_the_loopback_interface(host) {
        return true;
    }
    let unserved = ::service_common::data_plane_addressing::url_authority(
        ::smithy_server_runtime::UNSERVED_URL_BASE,
    );
    if host.eq_ignore_ascii_case(unserved) {
        return true;
    }
    let Ok(bound) = ::emulator_server::bind_address_from_env() else {
        return false;
    };
    !bound.is_unspecified()
        && host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<::std::net::IpAddr>()
            .is_ok_and(|named| named == bound)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{default_registry_alias, GALLERY_HOST};

    /// The alias this emulator's registry is assigned, which the composition rows scope a
    /// registry URI by.
    fn alias() -> String {
        default_registry_alias(::engine::EMULATOR_ACCOUNT_ID)
    }

    #[test]
    fn the_published_authority_is_the_universal_prefix_of_this_partition() {
        // RULE: the authority every URI this registry publishes carries is the universal
        // registry prefix — the two fixed labels over the domain this partition's public
        // gallery is served in — and nothing else: no port, no account, no Region.
        let published = published_gallery_authority();
        let [public, ecr] = GALLERY_HOST_LABELS;
        assert_eq!(
            published,
            gallery_host_in_zone(published_gallery_zone()),
            "expected {public}.{ecr}. over this partition's gallery domain, got {published:?}"
        );
        assert_eq!(
            published, GALLERY_HOST,
            "expected the authority AWS publishes a public registry at, got {published:?}"
        );
        // The partition the lookup is made for is the one the ARNs reported beside the URI
        // are written in, so the two cannot name different partitions.
        let minted = crate::state::minted_arn_partition();
        assert_eq!(
            published_gallery_zone(),
            GALLERY_ZONES
                .iter()
                .find(|(partition, _)| *partition == minted)
                .map(|(_, zone)| *zone)
                .unwrap_or(AWS_GALLERY_ZONE),
            "expected the gallery domain of the partition {minted:?} this emulator mints ARNs \
             in, got {:?}",
            published_gallery_zone()
        );
        // It is an authority and nothing else, and it carries no port: a port here is a port
        // inside the registry component of an image name.
        assert!(
            ::service_common::data_plane_addressing::is_host_shaped(&published)
                && !published.contains('/')
                && !published.contains('@')
                && !published.contains(':'),
            "expected a bare host with no port, got {published:?}"
        );
        // Its first two labels are literally the fixed ones, over a non-empty domain.
        let labels: Vec<&str> = published.split('.').collect();
        assert!(
            labels.len() > 2 && labels[0] == public && labels[1] == ecr && !labels[2].is_empty(),
            "expected {public}.{ecr}.<domain>, got {published:?}"
        );
        // Nothing of the private registry's addressing, and nothing of the account or a
        // Region, appears in it.
        for forbidden in [
            "dkr",
            ::engine::EMULATOR_ACCOUNT_ID,
            crate::state::API_REGION,
        ] {
            assert!(
                !published.contains(forbidden),
                "expected no {forbidden:?} in the published authority, got {published:?}"
            );
        }
        // Publishing is a function of the partition alone, so asking again answers the same
        // authority.
        assert_eq!(
            published,
            published_gallery_authority(),
            "expected the same authority on every read, got {published:?}"
        );
    }

    #[test]
    fn a_reference_on_the_published_authority_is_this_gallerys_to_answer() {
        // Every consumer of a published URI inside this emulator resolves it through the one
        // reading of a container reference, which decides a pull from what this registry holds
        // rather than by connecting anywhere. So a reference composed on what was published is
        // read as naming this gallery — the property that keeps a push and the pull after it
        // inside the emulator — and so is one composed on an address of this process, which a
        // client that dialled this emulator directly may still be holding.
        let published = published_gallery_authority();
        let alias = alias();
        let rows = [
            ("the authority this registry publishes", published.clone()),
            (
                "the gallery AWS serves, as a hand-written reference spells it",
                GALLERY_HOST.to_string(),
            ),
            (
                "an address of this process a client dialled",
                "127.0.0.1:9297".to_string(),
            ),
            (
                "the fixed labels over an address of this process",
                gallery_host_in_zone(::service_common::data_plane_addressing::LOOPBACK_ZONE),
            ),
        ];
        for (case, authority) in rows {
            let reference = format!("{authority}/{alias}/team/app:latest");
            let parsed = super::super::gallery_pull::parse_gallery_reference(&reference)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected {reference:?} to name this gallery")
                });
            assert_eq!(
                (
                    parsed.registry_alias.as_str(),
                    parsed.repository_name.as_str()
                ),
                (alias.as_str(), "team/app"),
                "case {case:?}: expected the alias and repository the reference names, got \
                 {parsed:?}"
            );
        }
        // A registry of somebody else's is still nothing this gallery answers for, whatever
        // this service publishes.
        for foreign in ["quay.io", "000000000000.dkr.ecr.us-east-1.amazonaws.com"] {
            let reference = format!("{foreign}/{alias}/team/app:latest");
            assert!(
                super::super::gallery_pull::parse_gallery_reference(&reference).is_none(),
                "case {foreign:?}: expected no reference into this gallery, got one"
            );
        }
    }

    #[test]
    fn the_gallery_aws_serves_is_named_by_the_fixed_labels_and_its_own_zone() {
        // The host AWS publishes the gallery at is the fixed prefix over AWS's own zone, so
        // the one reading of such an authority recognises it.
        let [public, ecr] = GALLERY_HOST_LABELS;
        assert_eq!(
            gallery_zone_of(GALLERY_HOST),
            Some(AWS_GALLERY_ZONE),
            "expected {GALLERY_HOST:?} to lead with {public}.{ecr}. and name its own zone"
        );
        assert!(
            names_the_public_gallery(GALLERY_HOST),
            "expected {GALLERY_HOST:?} to name a public registry"
        );
        // The one composer of such a host and the one reading of it are inverses, so the
        // gallery AWS serves is recognised however it is spelled.
        assert_eq!(
            gallery_host_in_zone(AWS_GALLERY_ZONE),
            GALLERY_HOST,
            "expected the composer to spell the gallery AWS serves"
        );
    }

    #[test]
    fn an_authority_that_names_no_public_registry_is_told_from_one_that_does() {
        // The rows span the authorities a container reference can carry: the gallery AWS
        // serves, another registry altogether, an Amazon ECR private registry host, and the
        // prefix written without a zone behind it.
        let cases: [(&str, bool); 8] = [
            (GALLERY_HOST, true),
            ("PUBLIC.ECR.AWS", true),
            ("public.ecr.gallery.example", true),
            ("public.ecr.aws:443", true),
            ("public.ecr.", false),
            ("public.ecr", false),
            ("000000000000.dkr.ecr.us-east-1.amazonaws.com", false),
            ("quay.io", false),
        ];
        for (authority, expected) in cases {
            let named = names_the_public_gallery(authority);
            assert_eq!(
                named, expected,
                "case {authority:?}: expected names_the_public_gallery to be {expected}, got \
                 {named}"
            );
        }
    }

    #[test]
    fn an_address_this_emulator_answers_on_is_told_from_one_it_does_not() {
        // The rows span the hosts a reference a client brings in can carry — the loopback
        // forms a core listener admits, with and without a port, the base the emulator reports
        // while it is served on no port at all, and those same addresses with the universal
        // prefix written over them — against the registry hosts a reference names instead: the
        // gallery AWS serves, a public-registry name served in somebody else's zone, another
        // registry altogether, and an Amazon ECR private registry host.
        let cases: [(&str, bool); 14] = [
            ("127.0.0.1:9297", true),
            ("127.0.0.1", true),
            ("127.3.2.1:8443", true),
            ("localhost:39355", true),
            ("[::1]:9297", true),
            ("emulator.invalid", true),
            ("public.ecr.localhost:9297", true),
            ("PUBLIC.ECR.LOCALHOST", true),
            ("public.ecr.emulator.invalid", true),
            (GALLERY_HOST, false),
            ("public.ecr.gallery.example", false),
            ("quay.io", false),
            ("000000000000.dkr.ecr.us-east-1.amazonaws.com", false),
            ("10.1.2.3:5000", false),
        ];
        for (host, expected) in cases {
            let answered = names_this_emulator(host);
            assert_eq!(
                answered, expected,
                "case {host:?}: expected names_this_emulator to be {expected}, got {answered}"
            );
        }
    }

    #[test]
    fn a_public_registry_name_reads_back_as_the_zone_it_was_composed_over() {
        // The READING side's inverse pair, which is what lets a reference a client wrote BY
        // HAND on a public-registry authority be recognised: the one composer of such a host
        // and the one reading of one answer each other. The rows span the zones such a name
        // can carry — AWS's own gallery zone, a zone of an operator's own, the loopback zone,
        // and a zone that merely carries those labels further in.
        let cases: [&str; 4] = [
            AWS_GALLERY_ZONE,
            "gallery.internal.example",
            ::service_common::data_plane_addressing::LOOPBACK_ZONE,
            "gallery.public.ecr.example",
        ];
        for zone in cases {
            let composed = gallery_host_in_zone(zone);
            assert_eq!(
                gallery_zone_of(&composed).map(str::to_string),
                Some(zone.to_string()),
                "case {zone:?}: expected {composed:?} to read back as {zone:?}"
            );
            assert!(
                names_the_public_gallery(&composed),
                "case {zone:?}: expected {composed:?} to name a public registry"
            );
        }
    }

    #[test]
    fn a_repository_uri_extends_the_registry_uri_it_is_held_in() {
        // The rows span what the composition generalises over: the authority this service
        // publishes, crossed with the repository-name forms the modelled `RepositoryName`
        // pattern admits — including the `a/b/c` namespacing it allows, which is appended
        // whole.
        let authority = published_gallery_authority();
        let names = ["ab", "nginx", "team.app", "project-a/nginx-web-app"];
        let alias = alias();
        let authority = authority.as_str();
        let registry = registry_uri(authority, &alias);
        assert_eq!(
            registry,
            format!("{authority}/{alias}"),
            "expected the registry URI to be the universal prefix scoped by the alias, got \
             {registry:?}"
        );
        for name in names {
            let uri = repository_uri(&registry, name);
            assert_eq!(
                uri,
                format!("{registry}/{name}"),
                "case {name:?}: expected the repository URI under the registry URI, got {uri:?}"
            );
            // The authority half is what a client reads as the registry, and the rest is the
            // path it extends: the alias that says which public registry holds the
            // repository, then the repository's own name.
            let (dialled, path) = uri
                .split_once('/')
                .unwrap_or_else(|| panic!("case {name:?}: {uri:?} names no path"));
            assert_eq!(
                dialled, authority,
                "case {name:?}: expected the published authority first, got {dialled:?}"
            );
            assert!(
                names_the_public_gallery(dialled),
                "case {name:?}: expected a public-registry authority, got {dialled:?}"
            );
            assert_eq!(
                path,
                format!("{alias}/{name}"),
                "case {name:?}: expected the alias-scoped repository path, got {path:?}"
            );
            // A reference composed on what was published reads back as naming this gallery,
            // which is what keeps a pull working.
            let reference = format!("{uri}:latest");
            let parsed = super::super::gallery_pull::parse_gallery_reference(&reference)
                .unwrap_or_else(|| {
                    panic!("case {name:?}: expected {reference:?} to name this gallery")
                });
            assert_eq!(
                (parsed.registry_alias.as_str(), parsed.repository_name.as_str()),
                (alias.as_str(), name),
                "case {name:?}: expected the alias and repository the URI names, got {parsed:?}"
            );
        }
    }
}
