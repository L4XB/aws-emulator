// SPDX-License-Identifier: CC0-1.0

//! Amazon Elastic File System's published default-quota catalog.

use super::*;

/// Amazon Elastic File System's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `elasticfilesystem` service
/// code (the "Amazon EFS quotas that you can increase" and "Quotas for Amazon EFS file
/// systems" tables of the Amazon EFS User Guide), and the recorded default-quota
/// listing of that code for which `QuotaCode` names which quota and for each code's
/// adjustability. A throughput row carries the unit AWS publishes it in rather than being
/// a count. This service closes a
/// PLANE's sentence without a full stop, which is the form every plane here is worded
/// through.
///
/// Beside those, the service publishes planes of the FILE SYSTEM ITSELF and of one NFS
/// CLIENT that are neither: the read IOPS one file system with Elastic throughput may drive
/// (`L-B34D07B4`, counted per second), the users one NFS client may have files open for at
/// the same time (`L-FA0AAA42`, a count with no window, published as fixed), the throughput
/// one NFS client may drive (`L-06519EB8`, published in megabytes over a one-second window)
/// and the length of a symbolic link (`L-B8B14E21`, published in bytes). The recorded
/// listing states those codes, so they carry those quotas here rather than the mount-target,
/// update and access-point-description rates this catalog had published under them and
/// rather than the account-wide provisioned-throughput plane; those rates and that plane
/// name no other code the listing states and are left to the default-quota-set gap, the way
/// the tag plane of a file system is — this catalog can cite no code for it, and a code
/// identifies ONE quota (see [`super::descriptive_quota_code`]).
///
/// That listing also states `L-848C634D` for the FILE-SYSTEM plane of the account, so that
/// is the code it is published under here, with that code's published adjustability; the
/// `DeleteAccessPoint` rate this catalog had served there names no other code that listing
/// states, because `L-03A6A61D` is the code it states for the VPC plane of ONE FILE SYSTEM,
/// so that rate is left to the default-quota-set gap. `L-29770CF9` is the code it states for
/// the TAG plane of a file system, so the mount-target security-group plane that code had
/// carried joins the same gap.
///
/// It states two further bindings this catalog had bound elsewhere: the NAME length of a
/// file system is published under `L-207AE8E0`, in the bytes it is measured in, and the
/// mount targets of ONE VPC under `L-7391004C`, at the limit it states for that plane, each
/// as NOT adjustable. The VPC plane of a file system and the `CreateMountTarget` rate those
/// bindings displaced name no other code that listing states, so they are left to the
/// default-quota-set gap as well.
///
/// It states two more: the PROVISIONED-THROUGHPUT plane under `L-BFB6FB19`, in megabytes and
/// with the sentence it states for the row, and the MINIMUM WAIT between two decreases of a
/// file system's provisioned throughput under `L-1E30FF38`, in seconds. The
/// `DescribeFileSystems` rate and the per-Availability Zone mount-target plane those two
/// displaced join the same gap.
///
/// It states one further binding and four published sentences. The BURSTING-THROUGHPUT
/// plane is published under `L-CDCE244F`, in megabytes, at the limit and with the sentence
/// it states for the row — the `DescribeReplicationConfigurations` rate that binding
/// displaced joins the same gap — and the sentences published under `L-03A6A61D`,
/// `L-1E30FF38`, `L-29770CF9` and `L-336A920F` are the ones it states for those codes
/// rather than this catalog's wording of the plane.
///
/// It states three further bindings this catalog had bound to per-API rates or to another
/// plane, and each is published below under the code it names: the OPEN FILES one NFS client
/// may have at the same time (`L-48B15094`, at the limit, in the `None` it is counted in and
/// with the sentence it states for it), the SIZE a single file on a file system may reach
/// (`L-7FEABCD7`, at the size, in the bytes and with the sentence it states for it) and the
/// MINIMUM WAIT between two changes of a file system's THROUGHPUT MODE (`L-D6548EE7`, with
/// the sentence it states for it). The per-file-system provisioned-throughput plane and the
/// `CreateReplicationConfiguration` and `PutBackupPolicy` rates those bindings displaced
/// name no other code that listing states, so all three are left to the default-quota-set
/// gap.
///
/// It states four further bindings this catalog had bound to per-API rates or to another
/// plane, and each is published below under the code it names: the FILE LOCKS a file system
/// may hold at once (`L-509A1582`), the SECURITY GROUPS of one MOUNT TARGET (`L-3D348029`),
/// the DIRECTORY DEPTH of a file system (`L-F3C5D9EF`) and the mount targets of ONE
/// AVAILABILITY ZONE (`L-6D380DD0`), each under the name and at the limit it states for the
/// plane. The `CreateAccessPoint`, `CreateFileSystem` and `PutLifecycleConfiguration` rates
/// and the replication-configuration plane of a file system those four displaced name no
/// other code that listing states, so all four are left to the default-quota-set gap.
///
/// It states two further bindings this catalog had bound to per-API rates, and each is
/// published below under the code it names: the HARD LINKS one file may be reached by
/// (`L-A139E5A7`) and the LOCKS a file system holds across unique file/process PAIRS
/// (`L-C8C0D2A0`), each under the name it states for the plane, counted in `None` and as
/// fixed. The `DeleteFileSystem` and `DescribeMountTargets` rates those two displaced name
/// no other code that listing states, so both are left to the default-quota-set gap — and
/// with them this service publishes no per-API rate row at all.
///
/// That listing states the SENTENCE published under six of those codes, and each row below
/// carries the one it states rather than the plane voice this catalog had worded it in: the
/// locks counted PER FILE across every connected instance and user (`L-509A1582`), the
/// security groups of a SINGLE mount target (`L-3D348029`), the LEVELS, or depth, within a
/// single directory (`L-F3C5D9EF`), the mount targets one Availability Zone may hold
/// (`L-6D380DD0`), the locks held at the same time for each unique mount on an NFS client
/// across unique file/process pairs (`L-C8C0D2A0`) and the hard links each file may have
/// (`L-A139E5A7`).
pub(in crate::state) fn elasticfilesystem_quotas() -> Vec<QuotaRow> {
    // The sentence this service publishes for a PLANE: its own phrase, closed WITHOUT a
    // full stop.
    //
    // SOURCE: the recorded default-quota listing of `elasticfilesystem`, whose access-point
    // plane reads `The maximum number of access points allowed per file system` and whose
    // active-user plane closes the same way — no trailing stop on either. It is the form of
    // this service's planes, so every one of them is worded through this one hook.
    let plane_sentence = |sentence: &str| sentence.trim_end_matches('.').to_string();
    vec![
        // The VPC plane of one file system, published under the code and at the limit the
        // recorded listing states for it: how many VPCs a single file system may be reached
        // from. Its sentence is not among the data available here, so it is worded in this
        // service's plane voice rather than cited. The `DeleteAccessPoint` rate this catalog
        // had served here names no other code that listing states, so it is left to the
        // default-quota-set gap.
        quota("VPCs per file system", 1.0)
            .code("L-03A6A61D")
            .fixed()
            .describe(&plane_sentence(
                "The maximum number of VPCs that you can apply to an EFS file system",
            )),
        // The throughput plane of ONE NFS client: how much a single client may drive,
        // published in megabytes over a one-second window rather than as a rate per second
        // in the unit itself, and as fixed. The recorded listing states this code for that
        // plane, so it carries it here; the account-wide provisioned-throughput plane this
        // catalog had published under it names no other code that listing states and is
        // left to the default-quota-set gap.
        quota("Throughput per NFS client", 1500.0)
            .code("L-06519EB8")
            .unit("Megabytes")
            .fixed()
            .period(1, "SECOND")
            .describe(&plane_sentence(
                "The maximum throughput that you can drive for each NFS client connected to \
                 an EFS file system",
            )),
        // The MINIMUM WAIT between two decreases of a file system's provisioned
        // throughput, published under the code, in the seconds and at the limit the
        // recorded listing states for it, and as fixed: the wait is a property of the
        // throughput mode rather than an account allowance. Its sentence is not among the
        // data available here, so it is worded in this service's plane voice rather than
        // cited. The mount-target plane of one Availability Zone this catalog had served
        // here names no other code that listing states, so it is left to the
        // default-quota-set gap.
        quota(
            "Minimum wait time between Provisioned Throughput decreases",
            86_400.0,
        )
        .code("L-1E30FF38")
        .unit("Seconds")
        .fixed()
        .describe(&plane_sentence(
            "The minimum amount of time that you have to wait after decreasing the amount of \
             Provisioned Throughput before you can decrease it again",
        )),
        // The NAME plane of a file system: how long a file-system name may be, published in
        // the bytes it is measured in and as fixed. The recorded listing states this code
        // for that plane, so it carries it here; the VPC plane of a file system this catalog
        // had published under it names no other code that listing states and is left to the
        // default-quota-set gap.
        quota("File system name length", 255.0)
            .code("L-207AE8E0")
            .unit("Bytes")
            .fixed()
            .describe(&plane_sentence("The maximum length of a file system name")),
        // The TAG plane of a file system, published under the code and with the name the
        // recorded listing states for it — `Tags`, the whole name. The limit that listing
        // states for the row is not among the data available here, so the row carries the
        // one the "Quotas for Amazon EFS file systems" table publishes for the plane, and
        // its sentence is worded in this service's plane voice rather than cited. The
        // mount-target security-group plane this catalog had served here names no other code
        // that listing states, so it is left to the default-quota-set gap.
        quota("Tags", 50.0)
            .code("L-29770CF9")
            .fixed()
            .describe(&plane_sentence(
                "The maximum number of tags that you can apply to an EFS file system",
            )),
        // The file-system operation rate, which the service publishes as a count with no
        // window of its own rather than as one of the per-API rates below, and as FIXED:
        // it is a property of the performance mode the file system runs in. Its own
        // sentence names that mode and what each kind of operation costs against the
        // limit, because a read and a write do not cost the same, and — unlike the planes
        // beside it — the recorded listing publishes it closed with a full stop.
        quota("Rate of file system operations", 250_000.0)
            .code("L-336A920F")
            .fixed()
            .describe(
                "The maximum number of file system operations per second, for all connected \
                 clients, on an EFS file system that is configured in General Purpose mode. \
                 Data or metadata read operations consume one file operation, and data or \
                 metadata write operations consume five file operations.",
            ),
        // The SECURITY-GROUP plane of ONE MOUNT TARGET, published under the code, at the
        // limit and with the SENTENCE the recorded listing states for it: the security groups
        // a single mount target may be given. The replication-configuration plane
        // of a file system this catalog had served here names no other code that listing
        // states, so it is left to the default-quota-set gap.
        quota("Security groups per mount target", 5.0)
            .code("L-3D348029")
            .fixed()
            .describe(&plane_sentence(
                "The maximum number of security groups that you can apply to a single EFS \
                 mount target",
            )),
        // The OPEN-FILE plane of ONE NFS client: how many files a single client may have
        // open at the same time, published under the code, at the limit, in the `None` it is
        // counted in and with the sentence the recorded listing states for it — a count,
        // which is why it carries no throughput unit. It sits beside the active-USER plane
        // of one NFS client (`L-FA0AAA42`) the way this service publishes the pair. The
        // per-file-system provisioned-throughput plane this catalog had served here names no
        // other code that listing states, so it is left to the default-quota-set gap.
        quota("Open files per NFS client", 65_536.0)
            .code("L-48B15094")
            .fixed()
            .describe(&plane_sentence(
                "The maximum number of files that can be open at the same time for each NFS \
                 client",
            )),
        quota("Access points per file system", 10_000.0)
            .code("L-4CCB99B3")
            .fixed()
            .describe(&plane_sentence(
                "The maximum number of access points allowed per file system",
            )),
        // The FILE-LOCK plane of a file system and the mount targets of ONE AVAILABILITY
        // ZONE, each published under the code, under the name, at the limit and with the
        // SENTENCE the recorded listing states for it, and as not adjustable — the lock
        // sentence counting the locks held PER FILE across every connected instance and user,
        // the mount-target one the targets an Availability Zone may hold.
        // The `CreateAccessPoint` and `CreateFileSystem` rates these two bindings displaced
        // name no other code that listing states, so both are left to the default-quota-set
        // gap.
        quota("EFS file locks", 512.0)
            .code("L-509A1582")
            .fixed()
            .describe(&plane_sentence(
                "The maximum number of locks per file across all instances connected and \
                 users accessing the file",
            )),
        quota("Mount targets per Availability Zone", 1.0)
            .code("L-6D380DD0")
            .fixed()
            .describe(&plane_sentence(
                "The maximum number of EFS mount targets that you can have in an \
                 Availability Zone",
            )),
        // The mount-target plane of ONE VPC, published under the code the recorded listing
        // states for it and as not adjustable: the EFS mount targets a single VPC may hold,
        // at the limit the Amazon EFS User Guide publishes for that plane. The
        // `CreateMountTarget` rate this catalog had served here names no other code that
        // listing states, so it is left to the default-quota-set gap.
        quota("Mount targets per VPC", 1400.0)
            .code("L-7391004C")
            .fixed()
            .describe(&plane_sentence(
                "The maximum number of EFS mount targets allowed for each VPC",
            )),
        // The FILE-SIZE plane of a file system: how large a single file on it may be,
        // published under the code, at the size, in the BYTES and with the sentence the
        // recorded listing states for it — a measured plane rather than a rate, so it
        // carries neither a window nor an API's call count. The
        // `CreateReplicationConfiguration` rate this catalog had served here names no other
        // code that listing states, so it is left to the default-quota-set gap.
        quota("File size", 52_673_613_135_872.0)
            .code("L-7FEABCD7")
            .unit("Bytes")
            .fixed()
            .describe(&plane_sentence(
                "The maximum size of a single file on an EFS file system",
            )),
        // The file-system plane of the account, published under the code the recorded
        // listing states for it and with that code's published adjustability: the file
        // systems one account may have in a Region. The `DeleteAccessPoint` rate this
        // catalog had served here takes the code this binding vacated.
        quota("File systems per account", 1000.0)
            .code("L-848C634D")
            .describe(&plane_sentence(
                "The maximum number of file systems that a customer account can have in an \
                 AWS Region",
            )),
        // The HARD-LINK plane of one file: how many names a single file on a file system may
        // be reached by. The recorded listing states this code for that plane, so it carries
        // it here, as fixed and in the `None` a count is published in; its limit is the one
        // the "Quotas for Amazon EFS file systems" table publishes for the plane, and its
        // sentence is the one that listing states under the code. The `DeleteFileSystem` rate
        // this catalog had served here names no
        // other code that listing states, so it is left to the default-quota-set gap.
        quota("File hard links", 177.0)
            .code("L-A139E5A7")
            .fixed()
            .describe(&plane_sentence(
                "The maximum number of hard links that you can have for each file",
            )),
        // The read-IOPS plane of ONE file system running Elastic throughput: counted per
        // second, like the service's rates, but a plane of the file system rather than a
        // throttle on an API, so it carries no call count.
        quota(
            "Maximum read IOPS per file system with Elastic throughput",
            250_000.0,
        )
        .code("L-B34D07B4")
        .period(1, "SECOND")
        .describe(
            "The maximum read IOPS file systems using Elastic throughput can achieve.",
        ),
        // The symbolic-link plane of a file system: how long a link may be, published in
        // bytes and as fixed. The recorded listing states this code for that plane, so it
        // carries it here; the `DescribeAccessPoints` rate this catalog had served under it
        // names no other code that listing states and is left to the default-quota-set gap.
        quota("File system symbolic link (symlink) length", 4080.0)
            .code("L-B8B14E21")
            .unit("Bytes")
            .fixed()
            .describe(&plane_sentence(
                "The maximum length that a file system symbolic link, or symlink, can be",
            )),
        // The PROVISIONED-THROUGHPUT plane published under `L-BFB6FB19`, in the megabytes
        // and at the limit the recorded listing states for it, over the one-second window a
        // throughput is counted in, with the sentence that listing states under the code:
        // the throughput all of a file system's connected clients may have provisioned
        // together. The `DescribeFileSystems` rate this catalog had served here names no
        // other code that listing states, so it is left to the default-quota-set gap.
        quota("Provisioned throughput", 3414.0)
            .code("L-BFB6FB19")
            .unit("Megabytes")
            .fixed()
            .period(1, "SECOND")
            .describe(&plane_sentence(
                "The maximum total provisioned throughput for all connected clients on an \
                 EFS file system",
            )),
        // The LOCK plane of a file system counted across unique file/process PAIRS: how many
        // locks may be held at the same time for each unique mount on an NFS client across
        // those pairs, a different quota from the locks held per file (`L-509A1582` above).
        // The recorded listing states this code for that plane, so it carries it here, as
        // fixed and in the `None` a count is published in, at the limit the "Quotas for Amazon
        // EFS file systems" table publishes for it; its sentence is the one that listing
        // states under the code. The
        // `DescribeMountTargets` rate this catalog had served here names no other code that
        // listing states, so it is left to the default-quota-set gap.
        quota("Locks across unique file/process pairs", 65_536.0)
            .code("L-C8C0D2A0")
            .fixed()
            .describe(&plane_sentence(
                "The maximum number of locks that can occur at the same time for each unique \
                 mount on an NFS client, across all unique file/process pairs",
            )),
        // The BURSTING-THROUGHPUT plane, published under the code, in the megabytes, at the
        // limit and with the sentence the recorded listing states for it, over the
        // one-second window a throughput is counted in and as fixed: the throughput all of
        // a file system's connected clients may burst to together, published beside the
        // provisioned-throughput plane above and in the same form. The
        // `DescribeReplicationConfigurations` rate this catalog had served here names no
        // other code that listing states, so it is left to the default-quota-set gap.
        quota("Bursting throughput", 3072.0)
            .code("L-CDCE244F")
            .unit("Megabytes")
            .fixed()
            .period(1, "SECOND")
            .describe(&plane_sentence(
                "The maximum total bursting throughput for all connected clients on an EFS \
                 file system",
            )),
        // The MINIMUM WAIT between two changes of a file system's THROUGHPUT MODE, published
        // under the code and with the sentence the recorded listing states for it, and as
        // fixed: the wait is a property of the throughput mode rather than an account
        // allowance, exactly as the provisioned-throughput decrease wait beside it
        // (`L-1E30FF38`) is. That listing states neither the row's name nor its limit or
        // unit, so each is the form this service publishes that sourced sibling in — the
        // wait named for what it is between, counted in seconds, at the one-day figure the
        // "Quotas for Amazon EFS file systems" table publishes for a mode change — and the
        // row is replaced the moment its own can be sourced. The `PutBackupPolicy` rate this
        // catalog had served here names no other code that listing states, so it is left to
        // the default-quota-set gap.
        quota("Minimum wait time between Throughput mode changes", 86_400.0)
            .code("L-D6548EE7")
            .unit("Seconds")
            .fixed()
            .describe(&plane_sentence(
                "The minimum amount of time that you have to wait after changing the \
                 Throughput mode before you can change it again",
            )),
        // The DIRECTORY-DEPTH plane of a file system, published under the code, under the
        // name, at the limit and with the SENTENCE the recorded listing states for it, and as
        // not adjustable: how many levels deep a single directory may go. The
        // `PutLifecycleConfiguration` rate this catalog had served here names
        // no other code that listing states, so it is left to the default-quota-set gap.
        quota("Directory depth", 1000.0)
            .code("L-F3C5D9EF")
            .fixed()
            .describe(&plane_sentence(
                "The maximum number of levels, or depth, that you can have within a single \
                 directory",
            )),
        // The user plane of ONE NFS client: how many users it may have files open for at
        // the same time, which AWS publishes as fixed.
        quota("Active users per NFS client", 65_536.0)
            .code("L-FA0AAA42")
            .fixed()
            .describe(&plane_sentence(
                "The maximum number of active users that can have files open at the same \
                 time for each NFS client",
            )),
    ]
}
