// SPDX-License-Identifier: CC0-1.0

//! The catalog of metered products this service offers for usage-based licensing.
//!
//! A metered product is a third-party application whose licences a license endpoint of this
//! service serves and meters. WHICH products can be metered is the service's own published
//! catalog — identical for every caller and unchanged by any call — so it lives here as a
//! constant rather than in the per-engine store, the way another service's published
//! version or bundle catalog does. A license endpoint's OWN metered products are a subset
//! of this catalog, each named by the `productId` of one of its rows.
//!
//! The catalog is published BY FAMILY: a family is one application, the vendor that
//! publishes it, the one licence-server port that application's licence client dials, and
//! the releases of it this service meters. A row of the listing is one release of one
//! family, so the two properties a client reads off a row — the family it groups by and the
//! port it configures its renderer with — are the family's, not the row's, and cannot drift
//! between two releases of one application.
//!
//! One catalog, two readers: a PUBLISHING reader ([`available_metered_product_ids`], what
//! the listing pages) serves the rows as published, and a QUESTION-ANSWERING reader
//! ([`available_metered_product`]) answers whether a product id names a row at all.

/// The prefix every published family name carries.
///
/// A family is not the bare application name: the service publishes the application under
/// this prefix, so a client grouping or matching on `family` matches a prefixed name. The
/// prefix is part of the published value for EVERY row, which is why no row spells its own
/// family — [`AvailableMeteredProduct::family`] derives it for all of them.
pub const METERED_PRODUCT_FAMILY_PREFIX: &str = "product-";

/// One application this service meters licences for, with every release of it it offers.
///
/// The family owns what every one of its releases reports the same: the vendor that
/// publishes the application and the port that application's licence client dials. A
/// release owns only its own release number, so a port or a vendor cannot differ between
/// two releases of one application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeteredProductFamily {
    /// The application, as the first segment of each of its product ids spells it: the part
    /// of `MeteredProductId` before the first hyphen.
    pub application: &'static str,
    /// The vendor that publishes the application.
    pub vendor: &'static str,
    /// The port this application's licences are served on: the port its own licence client
    /// dials, which is the vendor's published licence-server port for it. Inside the
    /// modelled `PortNumber` range (1024..65535).
    pub port: i32,
    /// The releases of the application this service meters, as the vendor numbers them and
    /// oldest first. A release is spelled in full: an application whose vendor numbers a
    /// release `<major>.<minor>` is published under that whole number, since a licence is
    /// issued for the release a client runs rather than for a major line.
    pub releases: &'static [&'static str],
}

impl MeteredProductFamily {
    /// Every release of this family as its own catalog row, oldest first, appended to
    /// `rows`.
    ///
    /// Written as a plain loop rather than through iterator adapters: this crate's library
    /// is linked into a binary that carries every service of this workspace, so a body that
    /// needs no adapter of its own does not compile one.
    pub fn extend_products(&self, rows: &mut Vec<AvailableMeteredProduct>) {
        for release in self.releases {
            rows.push(AvailableMeteredProduct {
                application: self.application,
                release,
                vendor: self.vendor,
                port: self.port,
            });
        }
    }

    /// The release of this family that `release` names, or `None` when it meters none.
    pub fn product(&self, release: &str) -> Option<AvailableMeteredProduct> {
        for published in self.releases {
            if *published == release {
                return Some(AvailableMeteredProduct {
                    application: self.application,
                    release: published,
                    vendor: self.vendor,
                    port: self.port,
                });
            }
        }
        None
    }
}

/// One product this service offers for metering, as the model's `MeteredProductSummary`
/// reports it.
///
/// The row is one release of one family, so it stores the release and carries its family's
/// vendor and port; both the `productId` and the `family` it reports are DERIVED from the
/// application and the release, so neither can drift from the other
/// (`smithy_query(query="shape", shape="MeteredProductSummary")` declares all four
/// members).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AvailableMeteredProduct {
    /// The application this row offers a release of.
    pub application: &'static str,
    /// The release of that application, as its vendor numbers it.
    pub release: &'static str,
    /// The vendor that publishes the application.
    pub vendor: &'static str,
    /// The port the application's licences are served on.
    pub port: i32,
}

impl AvailableMeteredProduct {
    /// The product id, as `MeteredProductId` spells one: `<application>-<release>`, the
    /// pattern `^[0-9a-z]{1,32}-[.0-9a-z]{1,32}$` — whose second segment admits dots
    /// because it is the product's release, and admits no hyphen, so the first hyphen
    /// separates the application from the release.
    pub fn product_id(&self) -> String {
        format!("{}-{}", self.application, self.release)
    }
    /// The family this row belongs to, as the service publishes it: the application under
    /// [`METERED_PRODUCT_FAMILY_PREFIX`], so every release of one application shares it.
    pub fn family(&self) -> String {
        format!("{METERED_PRODUCT_FAMILY_PREFIX}{}", self.application)
    }
    /// This row as the summary a response carries.
    ///
    /// The ONE place a catalog row becomes a `MeteredProductSummary`, so every operation
    /// that reports a metered product reports the same four values for it.
    pub fn summary(&self) -> crate::ops::types::MeteredProductSummary {
        crate::ops::types::MeteredProductSummary {
            product_id: self.product_id(),
            family: self.family(),
            vendor: self.vendor.to_string(),
            port: self.port,
        }
    }
}

/// Every application this service meters, in the order it publishes them.
///
/// The order is the PUBLICATION order, not an order this module computes: the families
/// follow one another in the order the service publishes them (which is not alphabetical),
/// and within a family the releases run oldest first. That order is what the listing pages
/// over, so it is stored here as written rather than sorted on the way out.
///
/// Source: the AWS Deadline Cloud usage-based licensing catalog as the service publishes
/// it — the applications whose licences it meters, the releases of each one it offers, the
/// vendor that publishes each application, and the licence-server port that application's
/// licence client dials: the Autodesk network licence manager (2702 for Maya, 2704 for 3ds
/// Max, 2701 for Arnold), SideFX's `sesinetd` (1715 for Houdini itself, 1716 for Karma and
/// 1717 for Mantra, the two renderers it ships, each licensed on its own port), the ISV port
/// of the Foundry licence server (6101) for Nuke, the Maxon licence server (7054 for
/// Redshift, 7055 for Red Giant, 7057 for Cinema 4D — one port per application, as that
/// vendor publishes them) and the Chaos licence server (30304) for V-Ray. An application
/// this service does not meter licences for is published nowhere in this table, whatever
/// else its vendor sells, and a release it does not meter is published in no family.
/// The row's shape is the model's
/// (`smithy_query(query="shape", shape="MeteredProductSummary")`): `productId` names a
/// release of an application, so a family appears once per release it is offered for, and
/// both `family` and `productId` are derived from it
/// ([`AvailableMeteredProduct::family`], [`AvailableMeteredProduct::product_id`]) rather
/// than spelled per row.
///
/// Nothing outside that catalog belongs here: a product id the service does not publish
/// names no application whose licences it could meter, so a request naming one is
/// unsupported rather than merely unknown to this table. Nothing is missing from it
/// either — a release dropped here is a release a client cannot discover and therefore
/// cannot license, and these rows are what `ListAvailableMeteredProducts` pages.
pub const AVAILABLE_METERED_PRODUCT_FAMILIES: &[MeteredProductFamily] = &[
    MeteredProductFamily {
        application: "nuke",
        vendor: "foundry",
        port: 6101,
        releases: &["13", "14", "15", "16", "17"],
    },
    MeteredProductFamily {
        application: "maya",
        vendor: "autodesk",
        port: 2702,
        releases: &["2023", "2024", "2025", "2026", "2027"],
    },
    MeteredProductFamily {
        application: "arnold",
        vendor: "autodesk",
        port: 2701,
        releases: &["7.1", "7.2", "7.3", "7.4"],
    },
    MeteredProductFamily {
        application: "houdini",
        vendor: "sidefx",
        port: 1715,
        releases: &["19.5", "20.0", "20.5", "21.0", "22.0"],
    },
    MeteredProductFamily {
        application: "karma",
        vendor: "sidefx",
        port: 1716,
        releases: &["19.5", "20.0", "20.5", "21.0", "22.0"],
    },
    MeteredProductFamily {
        application: "mantra",
        vendor: "sidefx",
        port: 1717,
        releases: &["19.5", "20.0", "20.5", "21.0", "22.0"],
    },
    MeteredProductFamily {
        application: "3dsmax",
        vendor: "autodesk",
        port: 2704,
        releases: &["2025", "2026"],
    },
    MeteredProductFamily {
        application: "redshift",
        vendor: "maxon",
        port: 7054,
        releases: &["2025", "2026", "2027"],
    },
    MeteredProductFamily {
        application: "cinema4d",
        vendor: "maxon",
        port: 7057,
        releases: &["2025", "2026", "2027"],
    },
    MeteredProductFamily {
        application: "redgiant",
        vendor: "maxon",
        port: 7055,
        releases: &["2025"],
    },
    MeteredProductFamily {
        application: "vray",
        vendor: "chaos",
        port: 30304,
        releases: &["7"],
    },
];

/// Every product this service offers for metering, in the order it publishes them: each
/// family's releases, oldest first, the families in publication order.
pub fn available_metered_products() -> Vec<AvailableMeteredProduct> {
    let mut rows: Vec<AvailableMeteredProduct> = Vec::new();
    for family in AVAILABLE_METERED_PRODUCT_FAMILIES {
        family.extend_products(&mut rows);
    }
    rows
}

/// The product ids of [`available_metered_products`], in published order.
///
/// The key sequence the listing pages over ([`super::page_keys`]): one page's token names
/// the row the next page starts at, so the order has to be the same on every call, which
/// the published order is.
pub fn available_metered_product_ids() -> Vec<String> {
    let rows = available_metered_products();
    let mut ids: Vec<String> = Vec::with_capacity(rows.len());
    for row in &rows {
        ids.push(row.product_id());
    }
    ids
}

/// The catalog row `product_id` names, or `None` when the catalog publishes no such row.
///
/// The one question the catalog answers about a product id: a license endpoint can meter
/// exactly the products published here, so this is what tells an id that names a product
/// from an id that names none. The id names a product only when it names BOTH a published
/// application and a release of that application the service meters.
pub fn available_metered_product(product_id: &str) -> Option<AvailableMeteredProduct> {
    let (application, release) = product_id.split_once('-')?;
    for family in AVAILABLE_METERED_PRODUCT_FAMILIES {
        if family.application == application {
            return family.product(release);
        }
    }
    None
}

/// What this service states about a `productId` its published catalog holds no row for: one
/// problem of the request, quoting the id the request carried.
///
/// A product id outside the catalog names no application whose licences this service could
/// meter, which is a refusal of the REQUEST rather than a resource that cannot be found — so it
/// travels as one problem inside the envelope every such refusal of this service carries
/// (`super::request_problems`). The id is the only variable part of the sentence.
pub fn unsupported_metered_product(product_id: &str) -> String {
    format!("Product id \"{product_id}\" does not correspond to a supported product")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Modelled bounds of the members of `MeteredProductSummary`, from
    /// `smithy_query(query="shape", shape="MeteredProductSummary")`: `family` and `vendor`
    /// target `BoundedString` (`@length 1..64`), `port` targets `PortNumber`
    /// (`@range 1024..65535`), and `productId` targets `MeteredProductId`
    /// (`@pattern ^[0-9a-z]{1,32}-[.0-9a-z]{1,32}$`).
    const MAX_BOUNDED_STRING: usize = 64;
    const PORT_RANGE: std::ops::RangeInclusive<i32> = 1024..=65535;

    /// Does `product_id` satisfy the modelled `MeteredProductId` pattern?
    fn is_product_id(product_id: &str) -> bool {
        let Some((application, release)) = product_id.split_once('-') else {
            return false;
        };
        (1..=32).contains(&application.len())
            && application
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            && (1..=32).contains(&release.len())
            && release
                .chars()
                .all(|c| c == '.' || c.is_ascii_lowercase() || c.is_ascii_digit())
    }

    /// A release as its dot-separated numeric parts, so `19.5` sorts before `20.0` the way a
    /// release line runs rather than the way strings do.
    fn release_parts(release: &str) -> Vec<u32> {
        release
            .split('.')
            .map(|part| part.parse::<u32>().unwrap_or_default())
            .collect()
    }

    /// The family a row reports is its application under the published prefix — never the
    /// bare application name, and never a second prefix on an already prefixed name.
    ///
    /// The rows span what the ids differ along: a numeric-and-alphabetic application name, a
    /// release written plainly, a release written with a dot, a yearly release, and a
    /// single-digit release.
    #[test]
    fn a_family_is_the_application_under_the_published_prefix() {
        let cases: &[(&str, &str, &str)] = &[
            ("nuke", "13", "product-nuke"),
            ("maya", "2027", "product-maya"),
            ("3dsmax", "2025", "product-3dsmax"),
            ("houdini", "19.5", "product-houdini"),
            ("redgiant", "2025", "product-redgiant"),
            ("arnold", "7.1", "product-arnold"),
        ];
        for (application, release, want) in cases {
            let row = AvailableMeteredProduct {
                application,
                release,
                vendor: "vendor",
                port: 1024,
            };
            let case = row.product_id();
            assert_eq!(
                row.family(),
                *want,
                "case {case:?}: expected family {want:?}, got {:?}",
                row.family()
            );
            assert_eq!(
                row.summary().family,
                *want,
                "case {case:?}: expected the summary to carry family {want:?}, got {:?}",
                row.summary().family
            );
            assert_eq!(
                row.summary().product_id,
                format!("{application}-{release}"),
                "case {case:?}: expected the summary to carry the id its application and release spell, got {:?}",
                row.summary().product_id
            );
        }

        // Every published row obeys the same rule, so no row can carry a family its id does
        // not name.
        for product in available_metered_products() {
            let case = product.product_id();
            let family = product.family();
            assert_eq!(
                family,
                format!("{METERED_PRODUCT_FAMILY_PREFIX}{}", product.application),
                "case {case:?}: expected the application under the published prefix, got {family:?}"
            );
            assert!(
                case.starts_with(&format!("{}-", product.application)),
                "case {case:?}: expected the id to name its application {:?}",
                product.application
            );
        }
    }

    /// Every published row satisfies the constraints the model states for a summary, and no
    /// product id is published twice.
    #[test]
    fn every_published_row_is_within_the_modelled_constraints() {
        let mut seen: Vec<String> = Vec::new();
        for product in available_metered_products() {
            let case = product.product_id();
            assert!(
                is_product_id(&case),
                "case {case:?}: expected a productId matching the modelled pattern"
            );
            let summary = product.summary();
            for (member, value) in [("family", &summary.family), ("vendor", &summary.vendor)] {
                assert!(
                    (1..=MAX_BOUNDED_STRING).contains(&value.len()),
                    "case {case:?}: expected {member} within 1..{MAX_BOUNDED_STRING} characters, got {value:?}"
                );
            }
            assert!(
                PORT_RANGE.contains(&summary.port),
                "case {case:?}: expected a port within {PORT_RANGE:?}, got {}",
                summary.port
            );
            assert!(
                !seen.contains(&case),
                "case {case:?}: expected each product id to be published once, got it twice"
            );
            seen.push(case);
        }
        assert!(
            !seen.is_empty(),
            "expected the service to publish at least one metered product, got none"
        );
    }

    /// A licence port and a vendor belong to the application, so every release of one
    /// application reports the same two values.
    ///
    /// The rows are the published families themselves — the applications offered for one
    /// release and for several, across every vendor the catalog carries — plus the ports the
    /// issue's own families are published on.
    #[test]
    fn every_release_of_an_application_reports_its_vendor_and_its_one_licence_port() {
        for family in AVAILABLE_METERED_PRODUCT_FAMILIES {
            let mut rows: Vec<AvailableMeteredProduct> = Vec::new();
            family.extend_products(&mut rows);
            assert_eq!(
                rows.len(),
                family.releases.len(),
                "case {:?}: expected one row per release, got {rows:?}",
                family.application
            );
            for product in rows {
                let case = product.product_id();
                assert_eq!(
                    (product.vendor, product.port),
                    (family.vendor, family.port),
                    "case {case:?}: expected the vendor and port of {:?}, got {:?}",
                    family.application,
                    (product.vendor, product.port)
                );
            }
        }

        // Read back through the catalog's own reader: the port a client configures from a
        // release of an application is the application's, whichever release it looked up.
        // The rows name a family the issue cited and one it did not, and in each one a
        // release other than the first.
        let cases: &[(&str, &str, i32)] = &[
            ("arnold-7.1", "autodesk", 2701),
            ("arnold-7.4", "autodesk", 2701),
            ("houdini-19.5", "sidefx", 1715),
            ("houdini-22.0", "sidefx", 1715),
            ("karma-19.5", "sidefx", 1716),
            ("karma-22.0", "sidefx", 1716),
            ("mantra-19.5", "sidefx", 1717),
            ("mantra-22.0", "sidefx", 1717),
            ("maya-2027", "autodesk", 2702),
            ("nuke-17", "foundry", 6101),
            ("3dsmax-2026", "autodesk", 2704),
            ("cinema4d-2025", "maxon", 7057),
            ("cinema4d-2027", "maxon", 7057),
            ("redshift-2026", "maxon", 7054),
            ("redgiant-2025", "maxon", 7055),
            ("vray-7", "chaos", 30304),
        ];
        for (product_id, vendor, port) in cases {
            let found = available_metered_product(product_id).unwrap_or_else(|| {
                panic!("case {product_id:?}: expected the catalog to publish this release")
            });
            let summary = found.summary();
            assert_eq!(
                (summary.vendor.as_str(), summary.port),
                (*vendor, *port),
                "case {product_id:?}: expected vendor {vendor:?} on port {port}, got {:?}",
                (summary.vendor.as_str(), summary.port)
            );
        }
    }

    /// A release is published as its vendor numbers it: an application numbered
    /// `<major>.<minor>` is offered per minor release, so the major line on its own names no
    /// product.
    ///
    /// The rows span both ways a vendor numbers a release — a dotted number and a yearly
    /// one — and name a release the issue did not cite as well as the ones it did.
    #[test]
    fn a_release_is_published_as_its_vendor_numbers_it() {
        let published: &[&str] = &[
            "arnold-7.1",
            "arnold-7.2",
            "arnold-7.3",
            "arnold-7.4",
            "houdini-19.5",
            "houdini-20.0",
            "houdini-20.5",
            "houdini-21.0",
            "houdini-22.0",
            "karma-19.5",
            "karma-20.5",
            "karma-22.0",
            "mantra-19.5",
            "mantra-20.5",
            "mantra-22.0",
            "maya-2027",
            "redshift-2027",
        ];
        for case in published {
            assert!(
                available_metered_product(case).is_some(),
                "case {case:?}: expected the catalog to publish this release"
            );
        }

        // A major line of an application the vendor numbers by minor release is not itself a
        // release, so it names no product — and neither does a release the catalog stops
        // short of.
        let unpublished: &[&str] = &[
            "arnold-7",
            "houdini-20",
            "houdini-21",
            "karma-20",
            "mantra-21",
            "redshift-3",
            "redshift-3.5",
            "vray-6",
        ];
        for case in unpublished {
            let found = available_metered_product(case);
            assert!(
                found.is_none(),
                "case {case:?}: expected a major line alone to name no release, got {found:?}"
            );
        }
    }

    /// The catalog is published grouped by family, each family's releases oldest first, and
    /// the families in the service's own publication order rather than sorted by product id.
    #[test]
    fn the_catalog_is_published_grouped_by_family_in_publication_order() {
        let ids = available_metered_product_ids();
        let published: Vec<String> = available_metered_products()
            .iter()
            .map(AvailableMeteredProduct::product_id)
            .collect();
        assert_eq!(
            ids, published,
            "expected the paging key sequence to be the published order, got {ids:?}"
        );

        // Each family occupies one contiguous run, so a client grouping the listing by
        // family never sees a family resume after another one.
        let mut runs: Vec<&str> = Vec::new();
        for family in AVAILABLE_METERED_PRODUCT_FAMILIES {
            let case = family.application;
            assert!(
                !runs.contains(&case),
                "case {case:?}: expected a family to be published once, got it twice"
            );
            runs.push(case);
            assert!(
                !family.releases.is_empty(),
                "case {case:?}: expected a published family to offer at least one release"
            );
        }

        // Within a family the releases run oldest first.
        for family in AVAILABLE_METERED_PRODUCT_FAMILIES {
            for window in family.releases.windows(2) {
                let (earlier, later) = (window[0], window[1]);
                let case = format!("{}-{later}", family.application);
                assert!(
                    release_parts(earlier) < release_parts(later),
                    "case {case:?}: expected the releases of {:?} oldest first, got {earlier:?} before {later:?}",
                    family.application
                );
            }
        }

        // The publication order is the service's own: it is not the alphabetical order of
        // the product ids, which is what a sort would produce.
        let mut sorted = published.clone();
        sorted.sort();
        assert_ne!(
            published, sorted,
            "expected the published order to be the service's own rather than sorted by product id"
        );

        // A family the service publishes several releases of, and a row the issue did not
        // cite, are both reachable in that order.
        let nuke: Vec<&str> = published
            .iter()
            .map(String::as_str)
            .filter(|id| id.starts_with("nuke-"))
            .collect();
        assert_eq!(
            nuke,
            vec!["nuke-13", "nuke-14", "nuke-15", "nuke-16", "nuke-17"],
            "expected every published release of the nuke family in order, got {nuke:?}"
        );
    }

    /// An application a vendor publishes beside another one of its applications is its OWN
    /// family: it carries its own licence port and its own release line, so two of them that
    /// share a vendor and number their releases alike are still two families and two ports.
    ///
    /// The rows are the groups of applications one vendor publishes beside each other — the
    /// host application and each renderer published with it, and the renderers one vendor
    /// licenses on neighbouring ports — and the release each of them is looked up by is one
    /// the others of its group publish too, so a row that confused two of them would report
    /// the other's port.
    #[test]
    fn an_application_published_beside_another_is_its_own_family_on_its_own_port() {
        /// One group of applications one vendor publishes beside each other: each of them as
        /// (application, vendor, licence port), and a release every one of them offers.
        type SideBySide = (
            &'static [(&'static str, &'static str, i32)],
            &'static [&'static str],
        );

        // (the applications one vendor publishes side by side, a release all of them offer)
        let groups: &[SideBySide] = &[
            (
                &[
                    ("houdini", "sidefx", 1715),
                    ("karma", "sidefx", 1716),
                    ("mantra", "sidefx", 1717),
                ],
                &["19.5", "20.0", "20.5", "21.0", "22.0"],
            ),
            (
                &[
                    ("redshift", "maxon", 7054),
                    ("redgiant", "maxon", 7055),
                    ("cinema4d", "maxon", 7057),
                ],
                &["2025"],
            ),
            (
                &[("maya", "autodesk", 2702), ("3dsmax", "autodesk", 2704)],
                &["2025", "2026"],
            ),
        ];

        for (together, shared_releases) in groups {
            let mut ports: Vec<i32> = Vec::new();
            for (application, vendor, port) in *together {
                for release in *shared_releases {
                    let case = format!("{application}-{release}");
                    let found = available_metered_product(&case).unwrap_or_else(|| {
                        panic!("case {case:?}: expected the catalog to publish this release")
                    });
                    let summary = found.summary();
                    assert_eq!(
                        (
                            summary.family.as_str(),
                            summary.vendor.as_str(),
                            summary.port
                        ),
                        (
                            format!("{METERED_PRODUCT_FAMILY_PREFIX}{application}").as_str(),
                            *vendor,
                            *port
                        ),
                        "case {case:?}: expected its own family on port {port}, got {:?}",
                        (
                            summary.family.as_str(),
                            summary.vendor.as_str(),
                            summary.port
                        )
                    );
                }
                assert!(
                    !ports.contains(port),
                    "case {application:?}: expected its own licence port, got {port} twice"
                );
                ports.push(*port);
            }
        }
    }

    /// The catalog answers for a product id exactly when it publishes a row for it.
    #[test]
    fn the_catalog_resolves_a_published_id_and_only_a_published_id() {
        for product in available_metered_products() {
            let case = product.product_id();
            let found = available_metered_product(&case);
            assert_eq!(
                found,
                Some(product),
                "case {case:?}: expected the published row, got {found:?}"
            );
        }

        // The rows are the forms an unpublished id takes: a release of a published family
        // that the service does not publish, an application it does not meter at all, the
        // published FAMILY name rather than a product id, and an id of no shape.
        let unpublished = [
            "nuke-12",
            "blender-4",
            "product-nuke",
            "not-a-product-id-at-all",
            "nuke",
        ];
        for case in unpublished {
            let found = available_metered_product(case);
            assert!(
                found.is_none(),
                "case {case:?}: expected no published row, got {found:?}"
            );
        }
    }
}
