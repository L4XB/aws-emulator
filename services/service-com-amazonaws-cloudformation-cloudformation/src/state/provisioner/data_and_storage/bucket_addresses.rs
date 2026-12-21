// SPDX-License-Identifier: CC0-1.0

//! The ADDRESSES an `AWS::S3::Bucket` publishes as its return values: the four attributes a
//! client takes the deployed bucket's address from.
//!
//! `DomainName`, `DualStackDomainName` and `RegionalDomainName` are each "the IPv4/IPv6/Region
//! DNS name of the specified bucket" and `WebsiteURL` is "the Amazon S3 website endpoint for
//! the specified bucket". Each is published in the FORM that type's *Return values* section
//! gives an example of, which is the host Amazon S3 serves the bucket's surface under:
//! `<bucket>.s3.amazonaws.com` (the IPv4 name), `<bucket>.s3.dualstack.<Region>.amazonaws.com`
//! (the IPv6 one), `<bucket>.s3.<Region>.amazonaws.com` (the Region's) and
//! `http://<bucket>.s3-website-<Region>.amazonaws.com` (the website endpoint). The bucket is a
//! LABEL of each of them — the virtual-hosted address of its surface — and that is what a client
//! reads the value for: it feeds the host to an SDK, to a CloudFront origin's `DomainName` or to
//! a `LoggingConfig$Bucket`, each of which reads the bucket's name back out of the leading
//! labels.
//!
//! That is an address this emulator answers on, not merely one it names: Amazon S3's own crate
//! claims a request addressed at the virtual-hosted host of a bucket it holds
//! (`service::addressed_in_host`, which reads the bucket out of the labels in front of an
//! endpoint host), and this service's sibling readers of such a value resolve the bucket from it
//! in-process (`service-com-amazonaws-cloudfront-cloudfront2020-05-31`'s
//! `service::origin_access::s3_endpoint_bucket`). The same holds for the website host, which the
//! object store claims as that bucket's other SURFACE
//! (`service::website_endpoint::addressed_website`).
//!
//! WHICH value is published is therefore a function of the bucket and the Region alone
//! ([`s3_bucket_address_attributes`]), so the naming rules that resolve an `Fn::GetAtt` before
//! the resource is created (`crate::state::template::return_values`) and the create that reports
//! the deployed bucket's own attributes read it from here and cannot publish two different
//! addresses for one bucket.

use super::*;

// The DNS suffix the endpoints of this partition live in, which is what `AWS::URLSuffix`
// resolves to: read from the template rules rather than spelled again here.
use crate::state::template::URL_SUFFIX;

/// The attribute carrying "the IPv4 DNS name of the specified bucket", whose *Return values*
/// example is `mystack-mybucket-kdwwxmddtr2g.s3.amazonaws.com` — the global host, which names no
/// Region.
const DOMAIN_NAME_ATTRIBUTE: &str = "DomainName";

/// The attribute carrying "the IPv6 DNS name of the specified bucket", whose example is
/// `mystack-mybucket-kdwwxmddtr2g.s3.dualstack.us-east-2.amazonaws.com`.
const DUAL_STACK_DOMAIN_NAME_ATTRIBUTE: &str = "DualStackDomainName";

/// The attribute carrying "the regional domain name of the specified bucket", whose example is
/// `mystack-mybucket-kdwwxmddtr2g.s3.us-east-2.amazonaws.com`.
const REGIONAL_DOMAIN_NAME_ATTRIBUTE: &str = "RegionalDomainName";

/// The attribute carrying "the Amazon S3 website endpoint for the specified bucket", whose
/// example is `http://mystack-mybucket-kdwwxmddtr2g.s3-website-us-east-2.amazonaws.com` — a URL,
/// as that attribute's own value is, over the scheme the website endpoint serves.
const WEBSITE_URL_ATTRIBUTE: &str = "WebsiteURL";

/// The four addresses the bucket named `bucket` is published at in `region` — the attributes
/// [`DOMAIN_NAME_ATTRIBUTE`], [`DUAL_STACK_DOMAIN_NAME_ATTRIBUTE`],
/// [`REGIONAL_DOMAIN_NAME_ATTRIBUTE`] and [`WEBSITE_URL_ATTRIBUTE`] carry, each in the form the
/// type's *Return values* section publishes for it (see this module's header).
///
/// The ONE reading of those four values: the naming rules resolve an `Fn::GetAtt` against it
/// before the bucket exists and the create reports it for the bucket Amazon S3 made, so one
/// bucket has one published address however a stack reads it.
pub(in crate::state) fn s3_bucket_address_attributes(
    region: &str,
    bucket: &str,
) -> BTreeMap<String, String> {
    BTreeMap::from([
        (
            DOMAIN_NAME_ATTRIBUTE.to_string(),
            format!("{bucket}.s3.{URL_SUFFIX}"),
        ),
        (
            DUAL_STACK_DOMAIN_NAME_ATTRIBUTE.to_string(),
            format!("{bucket}.s3.dualstack.{region}.{URL_SUFFIX}"),
        ),
        (
            REGIONAL_DOMAIN_NAME_ATTRIBUTE.to_string(),
            format!("{bucket}.s3.{region}.{URL_SUFFIX}"),
        ),
        (
            WEBSITE_URL_ATTRIBUTE.to_string(),
            format!("http://{bucket}.s3-website-{region}.{URL_SUFFIX}"),
        ),
    ])
}
