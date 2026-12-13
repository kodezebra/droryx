//! A4 printing for the clinic's paper trail.
//!
//! The document builders take plain records (patient, visit, lines, results)
//! and produce PDF bytes. No builder takes a UI or a `State`: a page cannot
//! quote a figure the operator did not see on screen, and its content is
//! testable without a window or a printer.
//!
//! `printing` from zedko-shared supplies the page and the writer. Everything
//! here is Clinic content, page furniture and the OS handoff — the same split
//! the till uses, without importing product code from another app.

use std::io;
use std::path::PathBuf;

use money::Currency;

use crate::db::{self, Line, Patient, Visit};
use crate::state::State;

pub mod dispatch;
pub mod layout;
pub mod receipt;
pub mod result;
pub mod rx;

/// The records one printed document is built from. Owned on purpose: a button
/// click borrows `State` only long enough to gather them, then releases it so
/// the caller can write the notice.
#[derive(Clone, Debug)]
pub struct VisitDoc {
    pub brand: layout::Brand,
    pub currency: Currency,
    pub patient: Patient,
    pub visit: Visit,
    pub lines: Vec<Line>,
    /// True when the page is printed from an archive rather than handed to the
    /// patient at the counter. The footer says so rather than implying the
    /// figures are as they were on the visit date.
    pub reprint: bool,
}

impl VisitDoc {
    /// The date the visit was opened, in the words the app already uses.
    pub fn date(&self) -> String {
        db::day_label(self.visit.opened_at)
    }

    pub fn amount(&self, minor: i64) -> String {
        money::Money::new(minor, self.currency).format()
    }
}

fn missing(what: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        format!("{what} - open a patient first"),
    )
}

/// Gather the records for the pinned visit.
pub fn visit_doc(state: &State) -> io::Result<VisitDoc> {
    let visit_id = state
        .pinned_visit
        .as_deref()
        .ok_or_else(|| missing("No patient open"))?;
    gather(state, visit_id)
}

/// Gather the records for a named visit, used when printing from a queue row.
pub fn gather(state: &State, visit_id: &str) -> io::Result<VisitDoc> {
    let conn = state.store.conn();
    let visit = db::visit_by_id(conn, visit_id)
        .map_err(io::Error::other)?
        .ok_or_else(|| missing("Visit not found"))?;
    let patient = db::patient_by_id(conn, &visit.patient_id)
        .map_err(io::Error::other)?
        .ok_or_else(|| missing("Patient not found"))?;
    let lines = db::lines(conn, visit_id).map_err(io::Error::other)?;
    Ok(VisitDoc {
        brand: layout::Brand::from_settings(&state.settings),
        currency: state.currency,
        patient,
        visit,
        lines,
        reprint: false,
    })
}

/// Write PDF bytes to the temporary directory under a name the clinic gave
/// the document, so a handoff never has to carry raw bytes across a dialog.
pub fn write_pdf(name: &str, pdf: &[u8]) -> io::Result<PathBuf> {
    let path = std::env::temp_dir().join(name);
    std::fs::write(&path, pdf)?;
    Ok(path)
}

/// Write bytes, then hand them to the computer. Every Print A4 action ends
/// here, so they all report a printer or a viewer in the same words.
pub fn send_pdf(name: &str, pdf: &[u8]) -> io::Result<dispatch::Route> {
    dispatch::print_pdf(&write_pdf(name, pdf)?)
}

/// Print the visit receipt. All lines are shown with their own price snapshot
/// and their own derived status word — never a hand-edited payment flag.
pub fn send_receipt(state: &State) -> io::Result<dispatch::Route> {
    let doc = visit_doc(state)?;
    if doc.lines.is_empty() {
        return Err(missing("Nothing to print on this visit"));
    }
    let name = receipt::file_name(&doc);
    let pdf = receipt::pdf(&doc);
    send_pdf(&name, &pdf)
}

/// Print the combined prescription for this visit: every drug line, with its
/// dose, instructions, quantity and prescriber. No prices, ever.
pub fn send_rx(state: &State) -> io::Result<dispatch::Route> {
    let doc = visit_doc(state)?;
    if !doc.lines.iter().any(|line| line.kind == "drug") {
        return Err(missing("No medicine on this visit"));
    }
    let name = rx::file_name(&doc);
    let pdf = rx::pdf(&doc);
    send_pdf(&name, &pdf)
}

/// Print one filed lab result from a completed request. The slip carries the
/// observations stored on the encounter, never a price or a payment word.
pub fn send_result(state: &State, visit_id: &str) -> io::Result<dispatch::Route> {
    let mut doc = gather(state, visit_id)?;
    doc.reprint = true;
    let conn = state.store.conn();
    let encounter = db::fhir::encounter_by_visit(conn, visit_id)
        .map_err(io::Error::other)?
        .ok_or_else(|| missing("No lab record for this visit"))?;
    let observations =
        db::fhir::observations(conn, &encounter.id, "laboratory").map_err(io::Error::other)?;
    if observations.is_empty() {
        return Err(missing("No filed result for this visit"));
    }
    let name = result::file_name(&doc);
    let pdf = result::pdf(&doc, &observations);
    send_pdf(&name, &pdf)
}
