//! The combined prescription for one visit: every drug line, with the dose,
//! instructions, quantity and prescriber snapshotted onto the line.
//!
//! A prescription is a clinical document. It never calls `VisitDoc::amount`,
//! never reads a payment status and never shows a price — the same rule that
//! keeps the doctor's screen free of money extends to paper. The leak tests at
//! the bottom of this file guard that rule.

use printing::{Align, Document, Page};

use crate::db::day_label;
use crate::print::VisitDoc;
use crate::print::layout::{
    BAND, BODY_BOTTOM, INK, LEFT, MUTED, ON_BAND, Style, TEXT_LEFT, WIDTH, draw_continuation,
    draw_dark_table_header, draw_footer, draw_meta_strip, draw_row, draw_stat_card, safe_file_name,
};

/// One prescribed medicine as it appears on paper.
struct Row {
    name: Vec<String>,
    dose: Vec<String>,
    quantity: String,
    prescriber: String,
}

fn rows(doc: &VisitDoc) -> Vec<Row> {
    let body = Style {
        size: 8.6,
        bold: false,
        color: INK,
    };
    let small = Style {
        size: 7.4,
        bold: false,
        color: MUTED,
    };
    doc.lines
        .iter()
        .filter(|line| line.kind == "drug")
        .map(|line| {
            let dose = format!("{} {}", line.dose.trim(), line.instructions.trim())
                .trim()
                .to_owned();
            Row {
                name: body.wrap(&line.name, 52.0),
                dose: small.wrap(if dose.is_empty() { "-" } else { &dose }, 52.0),
                quantity: if line.quantity_prescribed > 0 {
                    line.quantity_prescribed.to_string()
                } else {
                    "-".to_owned()
                },
                prescriber: if line.prescriber.trim().is_empty() {
                    "-".to_owned()
                } else {
                    line.prescriber.trim().to_owned()
                },
            }
        })
        .collect()
}

pub fn file_name(doc: &VisitDoc) -> String {
    safe_file_name(
        &format!("rx-q{}-", doc.visit.queue_no),
        &day_label(doc.visit.opened_at),
    )
}

/// Lay the prescription out on A4 and return the PDF bytes.
pub fn pdf(doc: &VisitDoc) -> Vec<u8> {
    let rows = rows(doc);
    let mut pages = vec![Page::a4()];
    let context = format!("#{} - {}", doc.visit.queue_no, doc.date());
    let mut y =
        crate::print::layout::draw_masthead(&mut pages[0], &doc.brand, "PRESCRIPTION", &context);

    let allergy = doc.patient.allergies.trim();
    draw_meta_strip(
        &mut pages[0],
        y + 2.0,
        &[
            ("PATIENT", doc.patient.full_name.as_str()),
            ("QUEUE", format!("#{}", doc.visit.queue_no).as_str()),
            (
                "ALLERGY",
                if allergy.is_empty() {
                    "None recorded"
                } else {
                    allergy
                },
            ),
        ],
    );
    y += 12.0;

    // A safety line is a dark band, not a quiet caption: a prescriber must see
    // an allergy before signing, and ink survives a photocopier.
    if !allergy.is_empty() {
        let page = &mut pages[0];
        page.rect_filled(LEFT, y, WIDTH, 9.0, BAND);
        Style {
            size: 9.0,
            bold: true,
            color: ON_BAND,
        }
        .put(
            page,
            LEFT + 3.0,
            y + 6.0,
            Align::Left,
            &format!("ALLERGY: {allergy}"),
        );
        y += 12.0;
    }

    draw_stat_card(
        &mut pages[0],
        LEFT,
        y,
        90.0,
        26.0,
        "PATIENT",
        &doc.patient.full_name,
        &Style {
            size: 10.2,
            bold: true,
            color: INK,
        },
        Align::Left,
    );
    draw_stat_card(
        &mut pages[0],
        LEFT + 94.0,
        y,
        WIDTH - 94.0,
        26.0,
        "MEDICINES",
        &rows.len().to_string(),
        &Style {
            size: 11.0,
            bold: true,
            color: INK,
        },
        Align::Right,
    );
    y += 30.0;

    let header = [
        ("MEDICINE", Align::Left, TEXT_LEFT),
        ("DOSE / INSTRUCTIONS", Align::Left, 72.0),
        ("QTY", Align::Right, 146.0),
        ("PRESCRIBER", Align::Left, 152.0),
    ];
    y = draw_dark_table_header(&mut pages[0], y, &header);

    for (index, row) in rows.iter().enumerate() {
        if y > BODY_BOTTOM - 12.0 {
            let mut page = Page::a4();
            let next = draw_continuation(&mut page, &doc.brand, "Prescription");
            pages.push(page);
            y = draw_dark_table_header(pages.last_mut().expect("page"), next, &header);
        }
        let page = pages.last_mut().expect("page");
        draw_row(
            page,
            y + 4.9,
            index % 2 == 1,
            &[
                (&row.name[0], Align::Left, TEXT_LEFT),
                (&row.dose[0], Align::Left, 72.0),
                (row.quantity.as_str(), Align::Right, 146.0),
                (row.prescriber.as_str(), Align::Left, 152.0),
            ],
        );
        let extra = row.name.len().max(row.dose.len());
        let mut step = 6.6;
        for line_no in 1..extra {
            let name = row.name.get(line_no).map_or("", String::as_str);
            let dose = row.dose.get(line_no).map_or("", String::as_str);
            draw_row(
                page,
                y + step + 4.9,
                false,
                &[(name, Align::Left, TEXT_LEFT), (dose, Align::Left, 72.0)],
            );
            step += 4.2;
        }
        y += step;
    }

    if doc.reprint {
        Style {
            size: 7.6,
            bold: false,
            color: MUTED,
        }
        .put(
            pages.last_mut().expect("page"),
            TEXT_LEFT,
            (y + 6.0).min(BODY_BOTTOM),
            Align::Left,
            &format!("Reprinted {} - order as recorded on the visit", doc.date()),
        );
    }

    let total_pages = pages.len();
    for (index, page) in pages.iter_mut().enumerate() {
        draw_footer(page, &doc.brand, &doc.brand.footer, index + 1, total_pages);
    }

    let mut document = Document::new(pages.remove(0));
    for page in pages {
        document.push(page);
    }
    document.to_pdf()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{Line, Patient, Visit};
    use crate::print::layout::Brand;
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
            brand: Brand::new("Nakawa Clinic", "", "", "", ""),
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
            lines: vec![drug("Artemether 20mg", 3_500, 3_500, "Dr A.")],
            reprint: false,
        }
    }

    fn drug(name: &str, price: i64, paid: i64, prescriber: &str) -> Line {
        Line {
            id: format!("l-{name}"),
            visit_id: "v1".to_owned(),
            kind: "drug".to_owned(),
            name: name.to_owned(),
            price_minor: price,
            collect_before: false,
            dose: "1 tablet".to_owned(),
            instructions: "twice a day for 5 days".to_owned(),
            prescriber: prescriber.to_owned(),
            source: String::new(),
            waived_by: None,
            on_account: false,
            paid_minor: paid,
            delivered_at: None,
            service_id: None,
            quantity_prescribed: 10,
            quantity_given: 0,
        }
    }

    #[test]
    fn a_prescription_shows_the_medicine_and_the_allergy() {
        let text = content(&pdf(&doc()));
        assert!(text.contains("Nakawa Clinic"), "{text}");
        assert!(text.contains("PRESCRIPTION"), "{text}");
        assert!(text.contains("Anna N."), "{text}");
        assert!(text.contains("ALLERGY: penicillin"), "{text}");
        assert!(text.contains("Artemether 20mg"), "{text}");
        assert!(text.contains("1 tablet"), "{text}");
        assert!(text.contains("Dr A."), "{text}");
    }

    #[test]
    fn no_price_or_payment_state_reaches_the_paper() {
        let mut d = doc();
        d.lines.push(drug("Quinine", 9_999, 9_999, "Dr B."));
        d.lines[1].on_account = true;
        let text = content(&pdf(&d));
        for leaked in ["USh", "No charge", "To pay", "Paid", "Waived", "On account"] {
            assert!(
                !text.contains(leaked),
                "{leaked} leaked into a prescription"
            );
        }
    }

    #[test]
    fn an_absent_allergy_does_not_print_a_warning() {
        let mut d = doc();
        d.patient.allergies.clear();
        let text = content(&pdf(&d));
        assert!(!text.contains("ALLERGY: penicillin"), "{text}");
        assert!(text.contains("None recorded"), "{text}");
    }

    /// Write a real prescription for `pdftotext` / `pdftoppm`.
    #[test]
    #[ignore = "writes a sample PDF to /tmp/opencode"]
    fn dump_a4_sample() {
        std::fs::write("/tmp/opencode/clinic-a4-rx.pdf", pdf(&doc())).expect("sample Rx");
    }

    #[test]
    fn the_file_name_uses_the_queue_number_and_visit_date() {
        assert_eq!(file_name(&doc()), "rx-q5-13-12-2026.pdf");
    }
}
