// SPDX-License-Identifier: CC0-1.0

//! The X12 acknowledgment documents a transformer job GENERATES for the EDI file it read.
//!
//! An inbound X12 capability can be configured to answer each file it processes with an
//! acknowledgment: a FUNCTIONAL acknowledgment (`997`), which reports what the functional
//! groups and transaction sets of the file were, and a TECHNICAL acknowledgment (`TA1`),
//! which reports the interchange envelope itself. Which of the two is owed is
//! `X12AcknowledgmentOptions` — `functionalAcknowledgment` is "whether functional
//! acknowledgments (997/999) should be generated for incoming X12 transactions",
//! `technicalAcknowledgment` "whether technical acknowledgments (TA1) should be generated
//! for incoming X12 interchanges" — and `GENERATE_WITHOUT_TRANSACTION_SET_RESPONSE_LOOP`
//! is the functional acknowledgment without its per-transaction loop ("B2B Data
//! Interchange skips the AK2_Loop when generating an acknowledgment document").
//!
//! Every value either document carries is READ OFF the file being acknowledged — the
//! interchange's own sender and receiver (exchanged, because the acknowledgment travels
//! back), its control number, date and time, each functional group's identifier code and
//! control number and each transaction set's identifier and control number — so nothing
//! here is invented and an acknowledgment cannot describe a file that was not read. The
//! three characters the document is delimited with are the file's own, so the
//! acknowledgment and the file it acknowledges are one exchange.
//!
//! This is not a second copy of this service's X12 WRITER. That writer
//! (`super::super::test_conversion`) serialises a B2Bi document a CALLER supplied, keyed by
//! element position, with the characters X12 senders delimit with; what is assembled here is
//! a document this service GENERATES from the envelopes of a file it read, segment by
//! segment, delimited with that file's own three characters — there is no caller document to
//! serialise and no delimiter to choose. The only shared mechanic is joining a segment's
//! elements with the element separator, which is the three-line [`Writer::write`] below.

use crate::ops::test_parsing::{ReadGroup, ReadInterchange};

/// The `X12FunctionalAcknowledgment` / `X12TechnicalAcknowledgment` value that asks for
/// nothing (`smithy_query(query="shape",shape="X12FunctionalAcknowledgment")`).
pub(crate) const DO_NOT_GENERATE: &str = "DO_NOT_GENERATE";

/// The functional-acknowledgment value that leaves out the transaction-set response loop,
/// and the one that asks for every segment of the document.
pub(crate) const GENERATE_WITHOUT_TRANSACTION_SET_RESPONSE_LOOP: &str =
    "GENERATE_WITHOUT_TRANSACTION_SET_RESPONSE_LOOP";
pub(crate) const GENERATE_ALL_SEGMENTS: &str = "GENERATE_ALL_SEGMENTS";

/// The transaction set a functional acknowledgment IS, and the segment a technical
/// acknowledgment IS — what each generated file is named after.
pub(crate) const FUNCTIONAL_ACKNOWLEDGMENT: &str = "997";
pub(crate) const TECHNICAL_ACKNOWLEDGMENT: &str = "TA1";

/// The `GS01` functional identifier code of a functional acknowledgment: `FA`, the code X12
/// assigns the 997 transaction set (the same table `super::super::create_starter_mapping_template`
/// reads for its own 997 group).
const FUNCTIONAL_ACKNOWLEDGMENT_GROUP: &str = "FA";

/// The transaction set control number the FIRST generated transaction set carries. X12
/// requires `ST02` to be unique within a functional group, and an acknowledgment carries one
/// transaction set per functional group it acknowledges, so each is numbered from here
/// ([`transaction_set_control_number`]).
const FIRST_CONTROL_NUMBER: usize = 1;

/// `ST02`/`SE02` of the `at`-th (zero-based) transaction set of a generated acknowledgment:
/// the control number as X12 writes it, four digits wide.
fn transaction_set_control_number(at: usize) -> String {
    format!("{:04}", at + FIRST_CONTROL_NUMBER)
}

/// `TA104` / `AK501` / `AK901`: the acknowledgment code for content that was ACCEPTED,
/// which is what a file this service transformed was.
const ACCEPTED: &str = "A";

/// `TA105`: the interchange note code for an interchange with no error.
const NO_INTERCHANGE_ERROR: &str = "000";

/// `ISA14`: an acknowledgment does not itself ask to be acknowledged.
const NO_ACKNOWLEDGMENT_REQUESTED: &str = "0";

/// The content type an EDI file is written with.
pub(crate) const CONTENT_TYPE: &str = "application/edi-x12";

/// The instant a generated acknowledgment is dated, in the two widths X12 dates with: `ISA09`
/// is `YYMMDD` and `GS04` is `CCYYMMDD`, and both the interchange and the group are timed
/// `HHMM`.
pub(crate) struct Stamp {
    /// `CCYYMMDD`.
    long_date: String,
    /// `YYMMDD`.
    short_date: String,
    /// `HHMM`.
    time: String,
}

impl Stamp {
    /// The stamp for `at`, read off its RFC 3339 rendering (`CCYY-MM-DDTHH:MM:SSZ`).
    pub(crate) fn at(at: ::aws_smithy_types::DateTime) -> Self {
        let rendered = at
            .fmt(::aws_smithy_types::date_time::Format::DateTime)
            .unwrap_or_default();
        let digits: Vec<char> = rendered.chars().filter(char::is_ascii_digit).collect();
        let field = |from: usize, len: usize| -> String {
            digits.iter().skip(from).take(len).collect::<String>()
        };
        let long_date = field(0, 8);
        Self {
            short_date: long_date.chars().skip(2).collect(),
            long_date,
            time: field(8, 4),
        }
    }
}

/// How an acknowledgment interchange is written: the delimiters of the file it acknowledges
/// and the instant it is generated at.
pub(crate) struct Writer {
    /// The character between two elements of a segment.
    element: char,
    /// The character that ends a segment.
    segment: char,
    stamp: Stamp,
}

impl Writer {
    /// A writer delimiting as `delimiters` — `(element, component, segment)`, as
    /// [`crate::ops::test_parsing::ReadFile::delimiters`] reports them — and dating what it
    /// writes at `stamp`.
    pub(crate) fn new(delimiters: (char, char, char), stamp: Stamp) -> Self {
        let (element, _component, segment) = delimiters;
        Self {
            element,
            segment,
            stamp,
        }
    }

    /// One segment: its identifier, then its elements, then the terminator.
    fn write(&self, out: &mut String, id: &str, elements: &[String]) {
        out.push_str(id);
        for element in elements {
            out.push(self.element);
            out.push_str(element);
        }
        out.push(self.segment);
    }

    /// The interchange control header an acknowledgment of the interchange whose ISA
    /// elements are `isa` travels under.
    ///
    /// The sender and the receiver are EXCHANGED — the acknowledgment goes back to whoever
    /// sent the file — and the authorization, security, repetition, version, usage and
    /// component fields are the acknowledged interchange's own, because the two travel the
    /// same exchange. Its own control number is the control number of the interchange it
    /// acknowledges, so a reader pairs the two and two acknowledgments of one job never
    /// collide.
    fn interchange_header(&self, isa: &[String]) -> Vec<String> {
        let at = |position: usize| -> String {
            isa.get(position.saturating_sub(1)).cloned().unwrap_or_default()
        };
        vec![
            at(1),
            at(2),
            at(3),
            at(4),
            at(7),
            at(8),
            at(5),
            at(6),
            self.stamp.short_date.clone(),
            self.stamp.time.clone(),
            at(11),
            at(12),
            at(13),
            NO_ACKNOWLEDGMENT_REQUESTED.to_string(),
            at(15),
            at(16),
        ]
    }

    /// The `IEA` trailer closing an acknowledgment of the interchange `isa` names, holding
    /// `groups` functional groups.
    fn interchange_trailer(&self, isa: &[String], groups: usize) -> Vec<String> {
        vec![
            groups.to_string(),
            isa.get(12).cloned().unwrap_or_default(),
        ]
    }
}

/// The FUNCTIONAL acknowledgment (`997`) of the file whose interchanges are `envelopes`, or
/// `None` when the file declared no functional group to acknowledge.
///
/// One interchange per acknowledged interchange, each holding one `FA` functional group with
/// one `997` transaction set per functional group the file held: `AK1` names that group's
/// identifier code and control number, the `AK2`/`AK5` loop names each transaction set it
/// held (left out for `GENERATE_WITHOUT_TRANSACTION_SET_RESPONSE_LOOP`), and `AK9` counts
/// the transaction sets included, received and accepted.
pub(crate) fn functional_acknowledgment(
    envelopes: &[ReadInterchange],
    writer: &Writer,
    transaction_set_loop: bool,
) -> Option<String> {
    let mut out = String::new();
    for interchange in envelopes {
        if interchange.groups.is_empty() {
            continue;
        }
        writer.write(&mut out, "ISA", &writer.interchange_header(&interchange.isa));
        writer.write(&mut out, "GS", &functional_group_header(interchange, writer));
        for (at, group) in interchange.groups.iter().enumerate() {
            write_997(&mut out, writer, group, at, transaction_set_loop);
        }
        writer.write(
            &mut out,
            "GE",
            &[
                interchange.groups.len().to_string(),
                group_control_number(interchange),
            ],
        );
        writer.write(
            &mut out,
            "IEA",
            &writer.interchange_trailer(&interchange.isa, 1),
        );
    }
    (!out.is_empty()).then_some(out)
}

/// The `GS` of the acknowledgment's own functional group: the `FA` group, with the
/// acknowledged group's application sender and receiver exchanged and its responsible agency
/// and version carried over, since the acknowledgment is written to the same standard.
fn functional_group_header(interchange: &ReadInterchange, writer: &Writer) -> Vec<String> {
    let first = interchange.groups.first();
    let at = |position: usize| -> String {
        first
            .and_then(|group| group.gs.get(position.saturating_sub(1)))
            .cloned()
            .unwrap_or_default()
    };
    vec![
        FUNCTIONAL_ACKNOWLEDGMENT_GROUP.to_string(),
        at(3),
        at(2),
        writer.stamp.long_date.clone(),
        writer.stamp.time.clone(),
        group_control_number(interchange),
        at(7),
        at(8),
    ]
}

/// The control number the acknowledgment's functional group carries: the control number of
/// the first group it acknowledges, for the same reason the interchange carries the
/// acknowledged interchange's.
fn group_control_number(interchange: &ReadInterchange) -> String {
    interchange
        .groups
        .first()
        .and_then(|group| group.gs.get(5))
        .cloned()
        .unwrap_or_default()
}

/// One `997` transaction set, acknowledging the functional group `group`, as the `at`-th
/// (zero-based) transaction set of the acknowledgment's own functional group.
fn write_997(
    out: &mut String,
    writer: &Writer,
    group: &ReadGroup,
    at: usize,
    transaction_set_loop: bool,
) {
    let mut body: Vec<(&str, Vec<String>)> = vec![(
        "AK1",
        vec![
            group.gs.first().cloned().unwrap_or_default(),
            group.gs.get(5).cloned().unwrap_or_default(),
        ],
    )];
    if transaction_set_loop {
        for transaction in &group.transactions {
            body.push((
                "AK2",
                vec![
                    transaction.first().cloned().unwrap_or_default(),
                    transaction.get(1).cloned().unwrap_or_default(),
                ],
            ));
            body.push(("AK5", vec![ACCEPTED.to_string()]));
        }
    }
    let counted = group.transactions.len().to_string();
    body.push((
        "AK9",
        vec![
            ACCEPTED.to_string(),
            counted.clone(),
            counted.clone(),
            counted,
        ],
    ));

    // `SE01` counts the segments of the transaction set, ST and SE included.
    let segments = body.len() + 2;
    let control = transaction_set_control_number(at);
    writer.write(
        out,
        "ST",
        &[FUNCTIONAL_ACKNOWLEDGMENT.to_string(), control.clone()],
    );
    for (id, elements) in &body {
        writer.write(out, id, elements);
    }
    writer.write(out, "SE", &[segments.to_string(), control]);
}

/// The TECHNICAL acknowledgment (`TA1`) of the file whose interchanges are `envelopes`, or
/// `None` for a file that declared no interchange.
///
/// `TA1` acknowledges the INTERCHANGE, so it carries no functional group at all: one
/// interchange per acknowledged interchange, holding the acknowledged control number, the
/// date and time that interchange declared, and the acknowledgment and note codes of an
/// interchange taken without error.
pub(crate) fn technical_acknowledgment(
    envelopes: &[ReadInterchange],
    writer: &Writer,
) -> Option<String> {
    let mut out = String::new();
    for interchange in envelopes {
        let at = |position: usize| -> String {
            interchange
                .isa
                .get(position.saturating_sub(1))
                .cloned()
                .unwrap_or_default()
        };
        writer.write(&mut out, "ISA", &writer.interchange_header(&interchange.isa));
        writer.write(
            &mut out,
            "TA1",
            &[
                at(13),
                at(9),
                at(10),
                ACCEPTED.to_string(),
                NO_INTERCHANGE_ERROR.to_string(),
            ],
        );
        writer.write(
            &mut out,
            "IEA",
            &writer.interchange_trailer(&interchange.isa, 0),
        );
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::test_parsing::read_x12;

    /// A two-group interchange, the second group holding two transaction sets, so a row can
    /// tell a per-group AK1 from a per-transaction AK2.
    const TWO_GROUPS: &str = "ISA*00*          *00*          *ZZ*SENDERID       *ZZ*RECEIVERID    \
                              *240101*1200*U*00401*000000123*0*P*>~\
                              GS*PO*SENDERAPP*RECEIVERAPP*20240101*1200*000000045*X*004010~\
                              ST*850*0001~BEG*00*SA*PO-1**20240101~SE*3*0001~\
                              GE*1*000000045~\
                              GS*PO*SENDERAPP*RECEIVERAPP*20240101*1200*000000046*X*004010~\
                              ST*850*0002~BEG*00*SA*PO-2**20240101~SE*3*0002~\
                              ST*850*0003~BEG*00*SA*PO-3**20240101~SE*3*0003~\
                              GE*2*000000046~\
                              IEA*2*000000123~";

    /// The stamp every row below writes with, so an assertion names a fixed date and time
    /// rather than the clock's.
    fn writer(content: &str) -> Writer {
        let file = read_x12(content).expect("the fixture is an X12 interchange");
        Writer::new(
            file.delimiters(),
            Stamp::at(::aws_smithy_types::DateTime::from_secs(1_767_225_600)),
        )
    }

    /// RULE: a functional acknowledgment reports the file's own envelopes — one `AK1` per
    /// functional group, naming that group's identifier code and control number, and `AK9`
    /// counting its transaction sets.
    #[test]
    fn the_functional_acknowledgment_reports_each_group_of_the_file() {
        let file = read_x12(TWO_GROUPS).expect("the fixture is an X12 interchange");
        let written = functional_acknowledgment(&file.envelopes(), &writer(TWO_GROUPS), true)
            .expect("a file holding functional groups is acknowledged");
        for expected in [
            // The acknowledgment travels back: the file's receiver is its sender.
            "ISA*00*          *00*          *ZZ*RECEIVERID    *ZZ*SENDERID       *260101*0000*U*\
             00401*000000123*0*P*>~",
            "GS*FA*RECEIVERAPP*SENDERAPP*20260101*0000*000000045*X*004010~",
            "ST*997*0001~",
            "AK1*PO*000000045~",
            "AK2*850*0001~",
            "AK5*A~",
            "AK9*A*1*1*1~",
            "SE*6*0001~",
            // The second acknowledged group is the SECOND transaction set of the
            // acknowledgment's own group, so X12's uniqueness of ST02 within a group holds.
            "ST*997*0002~",
            "AK1*PO*000000046~",
            "AK2*850*0002~",
            "AK2*850*0003~",
            "AK9*A*2*2*2~",
            "SE*8*0002~",
            "GE*2*000000045~",
            "IEA*1*000000123~",
        ] {
            assert!(
                written.contains(expected),
                "expected the acknowledgment to carry {expected:?}, got {written:?}"
            );
        }
    }

    /// RULE: `GENERATE_WITHOUT_TRANSACTION_SET_RESPONSE_LOOP` leaves out the `AK2`/`AK5`
    /// loop and nothing else.
    #[test]
    fn the_acknowledgment_without_the_response_loop_keeps_every_other_segment() {
        let file = read_x12(TWO_GROUPS).expect("the fixture is an X12 interchange");
        let written = functional_acknowledgment(&file.envelopes(), &writer(TWO_GROUPS), false)
            .expect("a file holding functional groups is acknowledged");
        for absent in ["AK2*", "AK5*"] {
            assert!(
                !written.contains(absent),
                "expected no {absent:?} segment, got {written:?}"
            );
        }
        for expected in ["AK1*PO*000000045~", "AK9*A*1*1*1~", "AK1*PO*000000046~"] {
            assert!(
                written.contains(expected),
                "expected the acknowledgment to carry {expected:?}, got {written:?}"
            );
        }
    }

    /// RULE: a technical acknowledgment reports the INTERCHANGE — its control number, date
    /// and time — and carries no functional group at all.
    #[test]
    fn the_technical_acknowledgment_reports_the_interchange_envelope() {
        let file = read_x12(TWO_GROUPS).expect("the fixture is an X12 interchange");
        let written = technical_acknowledgment(&file.envelopes(), &writer(TWO_GROUPS))
            .expect("a file holding an interchange is acknowledged");
        assert!(
            written.contains("TA1*000000123*240101*1200*A*000~"),
            "expected the acknowledged interchange's own control number, date and time, got \
             {written:?}"
        );
        assert!(
            written.contains("IEA*0*000000123~") && !written.contains("GS*"),
            "expected an interchange holding no functional group, got {written:?}"
        );
    }

    /// RULE: an acknowledgment is delimited with the delimiters of the file it acknowledges.
    ///
    /// The rows span what the rule generalises over — which characters the file declared:
    /// the common `*`/`~` pair, and a file delimiting with characters X12 also allows.
    #[test]
    fn an_acknowledgment_carries_the_delimiters_of_the_file_it_acknowledges() {
        let rows: [(&str, char, char); 2] = [("the usual delimiters", '*', '~'), ("| and \n", '|', '\n')];
        for (case, element, segment) in rows {
            let content = TWO_GROUPS.replace('*', &element.to_string()).replace(
                '~',
                &segment.to_string(),
            );
            let file = read_x12(&content).expect("the fixture is an X12 interchange");
            let written = technical_acknowledgment(&file.envelopes(), &writer(&content))
                .unwrap_or_default();
            let expected = format!("TA1{element}000000123{element}240101");
            assert!(
                written.contains(&expected) && written.ends_with(segment),
                "case {case:?}: expected a document delimited with {element:?} and {segment:?}, \
                 got {written:?}"
            );
        }
    }
}
