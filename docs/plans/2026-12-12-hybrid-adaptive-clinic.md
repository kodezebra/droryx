# Hybrid adaptive clinic — implementation record

**Goal:** one app that feels effortless at the desk and fast in consultation. A
station rail and global command bar wrap two modes: a live lobby board with a
slide-over triage drawer, and a focused two-pane patient chart.

**Status:** complete. All phases landed on `main` by local merge. Verification:
`cargo fmt --all -- --check`, `cargo clippy --offline --all-targets --locked -- -D warnings`,
`cargo test --locked` (14 tests) all green; static visual pass at 945px and 1920px
in the light theme.

## Decisions (locked with the user)

| Decision | Choice |
|---|---|
| Money | Integer minor units (`*_minor INTEGER`), formatted at the UI edge with `money`. No `REAL`. |
| Schema | Additive, forward-only migration 3; v1 ledgers stay authoritative; FHIR-named tables mirror them. |
| Navigation | Station icon rail + top command bar. The labelled tab strip is gone. |
| Branch base | Polish branch merged into `main` first; each phase then branched, verified and merged locally. |
| FTS5 | Deferred. Search uses existing `services` rows and a checked-in ICD-10 vocabulary. |
| Libs | Reuse only. No change to `zedko-shared` crates or the pinned rev. |

## Phases

0. **Branch prep** — merged `kodezebra/feat/clinic-ui-polish` into `main`; branched from clean `main`.
1. **Data spine** — migration 3 adds `encounters`, `observations`, `conditions`,
   `service_requests`, `medication_requests`, `invoices`, `invoice_items`. Sync
   columns on every table; no mutable paid flag. `db/fhir.rs` backfills from the
   v1 ledgers on startup and writes both sides in one transaction.
2. **Shell** — `ui-shell` station rail (role-scoped), top search/command bar
   (`Ctrl+K`), `ui-kit` palette installed once. Every station key is in the
   command registry with a test.
3. **Mode A** — lobby board columns Waiting / In care / Lab·Rx with wait words
   and "N of M" counts. Selecting a card opens a right-side quick drawer with
   inline vitals, guardrails, `Enter` save and `Escape` close-and-save.
4. **Mode B** — split chart. Left: past visits, labs and medicines behind
   `[All][Labs][Meds]`. Right: symptom chips, narrative, ICD-10 type-ahead,
   command-line order builder, `Save Draft` / `Sign & Send to Pharmacy`.
5. **Forms** — shared `unit_input`, `chip_toggle`, `progress_dots` helpers;
   three-step new-patient wizard (Identity → Contact → Visit).
6. **Verification** — gates above; no clipping at narrow or wide widths;
   backfill confirmed applied to the shipped database on first start.

## Deferred

FTS5 catalogs, LAN sync, FHIR import/export serialization, insurance,
admissions, appointment calendar, stock valuation, patient portal, libs changes.

## Note

`git push origin main` failed in this environment: `origin` reports "repository
not found". All merges are local and `main` is up to date; the push remains to
be done when the remote is reachable.
