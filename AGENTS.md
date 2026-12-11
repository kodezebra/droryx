# zedko-clinic

Rules and the libs rev procedure live in `zedko-shared/AGENTS.md` — read it first.
Product-only rules below.

## Git

Work locally. Every branch stays on this machine; only `main` is pushed.

- Branch locally, verify, merge locally into `main`, then `git push origin main`.
- Never push a feature/fix/chore/docs/release branch. No PRs from one.
- `main` moves by merge, never by a direct commit.
- Commit messages carry the human author only. No AI co-author or generated-by trailers.

## Product

- Own migrations in `apps/desktop/migrations/` (or inline in `db/schema.rs` while v1 is small), own `application_id`, own version in `apps/desktop/Cargo.toml`.
- Tag prefix `clinic-v`. Tags come only from `main`, after green CI.
- `Cargo.lock` is committed; CI builds `--locked`.
- Pin all shared crates to one `zedko-shared` rev. Never use `branch =` or `tag =`.

## Domain

- Money is integer minor units; format only at the UI edge with `money`.
- Visits, visit lines, notes, vitals, orders, results, payments and payment lines are append-only. Corrections are reversing rows or addenda.
- A line's status is derived from `sum(payment_lines.amount)` against its price snapshot. There is no `paid` flag on a visit.
- `price_minor = 0` means No charge. Keep it distinct from a waived price.
- Names, prices, doses and prescribers are snapshotted onto the line; catalog edits never change an old visit.
- Sync metadata columns exist now, but no sync code ships in v1. Local SQLite is the only source of truth.
- Doctor screens never render prices or payment status.

## UI

- `ui-kit` is tokens; `ui-shell` regions own the rail, sidebar, workspace and status. The right patient rail and tab strip are product code.
- One primary action per view. Status is a word first, colour second. Modal depth one. `Enter` commits, `Escape` closes.
- Touch floor 44px on actions; compact rows only in lists.
- Do not add global keys without a registry entry and a test.
