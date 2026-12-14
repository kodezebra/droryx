# DrOryx Clinic

DrOryx Clinic runs on the clinic's own computer. No internet, no account, no cloud. One file holds everything.

The screen always tells you what to do next. There is nothing to learn before your first patient.

## The visit, step by step

1. **Arrive.** At reception, search the patient's name or phone. Found — tap their name. New — tap **New patient**, enter name, phone and age, then **Save & check in**.
2. **What brings you in?** Tap **See a doctor**, **Test only**, **Medicine only** or **Other service**. At some clinics the doctor costs nothing — then there is no payment question at all.
3. **Send to doctor.** Tap **Send to doctor** (or **Call next**). The doctor's screen shows **Next: Anna N. · #5 → Start visit**.
4. **With the doctor.** Three short questions: what's wrong, the vitals, and what you found and plan. Tap tests and medicines to add them, then tap **Finish visit**. The doctor never sees prices.
5. **The visit card.** A small card follows the patient — one line per item, each with its own price and its own payment:

   ```
   Consultation     No charge
   Malaria test     To pay · before     2,000
   Artemether       Paid ✓              3,500
   ```

   The patient can pay in any order. Nothing has to happen first.

6. **At the counter.** One counter — a cashier if you have one, otherwise reception. The list shows who needs serving. Tap **Serve** → **Take payment** → the line reads **Paid ✓** → then **Sample taken**, **Dispensed** or **Done**. Some services say *before* (pay first); most say *after* (service first). A patient is never refused care for money — **Treat now, pay later** is always there, with a reason.
7. **Done.** When every item is delivered, the row reads **Done** → **⟲ Next patient**.

## Who does what

| | Front desk | Clinician | Owner |
|---|---|---|---|
| Check in, find patients, send to doctor | yes | yes | yes |
| Take payment, give a receipt | yes | — | yes |
| See patients, write notes, order tests and medicines | — | yes | yes |
| Change prices, waive fees, add staff, change settings | — | — | yes |

If you have a cashier, they sign in as **Front desk**. If you don't, reception does.

The owner manages the price list in **Services**: price, our cost, whether to collect before the service, and whether it needs a prescription. A price of zero reads **No charge**. Changing a price never changes an old visit — each one keeps the price and cost it was given at the time.

## Mistakes

A removed line comes back with **Undo**. A wrong payment comes back with **Undo last payment**. The app never asks "Are you sure?" in the middle of a patient — the few important ones ask by name, like **Confirm waived fee**.

## Your data

Everything is in one file on the computer:

- Linux: `~/.local/share/clinic/clinic.db`
- Windows: `%APPDATA%\clinic\data\clinic.db`

Close the app and copy that file to back it up. Nothing is sent anywhere.

## Not here yet

PIN sign-in (for now pick your name in the bottom bar), insurance claims, beds and admissions, an appointment calendar, stock valuation, sync between computers.

## Keyboard (optional)

`F1`–`F9` switch stations (the hint on each rail icon is the key that works) · `Ctrl+P` or `Ctrl+K` opens the command palette · `Ctrl+T` light/dark · `Escape` closes the open card or form (vitals in the triage card are saved on the way out) · `Enter` saves the triage card. Everything also works with a mouse or touch.
