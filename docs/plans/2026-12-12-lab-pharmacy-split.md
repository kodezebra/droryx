# Lab / Pharmacy split — plan (2026-12-12, branch `feat/lab-pharmacy-split`)

## Goal
Separate Lab and Pharmacy into simple, non-technical screens with their own
queues, relevant icons, one-man-shop *and* dedicated-staff support, and
stock-aware partial dispensing. No logins/PINs in this branch. Simple over
legacy-hospital complexity: one obvious button per row, words before codes.

## Locked decisions
- One shared money ledger; **payment only at Counter**. Lab/Pharmacy show
  payment as a word (`Paid ✓`, `To pay`, …) and, where `collect_before`
  applies, "Pay at counter first". No amounts on Lab/Pharmacy screens.
- Doctor remains the only prescriber. Lab result entry and Pharmacy give
  never create/edit a prescription. Doctor screens never render prices.
- Signing no longer forces the encounter to Pharmacy; filing a lab result no
  longer forces it back to Doctor. Queues derive from unfinished lines
  (`visit_lines` / `service_requests` / `medication_requests`), not from the
  single encounter status. The explicit "Order lab & hold" draft flow (and its
  payload format) is unchanged.
- Pharmacy step = one inline "Give medicine" action: dose/frequency/allergy
  shown, quantity-to-give typed, part-giving stays open as "Part given · N
  left". No cancel-remainder, no per-discharge charging, no batch/lot picking.
- Staff are "hats" via the existing *Working as:* switcher, recorded by name.
  Owner hat can do everything (one-man shop); Lab/Pharmacy hats land on their
  own station. Clinician gains the Pharmacy station (it has no prices).
- Stock-lite (Phase 3): one on-hand count + one expiry date per drug service,
  silent decrement on give, expired stock blocks giving, low/expired shown as
  words. `NULL` stock = not tracked yet (seeded drugs keep working).

## Icons (Lucide via `Icon::named`, fallback in `modules/mod.rs`)
| Screen | Icon | Fallback |
|---|---|---|
| Doctor (Consult) | `stethoscope` | `FileText` |
| Lab | `microscope` | `Boxes` |
| Pharmacy | `pill` | `Package` |
| Lobby/Queue | `users` | `User` |
| Counter | `banknote` | — (`Icon::MONEY`) |
| Today | `calendar` | `LayoutDashboard` |
| Chart | `clipboard` | `Receipt` |
| Services | `package` | `Boxes` |
Consult reference tabs: All=`layout-dashboard`, Labs=`microscope`, Meds=`pill`.
`Icon::named` exists at pinned rev `c5697ea…`; no ui-kit change needed (the
checkout is not in this repo — never edit it).

## Roles / stations / modules
| Hat (staff name) | Role | Stations | Landing |
|---|---|---|---|
| Mary | Front | Lobby, Triage, Lab, Pharmacy, Counter, Today, Chart | Lobby |
| Dr A | Clinician | Lobby, Doctor, Lab, **Pharmacy**, Chart | Doctor |
| Lab | Lab | Lobby, Lab, Chart | Lab |
| Pharmacy | Pharmacy | Lobby, Pharmacy, Chart | Pharmacy |
| Owner | Owner | all nine | Lobby |

New `ModuleId::Lab` / `ModuleId::Pharmacy`; `Station::module()` maps
Lab→Lab, Pharmacy→Pharmacy, Counter→Counter (was: all three → Counter).

## Migration 5 (`lab_pharmacy_stock`)
- `services.stock_on_hand INTEGER` (nullable = untracked), `services.expiry_date TEXT` (ISO `YYYY-MM-DD`, nullable).
- `visit_lines.service_id TEXT`, `quantity_prescribed INTEGER NOT NULL DEFAULT 0`, `quantity_given INTEGER NOT NULL DEFAULT 0`.
- `dispenses` table (id, line_id, service_id, quantity, given_by, given_at, sync cols).
- Backfill best-effort: `service_id`/`quantity_prescribed` from linked
  `service_requests.catalog_code` / `medication_requests` by encounter+name.
- Seed staff hats `Lab` / `Pharmacy`.

## Phases (each shippable; compile+test between)
1. **Split + hats + icons**: `modules/lab.rs`, `modules/pharmacy.rs` (no payment
   panel), slim `modules/counter.rs` to payment only, new ModuleIds/Roles,
   icons, landing stations, DESIGN.md note.
2. **Queues + decoupling**: derived open work, remove forced status moves in
   `sign_consult`/`save_lab_result`, snapshot dose/instructions/quantity onto
   lines (fix `add_line` dropping dose; wire `medication_requests.line_id`),
   Give medicine with part-given, doctor Tests/Medicines grouping, queue board
   derived groups, update affected tests.
3. **Stock-lite**: migration 5 (above), decrement on give, expired blocks,
   low/expired words, Services form fields.

## Known discrepancies in current code (fixed by this branch)
- Single encounter `status` drives every queue; Lab+Pharmacy+Counter shared
  one module/screen and payment panel.
- `db::add_line` drops dose/instructions/quantity from the order draft.
- `fhir::add_medication_request` never writes `medication_requests.line_id`
  (migration 3 column exists; backfill only).
- `docs/DESIGN.md:15` "no lab/pharmacy tills in v1" — updated: screens split,
  the till stays one.

## Risks / gates
- Phase 1 must compile and pass tests alone before Phase 2 status changes.
- Tests asserting status `pharmacy` after sign / `doctor` after last lab /
  payment at Lab station must be updated to the decoupled behaviour.
- egui app: no screenshot verification; report as unverified.
- Local branch only; merge to `main` locally later, push `main` only.
  Commit messages carry the human author only — no AI trailers.
