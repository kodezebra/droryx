//! The visit receipt: one line per item, with its own price snapshot and its
//! own status. The page is built from the same `Line` records the Counter shows,
//! and the status word comes from `Line::status()`, so paper cannot disagree
//! with the screen about what was paid.
//!
//! Waived and No charge are different words on paper, just as they are in the
//! UI: the first had a price the owner forgave, the second was never billed.

use printing::{Align, Document, Page};

use crate::db::{Line, day_label};
use crate::print::VisitDoc;
use crate::print::layout::{
    BODY_BOTTOM, INK, LEFT, MUTED, Style, TEXT_LEFT, TEXT_RIGHT, WIDTH, draw_continuation,
    draw_dark_table_header, draw_footer, draw_meta_strip, draw_row, draw_stat_card,
    draw_summary_card, safe_file_name, summary_card_height,
};

/// One line as it appears on paper. The name may take two rows; the money and
/// the status stay on the first so the columns keep their meaning.
struct Row {
    name: Vec<String>,
    price: String,
    status: String,
    paid: String,
    due: String,
}

/// The status word the Counter uses, without the check mark the PDF font
/// cannot show. Nothing here computes a payment state of its own.
fn status_word(line: &Line) -> &'static str {
    match line.status() {
        "Paid ✓" => "Paid",
        other => other,
    }
}

fn rows(doc: &VisitDoc) -> Vec<Row> {
    let name_style = Style {
        size: 8.6,
        bold: false,
        color: INK,
    };
    doc.lines
        .iter()
        .map(|line| Row {
            name: name_style.wrap(&line.name, 54.0),
            price: if line.price_minor == 0 {
                "No charge".to_owned()
            } else {
                doc.amount(line.price_minor)
            },
            status: status_word(line).to_owned(),
            paid: if line.paid_minor > 0 {
                format!("Paid {}", doc.amount(line.paid_minor))
            } else {
                String::new()
            },
            due: if line.price_minor == 0 || line.remaining_minor() == 0 {
                "-".to_owned()
            } else {
                doc.amount(line.remaining_minor())
            },
        })
        .collect()
}

/// A filename a clerk can find again: the queue number and the visit date.
pub fn file_name(doc: &VisitDoc) -> String {
    safe_file_name(
        &format!("receipt-q{}-", doc.visit.queue_no),
        &day_label(doc.visit.opened_at),
    )
}

/// Lay the visit out on A4 and return the PDF bytes.
pub fn pdf(doc: &VisitDoc) -> Vec<u8> {
    let rows = rows(doc);
    let billed: i64 = doc.lines.iter().map(|line| line.price_minor).sum();
    let collected: i64 = doc.lines.iter().map(|line| line.paid_minor).sum();
    let balance: i64 = doc.lines.iter().map(|line| line.remaining_minor()).sum();

    let mut pages = vec![Page::a4()];
    let context = format!("#{} - {}", doc.visit.queue_no, doc.date());
    let mut y = layout_masthead(&mut pages[0], doc, &context);

    draw_meta_strip(
        &mut pages[0],
        y + 2.0,
        &[
            ("PATIENT", doc.patient.full_name.as_str()),
            (
                "SEX / AGE",
                format!(
                    "{} / {}",
                    if doc.patient.sex.is_empty() {
                        "-"
                    } else {
                        &doc.patient.sex
                    },
                    doc.patient
                        .age
                        .map_or("-".to_owned(), |age| age.to_string())
                )
                .as_str(),
            ),
            ("ITEMS", rows.len().to_string().as_str()),
        ],
    );
    y += 12.0;

    // Three cards: who this is for, when it happened, and what is still due.
    let gap = 4.0;
    let first_w = 62.0;
    let second_w = 50.0;
    let third_w = WIDTH - first_w - second_w - gap * 2.0;
    let patient_style = Style {
        size: 10.2,
        bold: true,
        color: INK,
    };
    draw_stat_card(
        &mut pages[0],
        LEFT,
        y,
        first_w,
        26.0,
        "PATIENT",
        &doc.patient.full_name,
        &patient_style,
        Align::Left,
    );
    draw_stat_card(
        &mut pages[0],
        LEFT + first_w + gap,
        y,
        second_w,
        26.0,
        "QUEUE / DATE",
        &context,
        &Style {
            size: 8.6,
            bold: true,
            color: INK,
        },
        Align::Left,
    );
    let loud = Style {
        size: 12.2,
        bold: true,
        color: INK,
    };
    draw_stat_card(
        &mut pages[0],
        LEFT + first_w + second_w + gap * 2.0,
        y,
        third_w,
        26.0,
        "BALANCE DUE",
        &doc.amount(balance),
        &loud,
        Align::Right,
    );
    y += 30.0;

    // Table header: price is the snapshot on the line, balance is what is
    // still owed on that line. There is no hand-edited `paid` column.
    let header = [
        ("ITEM", Align::Left, TEXT_LEFT),
        ("PRICE", Align::Right, 106.0),
        ("STATUS", Align::Left, 112.0),
        ("BALANCE", Align::Right, TEXT_RIGHT),
    ];
    y = draw_dark_table_header(&mut pages[0], y, &header);

    for (index, row) in rows.iter().enumerate() {
        if y > BODY_BOTTOM - 12.0 {
            let mut page = Page::a4();
            let next = draw_continuation(&mut page, &doc.brand, "Visit receipt");
            pages.push(page);
            y = draw_dark_table_header(pages.last_mut().expect("page"), next, &header);
        }
        let page = pages.last_mut().expect("page");
        // `draw_row` takes a baseline: the first one must clear the dark
        // header band, not sit on top of it where ink-on-ink hides the row.
        draw_row(
            page,
            y + 4.9,
            index % 2 == 1,
            &[
                (&row.name[0], Align::Left, TEXT_LEFT),
                (row.price.as_str(), Align::Right, 106.0),
                (row.status.as_str(), Align::Left, 112.0),
                (row.due.as_str(), Align::Right, TEXT_RIGHT),
            ],
        );
        let mut step = 6.6;
        if let Some(second) = row.name.get(1) {
            draw_row(
                page,
                y + 4.2 + 4.9,
                false,
                &[(second, Align::Left, TEXT_LEFT)],
            );
            step += 4.2;
        }
        if !row.paid.is_empty() {
            Style {
                size: 7.0,
                bold: false,
                color: MUTED,
            }
            .put(page, TEXT_LEFT, y + step + 4.0, Align::Left, &row.paid);
            step += 4.8;
        }
        y += step;
    }

    // Summary card against the right edge: the figures the cashier repeats
    // back to the patient, with the balance as the one loud number.
    let card_height = summary_card_height(2, true);
    if y + card_height + 4.0 > BODY_BOTTOM {
        let mut page = Page::a4();
        y = draw_continuation(&mut page, &doc.brand, "Visit receipt");
        pages.push(page);
    }
    let card_x = 116.0;
    draw_summary_card(
        pages.last_mut().expect("page"),
        card_x,
        y + 4.0,
        TEXT_RIGHT - card_x,
        "PAYMENT",
        &[
            ("Billed".to_owned(), doc.amount(billed)),
            ("Collected".to_owned(), doc.amount(collected)),
        ],
        Some(("Balance due", &doc.amount(balance))),
    );

    let note = if doc.reprint {
        format!("Reprinted {} - balances as of printing", doc.date())
    } else {
        doc.brand.footer.clone()
    };
    let total_pages = pages.len();
    for (index, page) in pages.iter_mut().enumerate() {
        draw_footer(page, &doc.brand, &note, index + 1, total_pages);
    }

    let mut document = Document::new(pages.remove(0));
    for page in pages {
        document.push(page);
    }
    document.to_pdf()
}

/// The masthead is shared, but the kicker and its context belong to this
/// document; keeping that choice here leaves the layout module content-free.
fn layout_masthead(page: &mut Page, doc: &VisitDoc, context: &str) -> f64 {
    use crate::print::layout::draw_masthead;
    draw_masthead(page, &doc.brand, "VISIT RECEIPT", context)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{Line, Patient, Visit};
    use crate::print::layout::Brand;
    use crate::settings::Settings;
    use money::Currency;

    fn content(pdf: &[u8]) -> String {
        String::from_utf8_lossy(pdf)
            .split("\nstream\n")
            .skip(1)
            .map(|chunk| chunk.split("endstream").next().unwrap_or("").to_owned())
            .collect()
    }

    fn doc() -> VisitDoc {
        VisitDoc {
            brand: Brand::new(
                "Nakawa Clinic",
                "12 Main Rd",
                "0700 123",
                "TIN 1",
                "Thank you.",
            ),
            currency: Currency::UGX,
            patient: Patient {
                id: "p1".to_owned(),
                full_name: "Anna N.".to_owned(),
                phone: "0700 9".to_owned(),
                age: Some(34),
                sex: "F".to_owned(),
                allergies: "penicillin".to_owned(),
            },
            visit: Visit {
                id: "v1".to_owned(),
                patient_id: "p1".to_owned(),
                patient_name: "Anna N.".to_owned(),
                queue_no: 5,
                opened_at: 1_797_120_000,
                reason: "doctor".to_owned(),
                status: "done".to_owned(),
            },
            lines: vec![
                line("Consultation", "consultation", 0, 0, false),
                line("Malaria test", "lab", 2_000, 0, false),
                line("Artemether", "drug", 3_500, 3_500, false),
            ],
            reprint: false,
        }
    }

    fn line(name: &str, kind: &str, price: i64, paid: i64, waived: bool) -> Line {
        Line {
            id: format!("l-{name}"),
            visit_id: "v1".to_owned(),
            kind: kind.to_owned(),
            name: name.to_owned(),
            price_minor: price,
            collect_before: false,
            dose: String::new(),
            instructions: String::new(),
            prescriber: String::new(),
            source: String::new(),
            waived_by: waived.then(|| "Mary".to_owned()),
            on_account: false,
            paid_minor: paid,
            delivered_at: None,
            service_id: None,
            quantity_prescribed: 0,
            quantity_given: 0,
        }
    }

    #[test]
    fn a_receipt_shows_the_clinic_the_patient_and_each_snapshot() {
        let text = content(&pdf(&doc()));
        assert!(text.contains("Nakawa Clinic"), "{text}");
        assert!(text.contains("12 Main Rd"), "{text}");
        assert!(text.contains("Anna N."), "{text}");
        assert!(text.contains("Consultation"), "{text}");
        assert!(text.contains("Malaria test"), "{text}");
        assert!(text.contains("No charge"), "{text}");
        assert!(text.contains("USh 2000"), "{text}");
        assert!(text.contains("Balance due"), "{text}");
        // The word comes from the line, not from a separate payment flag.
        assert!(text.contains("Paid"), "{text}");
        assert!(text.contains("Thank you."), "{text}");
    }

    #[test]
    fn a_waived_fee_reads_waived_and_not_no_charge() {
        let mut d = doc();
        d.lines[0].price_minor = 2_000;
        d.lines[0].waived_by = Some("Mary".to_owned());
        let text = content(&pdf(&d));
        assert!(text.contains("Waived"), "{text}");
        assert!(text.contains("USh 2000"), "{text}");
    }

    #[test]
    fn a_reprint_says_so_in_the_footer() {
        let mut d = doc();
        d.reprint = true;
        let text = content(&pdf(&d));
        assert!(text.contains("Reprinted"), "{text}");
        assert!(text.contains("as of printing"), "{text}");
    }

    #[test]
    fn a_long_visit_continues_on_a_second_page() {
        let mut d = doc();
        d.lines = (0..40)
            .map(|i| line(&format!("Item {i}"), "lab", 1_000, 0, false))
            .collect();
        let bytes = pdf(&d);
        assert!(String::from_utf8_lossy(&bytes).contains("/Count 2"));
        let text = content(&bytes);
        assert!(text.contains("continued"), "{text}");
        assert!(text.contains("Page 1 of 2"), "{text}");
        assert!(text.contains("Page 2 of 2"), "{text}");
    }

    #[test]
    fn the_file_name_uses_the_queue_number_and_visit_date() {
        assert_eq!(file_name(&doc()), "receipt-q5-13-12-2026.pdf");
    }

    /// Write a real receipt for `pdftotext` / `pdftoppm`; no printer needed.
    #[test]
    #[ignore = "writes a sample PDF to /tmp/opencode"]
    fn dump_a4_sample() {
        std::fs::write("/tmp/opencode/clinic-a4-receipt.pdf", pdf(&doc())).expect("sample receipt");
    }

    #[test]
    fn an_empty_settings_file_still_prints_the_default_clinic() {
        let d = VisitDoc {
            brand: Brand::from_settings(&Settings::default()),
            ..doc()
        };
        assert!(content(&pdf(&d)).contains("DrOryx Clinic"));
    }
}
