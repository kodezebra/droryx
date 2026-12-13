//! The filed lab result: the observations already in the chart, on paper.
//!
//! Like the prescription, this is a clinical document. It has no order price,
//! no payment status and no price column. The flag reads as a word — the same
//! vocabulary the Lab screen and the patient chart use.

use printing::{Align, Document, Page};

use crate::db::day_label;
use crate::db::fhir::Observation;
use crate::print::VisitDoc;
use crate::print::layout::{
    BODY_BOTTOM, INK, LEFT, MUTED, Style, TEXT_LEFT, TEXT_RIGHT, WIDTH, draw_continuation,
    draw_dark_table_header, draw_footer, draw_meta_strip, draw_row, draw_stat_card, safe_file_name,
};

/// The flag as a word, matching the chart's `result_flag_word`. Kept here so
/// a printed page never depends on a UI module for its clinical vocabulary.
pub fn flag_word(flag: &str) -> &'static str {
    match flag {
        "CRIT" => "Critical",
        "H" => "High",
        "L" => "Low",
        "A" => "Abnormal",
        _ => "Normal",
    }
}

fn value(observation: &Observation) -> String {
    let mut text = observation.value_text.trim().to_owned();
    if !observation.unit.trim().is_empty() {
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(observation.unit.trim());
    }
    if text.is_empty() {
        "-".to_owned()
    } else {
        text
    }
}

pub fn file_name(doc: &VisitDoc) -> String {
    safe_file_name(
        &format!("result-q{}-", doc.visit.queue_no),
        &day_label(doc.visit.opened_at),
    )
}

/// Lay the filed results out on A4 and return the PDF bytes.
pub fn pdf(doc: &VisitDoc, observations: &[Observation]) -> Vec<u8> {
    let body = Style {
        size: 8.6,
        bold: false,
        color: INK,
    };
    let filed = observations
        .first()
        .map_or_else(|| "-".to_owned(), |o| day_label(o.recorded_at));

    let mut pages = vec![Page::a4()];
    let context = format!("#{} - {}", doc.visit.queue_no, doc.date());
    let mut y =
        crate::print::layout::draw_masthead(&mut pages[0], &doc.brand, "LAB RESULT", &context);

    draw_meta_strip(
        &mut pages[0],
        y + 2.0,
        &[
            ("PATIENT", doc.patient.full_name.as_str()),
            ("QUEUE", format!("#{}", doc.visit.queue_no).as_str()),
            ("FILED", filed.as_str()),
        ],
    );
    y += 12.0;

    draw_stat_card(
        &mut pages[0],
        LEFT,
        y,
        92.0,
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
        LEFT + 96.0,
        y,
        WIDTH - 96.0,
        26.0,
        "RESULT COUNT",
        &observations.len().to_string(),
        &Style {
            size: 11.0,
            bold: true,
            color: INK,
        },
        Align::Right,
    );
    y += 30.0;

    let header = [
        ("TEST", Align::Left, TEXT_LEFT),
        ("RESULT", Align::Left, 82.0),
        ("FLAG", Align::Left, 145.0),
        ("FILED", Align::Right, TEXT_RIGHT),
    ];
    y = draw_dark_table_header(&mut pages[0], y, &header);

    for (index, observation) in observations.iter().enumerate() {
        if y > BODY_BOTTOM - 10.0 {
            let mut page = Page::a4();
            let next = draw_continuation(&mut page, &doc.brand, "Lab result");
            pages.push(page);
            y = draw_dark_table_header(pages.last_mut().expect("page"), next, &header);
        }
        let name_lines = body.wrap(&observation.display_name, 54.0);
        draw_row(
            pages.last_mut().expect("page"),
            y + 4.9,
            index % 2 == 1,
            &[
                (&name_lines[0], Align::Left, TEXT_LEFT),
                (value(observation).as_str(), Align::Left, 82.0),
                (flag_word(&observation.abnormal_flag), Align::Left, 145.0),
                (
                    day_label(observation.recorded_at).as_str(),
                    Align::Right,
                    TEXT_RIGHT,
                ),
            ],
        );
        y += 6.6;
        if let Some(second) = name_lines.get(1) {
            draw_row(
                pages.last_mut().expect("page"),
                y + 4.2 + 4.9,
                false,
                &[(second, Align::Left, TEXT_LEFT)],
            );
            y += 4.2;
        }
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
            &format!("Reprinted {} - result as filed", doc.date()),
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
            // A result slip is built from observations; a line list is kept
            // here only to prove that no line price can reach the PDF.
            lines: vec![Line {
                id: "l1".to_owned(),
                visit_id: "v1".to_owned(),
                kind: "lab".to_owned(),
                name: "Malaria test".to_owned(),
                price_minor: 2_000,
                collect_before: false,
                dose: String::new(),
                instructions: String::new(),
                prescriber: String::new(),
                source: String::new(),
                waived_by: None,
                on_account: false,
                paid_minor: 0,
                delivered_at: None,
                service_id: None,
                quantity_prescribed: 0,
                quantity_given: 0,
            }],
            reprint: false,
        }
    }

    fn observation(name: &str, value: &str, unit: &str, flag: &str) -> Observation {
        Observation {
            id: "o1".to_owned(),
            code: "LOINC-1".to_owned(),
            display_name: name.to_owned(),
            category: "laboratory".to_owned(),
            value_numeric: None,
            value_text: value.to_owned(),
            unit: unit.to_owned(),
            abnormal_flag: flag.to_owned(),
            recorded_at: 1_765_585_200,
        }
    }

    #[test]
    fn a_result_slip_shows_the_observation_and_a_word_flag() {
        let text = content(&pdf(
            &doc(),
            &[observation("Malaria parasite", "Positive", "", "A")],
        ));
        assert!(text.contains("Nakawa Clinic"), "{text}");
        assert!(text.contains("LAB RESULT"), "{text}");
        assert!(text.contains("Anna N."), "{text}");
        assert!(text.contains("Malaria parasite"), "{text}");
        assert!(text.contains("Positive"), "{text}");
        assert!(text.contains("Abnormal"), "{text}");
    }

    #[test]
    fn no_price_or_payment_state_reaches_the_paper() {
        let text = content(&pdf(
            &doc(),
            &[observation("Malaria parasite", "Positive", "", "CRIT")],
        ));
        for leaked in ["USh", "To pay", "Paid", "Balance"] {
            assert!(!text.contains(leaked), "{leaked} leaked into a result slip");
        }
        assert!(text.contains("Critical"), "{text}");
    }

    /// Write a real result slip for `pdftotext` / `pdftoppm`.
    #[test]
    #[ignore = "writes a sample PDF to /tmp/opencode"]
    fn dump_a4_sample() {
        std::fs::write(
            "/tmp/opencode/clinic-a4-result.pdf",
            pdf(
                &doc(),
                &[observation("Malaria parasite", "Positive", "", "A")],
            ),
        )
        .expect("sample result");
    }

    #[test]
    fn the_file_name_uses_the_queue_number_and_visit_date() {
        assert_eq!(file_name(&doc()), "result-q5-13-12-2026.pdf");
    }
}
