# Zedko Clinic — design

A local-first outpatient clinic app built like the till: **one flow, one counter, one file, no manual**.

## 1. Decisions (locked)

| Decision | Why |
|---|---|
| Prices are never shown on the doctor's screen | The doctor orders care; the counter handles money |
| Each item on the visit has its own payment | Split bills are small bills; no scary total at the end |
| Items can be served in **any order** | Walk-in tests, pharmacy-first, consultation-last — all fine |
| Consultation may cost nothing | `price_minor = 0` in the service catalog → **No charge**. Clinic-wide setting, no per-patient toggle in v1 |
| **Treat first** is the default; a service may be set to **pay first** | Care is never delayed; a clinic that wants pay-first gets it per service |
| Always allow **Treat now, pay later** with a reason | Money never withholds care |
| One counter: cashier if present, else reception | One shared payment screen (the till stays one); Lab and Pharmacy are separate screens/queues but take no money |
| Partial payments supported in data, not prominent in UI | Deposits and split tenders work; the obvious button is "pay this line" |
| Status is always a **word**, colour only reinforces | Readable in any lighting or contrast theme |

## 2. Critical features

- **Check in:** find or create a patient; choose why they came (doctor / test / medicine / other); issue a queue number.
- **Consult (optional):** complaint, vitals, findings and plan; quick-picks; tests and medicines added as lines; note is signed, corrections are addenda.
- **Visit card:** one line per item with a status word and a delivery state; follows the patient between counters.
- **One counter:** serve any unpaid item in any order; take cash, mobile money, on-account or owner-approved waiver.
- **Today:** visits, revenue, payment mix, queue throughput; doubles as the visit archive.
- **Patient chart:** past visits, allergies, problem list.
- **Admin:** service catalog with prices and *collect before/after*, staff with roles, settings, license.

## 3. Critical screens

### A — Queue and check-in

```
┌──────────────────────────────────────────────────────────────────────────────┐
│ QUEUE · Today       ⌕ Name / phone / #                       [+ New patient] │
│ WAITING (4)        WITH DOCTOR (1)        AT COUNTER (3)      DONE (6)       │
│ 01 Anna N. 34F     02 Peter O. · Rm 1     07 Grace M.  Rx     06 Mary K. ✓   │
│ 03 John D.  ...                            08 ...                            │
│ [ Check in ] [ Send to doctor ] [ Call next ]                                │
└──────────────────────────────────────────────────────────────────────────────┘

CHECK IN · Anna N. · #5
 What brings you in?
 [ See a doctor ]  [ Test only ]  [ Medicine only ]  [ Other service ]
 If consultation is free: no "pay now" question appears.
                                                        [ ✓ Check in ]
```

### B — Consult (doctor; no prices, no payment status)

```
┌───────────────────────────────────────────────────────────────┬──────────────────────────────┐
│ CONSULT · Rm 1  ⌕ Patient / #                [Chart|Today]   │ THIS VISIT                   │
│ Anna N. 34F · ⚠ ALLERGY: penicillin       [Review allergies]│ Consultation                 │
│ What's wrong?  [Fever][Headache][Cough][…] or type…          │ Malaria test                 │
│ Vitals  BP 120/80  HR 78  T 38.2          [+ Add vitals]     │ Artemether · 1 tab × 6        │
│ Found & plan  [Malaria ★][Typhoid][URI][…]                   │ [−][+][Edit][✕]              │
│ "Rest, fluids. Review in 2 days if fever persists."          │                              │
│ Tests & medicine  [ Search or scan… ]                        │ [ ✓ FINISH VISIT → ]          │
└───────────────────────────────────────────────────────────────┴──────────────────────────────┘
```

An allergy conflict is an inline line with **Change drug / Continue and record**, never a modal.

### C — Visit card (shared by every counter)

```
VISIT CARD · Anna N. · #5                            [Print] [Refresh]
  ☑ Consultation          No charge
  ☐ Malaria test          To pay · before     2,000
  ☐ Artemether 20mg       Paid ✓              3,500
  ☐ Dressing              Part paid       1,000 of 2,000
  ──────────────────────────────────────────────────────────────
  Selected: 2 items · Amount due 3,000
  [ ✓ TAKE PAYMENT ]       [ Select all to pay ]
```

Status words: **No charge · To pay · Part paid · Paid ✓ · On account · Waived**.
**No charge** = never billed. **Waived** = there was a price, the owner forgave it.

### D — Counter (one list, one action per row)

```
COUNTER · 4 to serve                            [At counter: Mary]
 #5 Anna N.   Consultation  No charge                [ Done ]
 #6 Peter O.  Malaria test  To pay · before  2,000    [ Take payment first ]
 #7 Grace M.  Artemether    Paid ✓                   [ Dispensed ]
 #8 John D.   Dressing      On account               [ Done ]
```

`before` locks the delivery button with an inline reason; `after` unlocks it immediately. **Treat now, pay later** is always available with a named reason.

### E — Take payment

```
TAKE PAYMENT · Anna N.
Items: Malaria test + Dressing                     AMOUNT DUE 3,000
[ Cash C ][ Mobile money ][ On account ][ Waived ]
Quick cash [2,000][5,000][Exact 3,000]            Change: 2,000
⚠ "Received 30,000 for 3,000 — correct?"      [Yes, correct] [Edit]
[ ✓ Take payment ]            [ Undo last payment ]
```

Receipt choice (*Print / SMS / None*) is remembered; no follow-up dialog.

### F — Done / next patient

```
✓ Anna N. · All items delivered · 2 paid, 1 no charge
Rx: [Print ●][Pharmacy QR][Email][None]   Receipt: [Print][SMS][None]
[ ⟲ Next patient ]
```

### G — Today and patient chart (secondary)

```
TODAY · Visits 12 · Revenue 84,000 · Paid 11 / Due 1 · [Today|7d|30d|All]
PATIENT · Anna N. 34F · ID 10042 · ⚠ Penicillin allergy
 12 Dec 26 · Malaria · 3 lines · Dr A.     [Open]
 03 Nov 26 · URI · 2 lines · Dr B.         [Open]
```

## 4. Critical data

| Table | Holds | Rules |
|---|---|---|
| `patients` | name, phone, age/DOB, allergies, notes | Never deleted; archived. Identity snapshotted onto each visit |
| `visits` | id, patient_id, opened_at/by, closed_at | Container only — **no `paid` flag** |
| `visit_lines` | id, visit_id, kind (`consultation|lab|drug|service`), name + price snapshots, `collect_before`, prescriber / external source, `delivered_at/by` | One row per item. `price_minor = 0` → **No charge**. A line with no consultation is legal |
| `encounter_notes` | visit_id, author_id, section, text, created_at | Append-only. A signed note is immutable; corrections are addenda |
| `vitals`, `orders`, `results` | measurements, lab/imaging/referral orders, results | Append-only, timestamped, signed by author |
| `payments` | id, visit_id, received_at/by, method | Append-only |
| `payment_lines` | payment_id, visit_line_id, amount_minor | Append-only. One payment clears several lines; one line takes several payments |
| `services` | name, price_minor, kind, collect_before, requires_prescription | Catalog. Price 0 = No charge |
| `staff` | name, role, PIN/password hash | PIN hash only; lockout; owner password + one-time recovery code |
| `settings` JSON | clinic name, currency, receipt choice | `#[serde(default)]`, atomic tmp+rename |

Invariants:

- Money is integer minor units; never floats. A line's status is **derived** from `sum(payment_lines.amount)` vs the price snapshot — never a hand-edited field.
- Appended rows are never edited; corrections are reversing entries or addenda. If finance postings are used, `sum(amount) = 0` per entry, enforced in one transaction.
- Price, name, dose and prescriber are snapshotted onto the line so catalog edits never change an old visit.
- SQLite with WAL, `foreign_keys=ON`, `synchronous=NORMAL`, one `application_id`; own migration band; forward-only migrations.

## 5. The rules that keep it simple

1. One decision per screen — the next step is always one big button.
2. Words before colour — *Waiting / With doctor / At counter / Done*.
3. Tap first, type second — chips, tiles and quick-cash buttons; the keyboard is the fallback.
4. Roles hide complexity — doctor sees no money; counter sees no clinical notes.
5. Inline guardrails, never modals; `Enter` commits, `Escape` closes, everywhere.
6. Reversible by default — Undo for a removed line or a mistaken payment; named confirm only for the rare irreversible act.
7. Nothing to memorise — search box always at the top, receipt choice remembered, shortcuts optional. Touch targets keep their floor in every density.

## 6. Deliberately absent in v1

Insurance claims, admissions/beds, appointment calendar, stock valuation, multi-computer sync, FHIR/HL7 import, patient portal. Keyboard shortcuts, payment methods beyond cash/mobile money/on-account, and part-payment entry follow the POS: present in the model, added deliberately when asked for.
