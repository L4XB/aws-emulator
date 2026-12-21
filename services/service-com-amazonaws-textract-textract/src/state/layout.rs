// SPDX-License-Identifier: CC0-1.0

//! What the LAYOUT of a page is: the `LAYOUT_*` blocks `AnalyzeDocument` answers a request
//! that asks for the `LAYOUT` feature with.
//!
//! AWS, on `Block$BlockType`, names what each of them is — "`LAYOUT_TITLE` - The main title of
//! the document", "`LAYOUT_HEADER` - Text located in the top margin of the document",
//! "`LAYOUT_FOOTER` - Text located in the bottom margin of the document",
//! "`LAYOUT_SECTION_HEADER` - The titles of sections within a document",
//! "`LAYOUT_PAGE_NUMBER` - The page number of the documents", "`LAYOUT_LIST` - Any information
//! grouped together in list form", "`LAYOUT_TABLE` - Indicates the location of a table in the
//! document", "`LAYOUT_KEY_VALUE` - Indicates the location of form key-values in a document"
//! and "`LAYOUT_TEXT` - Text that is present typically as a part of paragraphs in documents" —
//! and `AnalyzeDocumentRequest$FeatureTypes`: "Add LAYOUT to the list to return information
//! about the layout of the document."
//!
//! So every one of them is a RUN OF THE PAGE'S OWN LINES, named for the part the page sets
//! that run as, and that is what is derived here: the lines of the page are grouped into the
//! blocks the page itself lays them out in — a run of lines with no blank line between them,
//! the rows of one table, the items of one list — and each group is named from what was
//! MEASURED for it off the page: where it stands on the page, how tall its lines are set
//! against the rest of the page's, and what its own text says.
//!
//! Nothing here is derived from the request: a page carries the layout it was drawn with,
//! whichever feature the caller asked for, and `LAYOUT` is what reports it.
//!
//! `LAYOUT_FIGURE` ("the location of an image in a document") is the one member no group of
//! lines can be: it is the place of a PICTURE, and nothing in this service detects a picture
//! region — a page's pixels are read for the characters drawn on them ([`super::ocr`]) — so a
//! page reports none, rather than one named over the lines of its text.

use super::*;

/// How much of a page's height the band at its top and at its foot covers, which a line
/// standing clear of the body in is matter of the MARGIN rather than of the body
/// (`LAYOUT_HEADER`, `LAYOUT_FOOTER`).
///
/// NOT an AWS number: AWS states the two members as the text "located in the top margin" and
/// "in the bottom margin" of the document and fixes no band. A tenth of the page is the band a
/// document leaves clear above and below the body it sets — and standing in it is not enough on
/// its own: the line has to stand CLEAR of the body as well ([`CLEAR_OF_THE_BODY`]), so a page
/// whose body begins at its very top edge reports no header for its first line.
const MARGIN_BAND: f32 = 0.1;

/// How far below one line of a group the next may stand for the two to be one group of the
/// page's layout, in that line's own heights: a line and a half, which is the pitch a document
/// sets the lines of one paragraph at. A gap wider than that is the blank line a page divides
/// one block of its layout from the next with.
const SAME_GROUP: f32 = 1.5;

/// The same gap, as what makes a line stand CLEAR of the body: a line further than this from
/// every other line of the page is set apart from the body of it, which is what a header, a
/// footer, a title and a page number all are.
const CLEAR_OF_THE_BODY: f32 = SAME_GROUP;

/// How much taller than the page's own body lines a line must be SET for it to be a title
/// rather than a line of the body, as a share of the body's own line height: a fifth.
///
/// What it is for: a document sets its title, and the heading of each of its sections, in a
/// larger size than the body it heads — that is what makes it a title on the page rather than a
/// first line — and the height of a line of text is measured off the page's own pixels
/// ([`super::ocr`]), so this is read from the document rather than assumed. A fifth is past
/// what the ascenders and descenders a line happens to carry move its measured height by, and
/// well inside the step from a body size to a heading size.
const TALLER_THAN_THE_BODY: f32 = 1.2;

/// The marks a page sets the items of a LIST with, at the head of the item's own line.
///
/// Source: the bullets and the numbering a document's own lists are set with — the bullet
/// characters a page draws (`•`, `·`, `◦`, `-`, `*`) and a leading number or letter punctuated
/// as an item (`1.`, `1)`, `(1)`, `a.`). A line that opens with one of those is an item of a
/// list; a run of them is the list.
const BULLETS: &[char] = &['•', '·', '◦', '‣', '-', '–', '*'];

/// The word a page writes a page number with, where it writes one at all
/// (`LAYOUT_PAGE_NUMBER`).
const PAGE_WORD: &str = "PAGE";

/// The word a page writes a page number's total with: `3 of 12`, `Page 3 of 12`.
const OF_WORD: &str = "OF";

/// Which part of a page's layout one group of its lines is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Title,
    SectionHeader,
    Header,
    Footer,
    PageNumber,
    List,
    Table,
    KeyValue,
    Text,
}

impl Part {
    /// The `BlockType` this part is reported as.
    fn block_type(self) -> &'static str {
        match self {
            Self::Title => "LAYOUT_TITLE",
            Self::SectionHeader => "LAYOUT_SECTION_HEADER",
            Self::Header => "LAYOUT_HEADER",
            Self::Footer => "LAYOUT_FOOTER",
            Self::PageNumber => "LAYOUT_PAGE_NUMBER",
            Self::List => "LAYOUT_LIST",
            Self::Table => "LAYOUT_TABLE",
            Self::KeyValue => "LAYOUT_KEY_VALUE",
            Self::Text => "LAYOUT_TEXT",
        }
    }
}

/// The `LAYOUT_*` blocks of one page, and their ids in page order.
///
/// Each block spans the lines of its own group — the `CHILD` relationship names them, and the
/// `Geometry` is the extent of exactly those lines — so a caller reads the page's layout as the
/// groups of its own text rather than as a second copy of it. The `Confidence` is the one
/// measured over the characters of those lines ([`super::words_confidence`]).
pub(super) fn layout_blocks(
    key: &str,
    page_index: usize,
    page_number: i32,
    lines: &[LineLayout],
) -> (Vec<Block>, Vec<String>) {
    let mut out = Vec::new();
    let mut ids = Vec::new();
    let body = body_height(lines);
    let groups = grouped(lines, body);
    for (at, group) in groups.iter().enumerate() {
        // A group holds at least one line by construction; one that somehow holds none has no
        // part of the page to report.
        let Some(first) = group.first() else {
            continue;
        };
        let part = part_of(group, &groups, at, page_index, body, lines);
        let id = block_id(key, part.block_type(), &[page_index, at]);
        let mut block = new_block(part.block_type(), id.clone(), page_number);
        let words: Vec<&WordLayout> = group.iter().flat_map(|line| line.words.iter()).collect();
        block.confidence = Some(words_confidence(first, &words));
        block.geometry = Some(
            Region::spanning(group.iter().map(|line| &line.region), first.rotation)
                .unwrap_or_else(|| first.region.clone())
                .geometry(),
        );
        block.relationships = Some(vec![relationship(
            "CHILD",
            group.iter().map(|line| line.id.clone()).collect(),
        )]);
        ids.push(id);
        out.push(block);
    }
    (out, ids)
}

/// The page's lines in the groups the page itself lays them out in: a run of lines with no
/// blank line between them, with a run of table rows, a run of list items and a line set larger
/// than the body each kept to itself.
///
/// What divides two groups is the page's own setting: the gap between two lines
/// ([`SAME_GROUP`]), and whether the two lines are the same KIND of line — a row of a table is
/// not a line of the paragraph above it however close it stands, and neither is an item of a
/// list or a heading set larger than the text it heads.
fn grouped(lines: &[LineLayout], body: f32) -> Vec<Vec<&LineLayout>> {
    let mut groups: Vec<Vec<&LineLayout>> = Vec::new();
    for line in lines {
        let same = groups.last().and_then(|group| group.last()).is_some_and(|held| {
            kind_of(held, body) == kind_of(line, body) && follows(held, line)
        });
        match groups.last_mut().filter(|_| same) {
            Some(group) => group.push(line),
            None => groups.push(vec![line]),
        }
    }
    groups
}

/// What KIND of line this is, for the grouping. Two lines of different kinds are never one
/// group, however close the page sets them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A row of a table: cells with a column break between them.
    TableRow,
    /// An item of a list: a line opening with a mark of its own.
    ListItem,
    /// A line set larger than the body of the page: a title or the heading of a section.
    Heading,
    /// A labelled field: a line that names what it reports.
    Labelled,
    /// A line of running text.
    Running,
}

/// Which kind `line` is.
fn kind_of(line: &LineLayout, body: f32) -> Kind {
    if !line.cells.is_empty() {
        return Kind::TableRow;
    }
    if opens_a_list_item(&line.text) {
        return Kind::ListItem;
    }
    if taller_than_the_body(line, body) {
        return Kind::Heading;
    }
    if line.split.is_some() {
        return Kind::Labelled;
    }
    Kind::Running
}

/// Whether `line` follows `held` with no blank line between them, as the page set the two
/// ([`SAME_GROUP`]).
fn follows(held: &LineLayout, line: &LineLayout) -> bool {
    let height = held.region.bbox.height.max(line.region.bbox.height);
    if height <= 0.0 {
        return true;
    }
    let gap = line.region.bbox.top - (held.region.bbox.top + held.region.bbox.height);
    gap <= SAME_GROUP * height
}

/// Which part of the page's layout `group` is.
///
/// Read in the order the parts are told apart by: what the lines ARE (the rows of a table, the
/// items of a list) before where they STAND, since a table in the foot of a page is a table and
/// not a footer; what a single line standing CLEAR of the body is — the page number, the matter
/// of a margin, a heading — before what the line would be inside the body, since a page sets
/// each of those apart from the body on purpose; and a labelled field before the running text
/// it would otherwise be.
fn part_of(
    group: &[&LineLayout],
    groups: &[Vec<&LineLayout>],
    at: usize,
    page_index: usize,
    body: f32,
    lines: &[LineLayout],
) -> Part {
    if group.iter().all(|line| !line.cells.is_empty()) {
        return Part::Table;
    }
    if group.iter().all(|line| opens_a_list_item(&line.text)) {
        return Part::List;
    }
    if let [only] = group {
        if let Some(part) = part_of_one_line(only, groups, at, page_index, body, lines) {
            return part;
        }
    }
    if group.iter().all(|line| line.split.is_some()) {
        return Part::KeyValue;
    }
    Part::Text
}

/// Which part of the page's layout a group of ONE line is, where it is one of the parts a page
/// sets a single line apart as: a page number, the matter of a margin, the main title or the
/// heading of a section. `None` for a line that is none of them.
fn part_of_one_line(
    only: &LineLayout,
    groups: &[Vec<&LineLayout>],
    at: usize,
    page_index: usize,
    body: f32,
    lines: &[LineLayout],
) -> Option<Part> {
    let clear = stands_clear(only, lines);
    let middle = only.region.bbox.top + only.region.bbox.height / 2.0;
    if clear && middle > 1.0 - MARGIN_BAND {
        // In the band at the foot of the page, clear of the body: the page number where its
        // text is one, and the matter of the bottom margin otherwise.
        return Some(if reads_as_a_page_number(&only.text) {
            Part::PageNumber
        } else {
            Part::Footer
        });
    }
    if reads_as_a_page_number(&only.text) && clear {
        return Some(Part::PageNumber);
    }
    // Set LARGER than the body of the page: the main title where it heads the first page, and
    // the heading of a section anywhere else. A document sets both above the text they head.
    if taller_than_the_body(only, body) && groups.len() > at + 1 {
        // The MAIN title is the first of them on the document's first page — a page may set a
        // running header above it, so it is the first TALLER group rather than the first group
        // of all — and every other is the heading of a section.
        let first_of_the_page = groups[..at].iter().all(|held| match held.as_slice() {
            [one] => !taller_than_the_body(one, body),
            _ => true,
        });
        return Some(if page_index == 0 && first_of_the_page {
            Part::Title
        } else {
            Part::SectionHeader
        });
    }
    if clear && middle < MARGIN_BAND {
        return Some(Part::Header);
    }
    None
}

/// How tall the page sets the lines of its BODY, as the median of its own line heights: what a
/// line set larger than the body is measured against ([`TALLER_THAN_THE_BODY`]).
fn body_height(lines: &[LineLayout]) -> f32 {
    let mut heights: Vec<f32> = lines
        .iter()
        .map(|line| line.region.bbox.height)
        .filter(|height| *height > 0.0)
        .collect();
    if heights.is_empty() {
        return 0.0;
    }
    heights.sort_by(f32::total_cmp);
    heights[heights.len() / 2]
}

/// Whether this line is SET taller than the page's body lines.
fn taller_than_the_body(line: &LineLayout, body: f32) -> bool {
    body > 0.0 && line.region.bbox.height >= TALLER_THAN_THE_BODY * body
}

/// Whether `line` stands CLEAR of every other line of the page ([`CLEAR_OF_THE_BODY`]): a line
/// a page sets apart from its body, which a header, a footer, a title and a page number each
/// are. A page of one line only — which has no body to stand clear of — does not.
fn stands_clear(line: &LineLayout, lines: &[LineLayout]) -> bool {
    let height = line.region.bbox.height;
    if height <= 0.0 || lines.len() < 2 {
        return false;
    }
    let top = line.region.bbox.top;
    let bottom = top + height;
    lines
        .iter()
        .filter(|other| other.index != line.index)
        .all(|other| {
            let other_top = other.region.bbox.top;
            let other_bottom = other_top + other.region.bbox.height;
            let gap = if other_top >= bottom {
                other_top - bottom
            } else if top >= other_bottom {
                top - other_bottom
            } else {
                0.0
            };
            gap > CLEAR_OF_THE_BODY * height
        })
}

/// Whether this line opens as an item of a LIST: a bullet the page drew, or a number or letter
/// punctuated as an item ([`BULLETS`]).
fn opens_a_list_item(text: &str) -> bool {
    let mut characters = text.trim_start().chars();
    let Some(first) = characters.next() else {
        return false;
    };
    if BULLETS.contains(&first) {
        // A bullet is the item's mark only where the item's own text follows it.
        return characters.next().is_some_and(char::is_whitespace);
    }
    // A number or a letter, punctuated as an item: `1.`, `1)`, `(1)`, `a.`.
    let open = first == '(';
    let mut mark = String::new();
    let mut head = if open { characters.next() } else { Some(first) };
    while let Some(character) = head.filter(char::is_ascii_alphanumeric) {
        mark.push(character);
        head = characters.next();
    }
    if mark.is_empty() {
        return false;
    }
    // A mark of several characters is a number; one of a single character may be a letter.
    if mark.len() > 1 && !mark.chars().all(|character| character.is_ascii_digit()) {
        return false;
    }
    match head {
        Some(')') if open => true,
        Some(')' | '.') => true,
        _ => false,
    }
}

/// Whether this line's text READS as a page number: the number alone, the number against the
/// page's own word for it, or a number of a total — `7`, `Page 7`, `7 of 12`, `Page 7 of 12`,
/// each with whatever the page rules it off with (`- 7 -`).
fn reads_as_a_page_number(text: &str) -> bool {
    let trimmed = text.trim_matches(|ch: char| !ch.is_ascii_alphanumeric());
    let mut words = trimmed.split_whitespace().peekable();
    let Some(first) = words.next() else {
        return false;
    };
    let number = |word: &str| !word.is_empty() && word.chars().all(|ch| ch.is_ascii_digit());
    let mut head = first;
    if first.eq_ignore_ascii_case(PAGE_WORD) {
        let Some(next) = words.next() else {
            return false;
        };
        head = next;
    }
    if !number(head) {
        return false;
    }
    match (words.next(), words.next(), words.next()) {
        (None, _, _) => true,
        (Some(of), Some(total), None) => of.eq_ignore_ascii_case(OF_WORD) && number(total),
        _ => false,
    }
}
