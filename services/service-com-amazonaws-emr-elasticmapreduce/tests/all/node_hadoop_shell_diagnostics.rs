// SPDX-License-Identifier: CC0-1.0

//! What the cluster's FILESYSTEM SHELL says about an operation it did not perform, and WHERE it
//! says it — end to end over the wire, through a `command-runner.jar` step.
//!
//! THE RULE: a command of the Hadoop filesystem shell keeps standard output for the bytes it was
//! asked to produce — `-cat` "copies source paths to stdout" (Apache Hadoop, "Filesystem Shell")
//! — and writes everything it reports about a path it could not work on to standard error
//! ("diagnostic messages … shall be written to standard error", POSIX), worded as the shell's own
//! diagnostic: the command's NAME (without the leading `-` the line selects it with), the path as
//! the line wrote it in backquotes, and the error the filesystem answered — `No such file or
//! directory` for a path nothing is at, whichever filesystem the path's scheme named, rather than
//! any rendering of an object store's own refusal. So a line that redirects such a read into a
//! file leaves that file EMPTY and the diagnostic in the stream a line sends elsewhere.
//!
//! The rows span what the rule generalises over: the command (`-cat`, `-text`, `-get`, `-cp`,
//! `-stat`, `-ls`, `-rm`, `-du`, `-put`, `-mkdir`), the filesystem the path names (Amazon S3
//! through EMRFS, and the cluster's own HDFS under the default filesystem), and the error the
//! filesystem answered (nothing at the path, something already there, a directory where bytes
//! were asked for).
//!
//! The harness is `node_hadoop_filesystem`'s — Amazon EMR and Amazon S3 on one engine — and every
//! byte asserted is uploaded by the step itself and read back through `GetObject`, so what is
//! asserted is what the step's two streams really held.

use serde_json::json;

use crate::node_hadoop_filesystem::{
    create_bucket, drained, emulator, launch, launch_request, object, put_object, shell,
    step_config, BUCKET,
};

/// The object every row that needs one already there reads or writes over, and its bytes.
const HELD: (&str, &str) = ("diag/held.txt", "held bytes\n");

/// The word a row's line writes when the command it is about exited NON-ZERO: the refusal is the
/// command's own status, so a row whose command succeeded uploads no such object at all.
const REFUSED: &str = "refused";

/// One row: the filesystem-shell invocation that is refused, what the cluster must have in place
/// first, and the diagnostic the shell must report for it.
struct Row {
    label: &'static str,
    /// Commands the line runs before the one under test, each ended with `;`.
    setup: String,
    /// The invocation under test, without the program name.
    invocation: String,
    /// The one line the command must write on standard ERROR.
    diagnostic: String,
}

fn rows() -> Vec<Row> {
    let absent = format!("s3://{BUCKET}/diag/absent.txt");
    let held = format!("s3://{BUCKET}/{}", HELD.0);
    vec![
        Row {
            label: "a read of an EMRFS object nothing is at",
            setup: String::new(),
            invocation: format!("fs -cat {absent}"),
            diagnostic: format!("cat: `{absent}': No such file or directory"),
        },
        Row {
            label: "a read of an HDFS path nothing is at",
            setup: String::new(),
            invocation: "fs -cat /diag/absent.txt".to_string(),
            diagnostic: "cat: `/diag/absent.txt': No such file or directory".to_string(),
        },
        Row {
            label: "a decoded read of an EMRFS object nothing is at",
            setup: String::new(),
            invocation: format!("fs -text {absent}"),
            diagnostic: format!("text: `{absent}': No such file or directory"),
        },
        Row {
            label: "a download of an EMRFS object nothing is at",
            setup: String::new(),
            invocation: format!("fs -get {absent} /tmp/landed"),
            diagnostic: format!("get: `{absent}': No such file or directory"),
        },
        Row {
            label: "a copy whose EMRFS source nothing is at",
            setup: String::new(),
            invocation: format!("fs -cp {absent} /diag/landed.txt"),
            diagnostic: format!("cp: `{absent}': No such file or directory"),
        },
        Row {
            label: "the statistics of an EMRFS object nothing is at",
            setup: String::new(),
            invocation: format!("fs -stat '%b' {absent}"),
            diagnostic: format!("stat: `{absent}': No such file or directory"),
        },
        Row {
            label: "a listing of an EMRFS path nothing is at",
            setup: String::new(),
            invocation: format!("fs -ls {absent}"),
            diagnostic: format!("ls: `{absent}': No such file or directory"),
        },
        Row {
            label: "a removal of an EMRFS object nothing is at",
            setup: String::new(),
            invocation: format!("fs -rm {absent}"),
            diagnostic: format!("rm: `{absent}': No such file or directory"),
        },
        Row {
            label: "a disk-usage summary of an EMRFS object nothing is at",
            setup: String::new(),
            invocation: format!("fs -du -s {absent}"),
            diagnostic: format!("du: `{absent}': No such file or directory"),
        },
        Row {
            label: "an upload onto an EMRFS object that is already there",
            setup: "printf %s payload > /tmp/payload;".to_string(),
            invocation: format!("fs -put /tmp/payload {held}"),
            diagnostic: format!("put: `{held}': File exists"),
        },
        Row {
            label: "a directory of HDFS made where one already is",
            setup: "hdfs dfs -mkdir -p /diag/place;".to_string(),
            invocation: "fs -mkdir /diag/place".to_string(),
            diagnostic: "mkdir: `/diag/place': File exists".to_string(),
        },
        Row {
            label: "a read of an HDFS directory",
            setup: "hdfs dfs -mkdir -p /diag/other;".to_string(),
            invocation: "fs -cat /diag/other".to_string(),
            diagnostic: "cat: `/diag/other': Is a directory".to_string(),
        },
    ]
}

/// THE RULE over the whole table: every refused invocation leaves the file its standard output
/// was redirected into EMPTY, reports exactly the shell's own diagnostic on standard error, and
/// exits non-zero.
#[tokio::test]
async fn a_refused_filesystem_shell_command_reports_on_standard_error_alone() {
    let router = emulator();
    let rows = rows();

    create_bucket(&router).await;
    put_object(&router, HELD.0, HELD.1.as_bytes()).await;

    // One cluster per row, all launched before any is polled, so the rows' clusters come up
    // together.
    let mut launched: Vec<(&Row, String, String)> = Vec::new();
    for row in &rows {
        let prefix = format!("diag/out/{}", launched.len());
        // The two streams are sent to two files of the node, and BOTH are uploaded: what the
        // redirection of standard output took is the byte count of the first, and what the
        // command reported is the whole of the second.
        let program = format!(
            "{} hadoop {} > /tmp/out 2>/tmp/err || printf %s {REFUSED} > /tmp/refused; \
             wc -c < /tmp/out > /tmp/size; \
             aws s3 cp /tmp/size s3://{BUCKET}/{prefix}.size; \
             aws s3 cp /tmp/err s3://{BUCKET}/{prefix}.err; \
             aws s3 cp /tmp/refused s3://{BUCKET}/{prefix}.refused",
            row.setup, row.invocation,
        );
        let request = launch_request(row.label, json!([step_config(row.label, shell(&program))]));
        let cluster_id = launch(&router, row.label, request).await;
        launched.push((row, cluster_id, prefix));
    }

    for (row, cluster_id, prefix) in &launched {
        let label = row.label;
        let steps = drained(label, &router, cluster_id).await;
        let step = steps
            .first()
            .unwrap_or_else(|| panic!("case {label:?}: expected the submitted step back"));
        assert_eq!(
            step["Status"]["State"].as_str(),
            Some("COMPLETED"),
            "case {label:?}: the line itself went on past the refusal, got {step}"
        );

        let refused = object(&router, &format!("{prefix}.refused")).await;
        assert_eq!(
            refused.as_deref(),
            Some(REFUSED),
            "case {label:?}: the refused command must exit non-zero, got {refused:?}"
        );

        let size = object(&router, &format!("{prefix}.size")).await;
        assert_eq!(
            size.as_deref(),
            Some("0\n"),
            "case {label:?}: the redirection of standard output must have taken no byte of the \
             diagnostic, got {size:?} bytes"
        );

        let reported = object(&router, &format!("{prefix}.err")).await;
        let expected = format!("{}\n", row.diagnostic);
        assert_eq!(
            reported.as_deref(),
            Some(expected.as_str()),
            "case {label:?}: expected the shell's own diagnostic {expected:?} on standard error, \
             got {reported:?}"
        );
    }
}

/// THE RULE's other half, which is why the stream split matters: a read the filesystem PERFORMED
/// puts the bytes it answered — all of them and nothing else — on standard output, and reports
/// nothing at all on standard error.
///
/// The rows span the filesystem the path names and the bytes the read answers, an object holding
/// NONE among them: a read that answered no bytes is still a read the filesystem performed, which
/// is exactly what the empty stream of a refused read must be told apart from.
#[tokio::test]
async fn a_performed_read_writes_its_payload_on_standard_output_alone() {
    let router = emulator();

    create_bucket(&router).await;
    put_object(&router, HELD.0, HELD.1.as_bytes()).await;
    put_object(&router, "diag/empty.txt", &[]).await;

    // (case, the path the read names, the setup that puts the bytes there, the bytes it answers)
    let rows: [(&str, String, String, &str); 3] = [
        (
            "an EMRFS object the store holds",
            format!("s3://{BUCKET}/{}", HELD.0),
            String::new(),
            HELD.1,
        ),
        (
            "a path of the cluster's own HDFS",
            "/diag/read/one.txt".to_string(),
            format!("printf %s '{}' | hadoop fs -put - /diag/read/one.txt;", HELD.1),
            HELD.1,
        ),
        (
            "an EMRFS object holding no bytes at all",
            format!("s3://{BUCKET}/diag/empty.txt"),
            String::new(),
            "",
        ),
    ];

    let mut launched: Vec<(&str, String, String, &str)> = Vec::new();
    for (case, path, setup, answers) in &rows {
        let prefix = format!("diag/served/{}", launched.len());
        let program = format!(
            "{setup} hadoop fs -cat {path} > /tmp/out 2>/tmp/err; \
             aws s3 cp /tmp/out s3://{BUCKET}/{prefix}.out; \
             wc -c < /tmp/err > /tmp/size; \
             aws s3 cp /tmp/size s3://{BUCKET}/{prefix}.size"
        );
        let request = launch_request(case, json!([step_config(case, shell(&program))]));
        let cluster_id = launch(&router, case, request).await;
        launched.push((case, cluster_id, prefix, answers));
    }

    for (case, cluster_id, prefix, answers) in &launched {
        let steps = drained(case, &router, cluster_id).await;
        let step = steps
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected the submitted step back"));
        assert_eq!(
            step["Status"]["State"].as_str(),
            Some("COMPLETED"),
            "case {case:?}: a read the filesystem performed exits zero, got {step}"
        );

        let held = object(&router, &format!("{prefix}.out")).await;
        assert_eq!(
            held.as_deref(),
            Some(*answers),
            "case {case:?}: standard output must hold the bytes the read answered, got {held:?}"
        );

        let size = object(&router, &format!("{prefix}.size")).await;
        assert_eq!(
            size.as_deref(),
            Some("0\n"),
            "case {case:?}: a read the filesystem performed reports nothing, got {size:?} bytes \
             on standard error"
        );
    }
}
