//! CSV for Italian spreadsheets (`;`, decimal comma, UTF-8 with BOM) and a plain PDF.
use super::{Kind, Table};
use crate::modules::orders::totals::round;
use chrono::NaiveDate;
use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, Str};
use rust_decimal::Decimal;

fn display(value: &str, kind: Kind) -> String {
    match kind {
        Kind::Money => value
            .parse::<Decimal>()
            .map(|d| format!("{:.2}", round(d)).replace('.', ","))
            .unwrap_or_else(|_| value.into()),
        Kind::Number => value.replace('.', ","),
        Kind::Date => NaiveDate::parse_from_str(value, "%Y-%m-%d")
            .map(|d| d.format("%d/%m/%Y").to_string())
            .unwrap_or_else(|_| value.into()),
        Kind::Text => value.into(),
    }
}

/// Free text must never be run as a formula by the spreadsheet that opens it.
fn field(value: &str, kind: Kind) -> String {
    let mut text = display(value, kind);
    if kind == Kind::Text && text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        text.insert(0, '\'');
    }
    if text.contains([';', '"', '\r', '\n']) {
        text = format!("\"{}\"", text.replace('"', "\"\""));
    }
    text
}

pub fn csv(table: &Table) -> Vec<u8> {
    let mut out = String::from('\u{feff}');
    let header: Vec<&str> = table.columns.iter().map(|c| c.label).collect();
    out.push_str(&header.join(";"));
    out.push_str("\r\n");
    for row in &table.rows {
        let cells: Vec<String> = row
            .iter()
            .zip(&table.columns)
            .map(|(value, column)| field(value, column.kind))
            .collect();
        out.push_str(&cells.join(";"));
        out.push_str("\r\n");
    }
    out.into_bytes()
}

/// The PDF's built-in fonts use Windows-1252; other characters become `?`.
fn win_ansi(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| match c {
            '€' => 0x80,
            '…' => 0x85,
            '‘' => 0x91,
            '’' => 0x92,
            '“' => 0x93,
            '”' => 0x94,
            '–' => 0x96,
            '—' => 0x97,
            ' '..='~' | '\u{a0}'..='\u{ff}' => c as u8,
            _ => b'?',
        })
        .collect()
}

fn fit(text: &str, width: usize, right: bool) -> String {
    let length = text.chars().count();
    if length > width {
        let cut: String = text.chars().take(width.saturating_sub(1)).collect();
        return format!("{cut}…");
    }
    let pad = " ".repeat(width - length);
    if right {
        format!("{pad}{text}")
    } else {
        format!("{text}{pad}")
    }
}

const WIDTH: f32 = 842.0;
const HEIGHT: f32 = 595.0;
const MARGIN: f32 = 30.0;
/// Courier: every character is 0.6 of the font size wide, so columns align exactly.
const ADVANCE: f32 = 0.6;

/// Monospaced lines of the table, and the font size that makes them fit the page.
fn layout(table: &Table) -> (String, Vec<String>, f32) {
    let cells: Vec<Vec<String>> = table
        .rows
        .iter()
        .map(|row| {
            row.iter()
                .zip(&table.columns)
                .map(|(value, column)| display(value, column.kind).replace(['\r', '\n'], " "))
                .collect()
        })
        .collect();
    let fits = ((WIDTH - 2.0 * MARGIN) / (ADVANCE * 6.0)) as usize;
    let mut widths = Vec::new();
    // Text columns are shortened until the line fits at a readable size; figures never.
    for cap in [40usize, 30, 22, 16, 12] {
        widths = table
            .columns
            .iter()
            .enumerate()
            .map(|(i, column)| {
                let longest = cells
                    .iter()
                    .map(|row| row[i].chars().count())
                    .chain([column.label.chars().count()])
                    .max()
                    .unwrap_or(1);
                if column.kind == Kind::Text {
                    longest.min(cap)
                } else {
                    longest
                }
            })
            .collect::<Vec<usize>>();
        if widths.iter().sum::<usize>() + 2 * widths.len() <= fits {
            break;
        }
    }
    let line = |values: Vec<&str>| {
        values
            .iter()
            .zip(&widths)
            .zip(&table.columns)
            .map(|((value, &width), column)| {
                fit(
                    value,
                    width,
                    matches!(column.kind, Kind::Money | Kind::Number),
                )
            })
            .collect::<Vec<_>>()
            .join("  ")
    };
    let header = line(table.columns.iter().map(|c| c.label).collect());
    let mut lines: Vec<String> = cells
        .iter()
        .map(|row| line(row.iter().map(String::as_str).collect()))
        .collect();
    if lines.is_empty() {
        lines.push("Nessun dato per i filtri scelti.".into());
    } else if !table.totals.is_empty() {
        lines.push(String::new());
        lines.extend(table.totals.iter().map(|t| {
            format!(
                "{} (somma): {} {}",
                t.label,
                display(&t.value.to_string(), Kind::Money),
                t.currency
            )
        }));
    }
    let chars = header.chars().count().max(1) as f32;
    let size = ((WIDTH - 2.0 * MARGIN) / (ADVANCE * chars)).min(9.0);
    (header, lines, size)
}

fn text(content: &mut Content, font: Name, size: f32, x: f32, y: f32, value: &str) {
    content.begin_text();
    content.set_font(font, size);
    content.set_text_matrix([1.0, 0.0, 0.0, 1.0, x, y]);
    content.show(Str(&win_ansi(value)));
    content.end_text();
}

pub fn pdf(table: &Table, period: Option<(NaiveDate, NaiveDate)>) -> Vec<u8> {
    let (header, lines, size) = layout(table);
    let step = size * 1.4;
    let top = HEIGHT - MARGIN - 52.0;
    let per_page = (((top - MARGIN - 20.0) / step) as usize).max(1);
    let pages: Vec<&[String]> = lines.chunks(per_page).collect();
    let subtitle = match period {
        Some((from, to)) => format!(
            "Dal {} al {}",
            from.format("%d/%m/%Y"),
            to.format("%d/%m/%Y")
        ),
        None => "Situazione attuale".into(),
    };

    let (catalog, tree, mono, bold) = (Ref::new(1), Ref::new(2), Ref::new(3), Ref::new(4));
    let page_ref = |i: usize| Ref::new(5 + 2 * i as i32);
    let mut pdf = Pdf::new();
    pdf.catalog(catalog).pages(tree);
    pdf.pages(tree)
        .kids((0..pages.len()).map(page_ref))
        .count(pages.len() as i32);
    for (id, base) in [(mono, "Courier"), (bold, "Courier-Bold")] {
        pdf.type1_font(id)
            .base_font(Name(base.as_bytes()))
            .encoding_predefined(Name(b"WinAnsiEncoding"));
    }
    for (number, chunk) in pages.iter().enumerate() {
        let contents = Ref::new(6 + 2 * number as i32);
        let mut page = pdf.page(page_ref(number));
        page.parent(tree)
            .media_box(Rect::new(0.0, 0.0, WIDTH, HEIGHT))
            .contents(contents);
        page.resources()
            .fonts()
            .pair(Name(b"M"), mono)
            .pair(Name(b"B"), bold);
        page.finish();

        let mut content = Content::new();
        let title = format!("VyrnCore Commerce — {}", table.title);
        text(
            &mut content,
            Name(b"B"),
            13.0,
            MARGIN,
            HEIGHT - MARGIN - 13.0,
            &title,
        );
        text(
            &mut content,
            Name(b"M"),
            9.0,
            MARGIN,
            HEIGHT - MARGIN - 28.0,
            &subtitle,
        );
        text(&mut content, Name(b"B"), size, MARGIN, top, &header);
        for (i, line) in chunk.iter().enumerate() {
            let y = top - step * (i as f32 + 1.0) - 3.0;
            text(&mut content, Name(b"M"), size, MARGIN, y, line);
        }
        let footer = format!(
            "Documento gestionale, non fiscale. Pagina {} di {}",
            number + 1,
            pages.len()
        );
        text(&mut content, Name(b"M"), 7.0, MARGIN, MARGIN - 8.0, &footer);
        pdf.stream(contents, &content.finish());
    }
    pdf.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spreadsheet_formulas_are_neutralised_but_negative_amounts_are_kept() {
        assert_eq!(field("=HYPERLINK(1)", Kind::Text), "'=HYPERLINK(1)");
        assert_eq!(field("-2+3", Kind::Text), "'-2+3");
        assert_eq!(field("-12.5000", Kind::Money), "-12,50");
        assert_eq!(field("a;\"b\"", Kind::Text), "\"a;\"\"b\"\"\"");
        assert_eq!(field("2030-01-31", Kind::Date), "31/01/2030");
    }

    #[test]
    fn pdf_text_is_windows_1252_and_cells_are_cut_to_width() {
        assert_eq!(win_ansi("€ è 中"), [0x80, b' ', 0xE8, b' ', b'?']);
        assert_eq!(fit("abcdef", 4, false), "abc…");
        assert_eq!(fit("7", 3, true), "  7");
    }
}
