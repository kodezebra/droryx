# Clinic UI and core flow — implementation plan

**Goal:** a local-first outpatient clinic desktop app for two non-tech personas (front desk, clinician). The visit is one flow: check in → optional consult → per-item visit card → one counter collects in any order → done.

**Stack:** Rust 2024, egui via `ui-shell`/`ui-kit`, SQLite via `storage`, integer money via `money`, JSON settings via `config`, `app-boot` startup. One workspace, app in `apps/desktop`, own `application_id`, own migration band, tag prefix `clinic-v`.

**Explicitly deferred:** LAN sync (local first now; hub/peer, Lamport+origin and cloud tier later), insurance, admissions, calendar, stock valuation, patient portal.

**Status:** Phase 0–3 scaffolded and running. The app opens on Queue with the tabbed shell and fixed patient rail; check-in, optional consult, per-item visit card, one counter, payment, undo, on-account, waiver, Today, Chart and Services are implemented. Roles switch from the status bar; PIN sign-in is still to come. Verification gate: `cargo fmt --all -- --check`, `cargo clippy --offline --all-targets -- -D warnings`, `cargo test --offline` (4 tests) all green, and the window opens offline.

**Usability contract:** one primary action per view; status as words; allergy conflict and unpaid-item-at-handover are the only two interruptions; first-use inline hints that fade after use; fixed right patient rail; frozen keys `F1`–`F4`, `Ctrl+P`, `Ctrl+F`, `Ctrl+Enter`, `Ctrl+L`, `Ctrl+T`; 44px touch floor on actions. Targets: consult ≤3 screens / ≤10 clicks, payment 1 screen / ≤5 clicks, zero modals in the normal path.

---

## Phase 0 — scaffold (this plan is the record)

Create `clinic/Cargo.toml` (virtual workspace), `clinic/apps/desktop/Cargo.toml` pinned to the same `zedko-shared` rev as POS, `.gitignore`, `AGENTS.md`, `apps/desktop/migrations/`. Verify `cargo check --offline`.

Gate: `cargo check --offline` green; no new third-party dependency unless deliberately fetched and recorded.

## Phase 1 — data spine

Own schema, forward-only migrations: `patients`, `visits`, `visit_lines`, `encounter_notes`, `vitals`, `orders`, `results`, `payments`, `payment_lines`, `services`, `staff`, plus sync metadata columns (`id`, `origin`, `lamport`, `deleted_at`) from day one so sync needs no rewrite later.

Invariants: money in integer minor units; all clinical and payment rows append-only; a line's status is derived from `sum(payment_lines.amount)` vs its price snapshot; `price_minor = 0` → **No charge**; name/price/dose/prescriber snapshotted onto the line; no global `paid` flag on a visit.

Gate: migration tests pass; a visit with one free consultation and two payable items reports the right derived statuses.

## Phase 2 — sign-in and shell

Pick-a-person + PIN (staff table, hashed credentials, lockout), three roles: Front desk / Clinician / Owner. Tabbed chrome: left module rail, tab strip, workspace, **fixed right patient rail**, status bar. Tabs filtered by role. Right rail zones: identity (name, #, allergy word), work (items with status), action (one primary button). Patient pinned explicitly; never auto-switched.

Gate: two roles see different tabs; rail shows the same patient across tab switches; `Enter` commits, `Escape` closes, no modal stack.

## Phase 3 — the core flow (primary)

1. **Queue / check-in** — find or create patient; "What brings you in?" (See a doctor / Test only / Medicine only / Other); queue numbers; status words Waiting → With doctor → At counter → Done; `Call next`.
2. **Consult** — complaint chips, vitals, findings/plan quick-picks, item tiles; no prices anywhere; allergy conflict inline with named choices; **Finish visit**.
3. **Visit card** — one line per item, status words No charge / To pay / Part paid / Paid ✓ / On account / Waived; any order; cap ~6 items with "View all".
4. **Counter** — one "to serve" list per item; `Serve next`; **Take payment** (cash / mobile money / on account / owner waiver), quick cash, live change, inline large-tender guardrail, **Undo last payment** as a reversing row; per-service `collect_before` locks delivery with an inline reason; **Treat now, pay later** with a reason.
5. **Done** — unpaid item at handover interrupts with two named choices; Rx print/QR; **Next patient**.

Gate: a full walk-in (test only), a full consult (free consultation + lab + drug), a part payment, and an undo all work end-to-end on one PC.

## Phase 4 — secondary screens

**Today** (visits, revenue, payment mix, date ranges; doubles as visit archive), **Patient chart** (timeline, allergies, problem list), **Services** catalog (price, `collect_before`, `requires_prescription`), **Staff**, **Settings**. First-use inline hints; print/receipt preference remembered. Owner-only dense controls here.

Gate: report totals match the underlying rows; price edits do not change old visits.

## Phase 5 — verification

`cargo fmt --all -- --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked`. Manual pass at 1280×800 and at 100+/day-shaped queue: check-in → consult → counter → done, plus the two interruptions and one undo. First-use timing: a new front-desk user completes a patient unaided in under five minutes.

## Sync (later, not in scope)

Each PC owns its database and works offline. One LAN hub (front desk PC) is the sequencer; doctor PC is a peer with one cursor per authority. Lamport + origin ordering, append-only insert-or-ignore by UUIDv7 id, versioned `/v1/push`, `/v1/pull`, `/v1/snapshot`. Status bar words: "Synced 2s ago" / "Offline · 3 changes waiting" / "Hub off · working locally". Cloud is a later second sequencer. No conflict-resolution UI, CRDTs, accounts, or realtime push.
