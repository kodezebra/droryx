# Clinical Desk — design system

**Status:** v0.1, adopted for Zedko Clinic on 2026-12-11.
**Scope:** clinician and front-desk desktop tools: flow boards, visit workspaces, counters, charts and small-hospital desks. Not a patient portal, not a marketing site.
**Owner:** the product. `ui-kit` owns tokens and theme mechanics; `ui-shell` owns the frame. This document owns the *values and patterns* the clinic chooses.

The design system was generated with the `ui-ux-pro-max` skill and then corrected against clinical software research. The skill returned a landing-page pattern ("Minimal Single Column" / "Comparison Table + CTA"); that pattern was deliberately discarded. What survived is the **Accessible & Ethical** style, the healthcare colour families, and the **Medical Clean** type pairing. Clinical-safety patterns come from the research in §13.

This is a design system, not a regulatory claim. Clinical safety review still owns IEC 62366-1 / human-factors evidence.

---

## 1. Research basis: what the top apps get wrong

| App / source | Shortfall | Rule adopted here |
|---|---|---|
| Epic MyChart | Dense results, notification overload, configuration differs by organisation, results released before explanation, easy messaging floods clinicians | One consistent build; no patient portal in v1; every result and status carries a word; no notification stack |
| Cerner / Oracle Health | UI inconsistent between modules | One token set, one navigation mechanism, one row anatomy everywhere |
| eClinicalWorks | "Too clicky"; simple tasks take many clicks; clunky navigation | One primary action per view, one action per list row, ≤5 clicks to take payment |
| OpenEMR | 20-section patient dashboard mixing clinical and billing data; tab explosion; UI work starved by API-first strategy | Narrow Today and Chart; role-scoped views; visual system owned by the product |
| Bahmni 2025 redesign | Hard navigation, painful tab switching, disconnect between dashboard and consultation | Persistent visit workspace beside the work surface, not another tab |
| MyChart billing | Low transparency, complex billing UI, poor mobile experience | Per-item prices only at the counter, one large amount-due figure, word states such as *No charge* |
| AHRQ / Lily / Cahill et al. | Alert fatigue; colour-only and hidden states contribute to errors | Tiered alerts, words before colour, no blinking, never hide critical information behind a role filter |
| Windle et al. 2021 | Installed EHRs scored SUS 47–48; a user-centred prototype scored 77.8 | Push relevant data forward, link actions to problems, keep patient context permanently visible |

## 2. Principles

1. **Words before colour.** Every state is a word; colour only reinforces. No colour-only badges, flags or charts.
2. **One primary action per view.** Everything else is secondary or quiet.
3. **Patient context is permanent.** The banner is on every screen that acts on a patient, carries two identifiers, and never truncates.
4. **Roles hide complexity, never safety.** A clinician sees no money; the counter sees no clinical notes; everyone sees the allergy.
5. **Alert tiers, not alert storms.** Info = inline; warning = visible but non-blocking; critical = interrupts and asks for a reason.
6. **No silent states.** Empty, unavailable, not recorded and "none known" are four different sentences.
7. **Reversible by default.** Undo for mistakes; named verbs for irreversible actions ("Waive", not "OK").
8. **Recognition over recall.** Chips, tiles and quick-cash buttons; the keyboard is an accelerator, never the only route.

## 3. Style

**Accessible & Ethical** for all screens, with a **Data-Dense Dashboard** treatment for work surfaces (queue, counter, Today). WCAG AA minimum, AAA where text is involved. Calm surfaces, no gradients, no decorative motion, no emoji icons. Use one SVG icon set at a 24×24 viewBox with a consistent stroke; fixed icon sizes per role (16px tabs, 20px rows, 24px headers).

Avoid: neon colours, motion-heavy interfaces, AI purple/pink gradients, ornate decoration, shadows used as decoration rather than depth.

## 4. Colour

Chrome stays neutral so a status colour never reads as a brand colour. The brand accent is for navigation and primary actions only; semantic colours are for clinical and payment status only. **Never use the brand accent for success.** Contrast figures below were verified with `Rgb::contrast_ratio` arithmetic against every surface.

### Light (default — a clinic desk sits under ordinary room lighting)

| Role | Hex | Contrast on `surface` |
|---|---|---|
| `bg` / `surface` / `surface_alt` | `#F3F5F7` / `#FFFFFF` / `#EBEDF0` | — |
| `text` / `text_muted` | `#111827` / `#4B5563` | 17.74 / 7.56 |
| `border` / `border_strong` | `#D9DEE6` / `#667085` | 1.35 / 4.97 |
| `accent` / `accent_text` | `#312E81` / `#FFFFFF` | 11.42 (ink on fill) |
| `accent_soft` | `#DEDEEB` | 1.33 (selection wash; `surface.mix(accent, 0.16)`) |
| `success` | `#065F46` | 7.68 |
| `warning` | `#B03D2C` | 5.92 |
| `danger` | `#B91C1C` | 6.47 |
| `info` | `#075985` | 7.44 |

Nordic Mist: a cool-neutral canvas and white cards keep the day desk bright and low-glare; deep indigo (`#312E81`) is the one brand accent. Coral-ink is the warning role (pending, overdue, follow-up due): pure coral `#E15A46` is only 3.65:1 as text, so the ink-deepened step `#B03D2C` carries every text/fill use. `success` emerald is a full hue away from indigo and is badge text only, never a fill.

All semantic colours clear 4.5:1 on `bg`, `surface` and `surface_alt`. `border` is a hairline; `border_strong` is for inputs and focusable controls.

### Dark

`bg` `#121722`, `surface` `#1C2334`, `surface_alt` `#262F45`, `text` `#EEF0F6`, `text_muted` `#A8B0C4` (7.22 on `surface`), `border` `#2E3852`, `border_strong` `#8B94AD`, `accent` `#A5B4FC`, `accent_soft` `#353D58`, `success` `#34D399`, `warning` `#FBBF24`, `danger` `#F87171`, `info` `#7DD3FC`.

**`accent_text` is `#121722` in dark, not white.** White on `#A5B4FC` is ~2:1; dark ink is 8.99:1. Derive the ink by contrast, never store white by hand.

### Contrast

`bg` `#000000`, `surface` `#0A0A0A`, `surface_alt` `#1A1A1A`, `text` `#FFFFFF`, `text_muted` `#D9D9D9`, `accent` `#FFD400` with black ink, `border_strong` `#B3B3B3`, `success` `#66E0A3`, `warning` `#FFB000`, `danger` `#FF6B6B`.

### Status tints

Badge background / ink pairs (tint = `surface` mixed 14% toward the ink, as `badge()` computes it): success `#DCE9E5`/`#065F46` (6.16), warning `#F4E4E1`/`#B03D2C` (~4.9), danger `#F5DEDF`/`#B91C1C` (5.08), info `#F0F9FF`/`#075985` (7.09). The word remains; the tint only reinforces.

## 5. Typography

The shipped pairing is **Plus Jakarta Sans** (static Regular/Medium/SemiBold instances bundled in `apps/desktop/fonts/`, OFL) for all text, with **JetBrains Mono** for numeric columns — money, queue numbers, lab values, doses and ICD-10 codes always tabular and slash-zeroed via the mono family. Jakarta leads the proportional/medium/semibold families product-side (`theme::install_fonts`, re-applied after every palette install); ui-kit's Inter remains the fallback behind it for glyphs Jakarta lacks. Clinical floor: no weight below 400; nothing below 13px; egui's shaper applies no ligatures, so `>=` in a note can never merge into one glyph.

| Step | Size | Weight | Use |
|---|---|---|---|
| caption | 13px | 400 | metadata, coverage notes |
| status | 13.5px | 600 | chrome, badges |
| body | 16px | 400 | fields, notes, row text |
| button | 16px | 600 | actions |
| heading | 22px | 600 | section titles |
| kpi / total | 30 / 34px | 700 | figures, amount due |

Line-height 1.5; body text max ~70 characters; nothing below 13px. Never truncate a name, dose, drug strength or identifier. The product renders at a desktop zoom defaulting to 0.95 (`DESKTOP_ZOOM` in `theme.rs`), adjustable from the Word-style status-bar slider at the extreme right end (drag, snapping to 5% steps on release, 80–115%, persisted in settings; Ctrl++/Ctrl+- step, Ctrl+0 or clicking the percentage resets): nominal sizes above are unchanged, perceived size drops slightly, which buys table density without breaching any floor in points. Wrapped chip/button rows size from measured label widths, so a chip that does not fit drops whole to the next line — never squeezed vertical. The right-hand panels (patient rail, quick drawer) scroll internally; long visit lines never clip.

## 6. Space, radius, density

Reuse the existing tokens: spacing `2 / 4 / 8 / 12 / 16 / 24`, radii `8 / 12 / 16 / pill`. The 8px step is the layout grid; 4px appears only inside controls. Card padding 16px, gap between cards 16px, section breaks 24px. The workspace inset (24h/16v) is owned by `ui-shell` exactly once — a product must not add a second inset around the module. Pinned panels (rail, drawer, top bar) inset 16px horizontally. No magic spacing literals: every `add_space` uses a `SPACING` step.

| Density | Height | Where |
|---|---|---|
| Compact | 32px | list rows only |
| Comfortable | 40px | standard rows and fields |
| Desktop action | 40px buttons / 38px chips and inline row actions | every action; the desk is mouse-first, so the old 44px touch floor is retired in favour of density (see Typography zoom) |

Density is a per-screen decision, never a per-widget one.

**Overflow ownership.** Every container is exactly one of: fixed chrome (top bar, rail, status bar — content shrinks by priority, never scrolls or clips: hide secondary labels, shrink search to its floor, ellipsize chrome text with a tooltip), a scroll viewport (workspace, patient rail, quick drawer, command palette — content grows and scrolls inside, with the workspace salted per module so station switches land at the top), or growing content inside a scroll viewport (cards, tables). The status bar insets 16px at *both* edges. No text container insets less than 12px horizontally / 8px vertically. On the first frame the window shrinks (never grows) to 92% of the output if the window manager placed it larger, so the status bar can never start off-screen.

## 7. Focus, elevation, motion

- Focus ring: 3px accent outline with a 2px offset; visible on every interactive element.
- Elevation: one subtle card shadow for raised surfaces only; no shadow on flat rows. Hairline borders carry structure.
- Motion: 150–300ms colour/opacity transitions only; no layout-shifting scale effects; respect reduced motion.
- Nothing blinks. A board that refreshes on a timer has a pause control and never moves focus.

## 8. Components

### Patient banner
Name + age/sex + queue number + phone. Allergy list with explicit states: *No known allergies*, *Not recorded*, *Unavailable*. Flags are labelled word tags, never icons alone. Active visit is a word. Wraps at every width; never clips.

### Status badge
Word first, tint second, optional icon third. Vocabulary: *Waiting · With doctor · At counter · Done · No charge · To pay · Part paid · Paid ✓ · On account · Waived*. One status per row.

### Flow card
Queue number (tabular), name, wait time in words ("Waiting 12m"), one verb action. Overdue becomes "Waiting over 15m" plus amber tint — never a flashing row.

### Visit line
Name, dose, status word, amount right-aligned and tabular. *No charge* replaces `0`. Money is hidden entirely for clinicians.

### Primary action
44px tall, verb-first, filled accent. Secondary = outlined; quiet = text only. One primary per view. Destructive or irreversible actions use their exact verb ("Waive", "Discontinue"), never "OK" or "Yes".

### Alert tiers
- **Info:** inline card beside the task.
- **Warning:** inline card that stands out, no modal.
- **Critical:** modal with a named override reason and a recorded outcome.

The clinic's two permitted interruptions (allergy conflict, unpaid item at handover) are the only critical tier.

### Money
Integer minor units; format only at the UI edge. Tabular figures, right-aligned, always tied to its line. No grand total on a clinician screen.

### Empty state
Name what is empty, why, and the next action: "Nothing waiting — check in a patient to begin." Never a blank panel.

### Count
"12 of 68" with a denominator and a link to the list behind it. Never a bare percentage.

### List coverage line
"Today, newest first. Done visits hidden after 2h." Say what is shown, what is hidden and why.

### Form field
Visible label; placeholder is only an example. Yes / no / not asked is three radios, never a checkbox. Medicine names and doses are never truncated.

## 9. Patterns

- **Flow board** — four status columns with counts and wait times, longest wait first. Below 1100px it collapses to one list with inline status words.
- **Visit workspace** — persistent right panel: banner → allergy → visit lines → one sticky action. A split view, not a tab.
- **Counter** — three fixed zones: serve list / selected items with amount due / actions. Avoid one long scrolling stack.
- **Tab strip** — the POS `underline_tabs` pattern: one row of icon + word, baseline rule, tinted active cell, sliding accent underline, neutral hover, visible focus ring. Fixed, role-scoped destinations — no close, rename, reorder or tear-off.
- **Header** — clinic name (ellipsizes with tooltip when long), compact left search `clamp(200, 34vw, 460)` at 40px, right-pinned cluster: secondary status label (hidden when narrow) then the Walk-in action. The search never spans the bar; the middle stays calm.
- **Role scoping** — tabs and rail zones filtered by role; critical clinical flags are never filtered.
- **Provenance** — appended rows are never silently edited; corrections are addenda or reversing rows with visible words.

## 10. Accessibility and safety gates

- 4.5:1 text and 3:1 control contrast in all three themes.
- 3px focus ring; Enter commits, Escape closes; F1–F6 registered shortcuts; Ctrl++/Ctrl+- zoom, Ctrl+0 reset zoom (registered in the command palette with hints).
- Reduced motion respected; no blinking; no colour-only meaning.
- Two patient identifiers on every screen that acts on a patient.
- No limit on the number of charts a clinician may open.
- Unknown is never normal: *Not known*, *Not recorded* and *Unavailable* are distinct.
- A count shows its denominator; a list states its coverage.
- Overdue entries say so in words.

## 11. Anti-patterns

20-widget dashboards · tab strip plus icon rail · status colour without a word · green as both brand CTA and *Paid* · bare `0` for a free item · "OK"/"Yes" on destructive actions · modals in the normal path · placeholder-only labels · blinking alerts · 28px inline buttons posing as actions · emoji icons · hiding critical data behind a role filter.

## 12. Adoption in Zedko Clinic

Nearly all of this is product-side work:

| Concern | File |
|---|---|
| Palettes, contrast tests | `apps/desktop/src/theme.rs` |
| Navigation, patient rail, status bar, keys | `apps/desktop/src/shell.rs` |
| Row anatomy, badges, alerts, coverage lines | `apps/desktop/src/modules/*.rs` |
| Money formatting at the edge | `state::money` |

Do **not** change `ui-kit` or `ui-shell` for this pass: they are pinned by git rev, so a change there means a shared-repo commit, a new SHA and a rev bump in every product. Add local helpers in the app instead.

Verification gates for any change: `cargo fmt --all -- --check`, `cargo clippy --offline --all-targets -- -D warnings`, `cargo test --offline`, plus a visual pass at 1280×800 and a narrow window, under all three themes and both roles. Add unit tests in `theme.rs` asserting the contrast floors for every text and semantic role.

## 13. Sources

- `ui-ux-pro-max` skill: design-system generator, healthcare colour set, Medical Clean typography, UX guideline set.
- Cahill M, Cleary BJ, Cullinan S. *The influence of electronic health record design on usability and medication safety: systematic review.* BMC Health Serv Res 2025;25:31.
- Lily Design System, [Healthcare user interfaces](https://lilydesignsystem.com/patterns/healthcare) — patient banner, allergy states, alert tiers, board and record-list guidance.
- Windle JR et al. *Roadmap to a more useful and usable electronic health record.* Cardiovasc Digit Health J 2021;2(6):301–311 — SUS 47.1/48.1 installed vs 77.8 prototype.
- [Epic MyChart product teardown](https://nextsprints.com/guide/epicsystems-mychart-patient-portal-product-teardown), [Bahmni UX redesign](https://talk.openmrs.org/t/bahmni-ux-redesign/47122), [OpenEMR dashboard discussion](https://community.open-emr.org/t/interface-improvements-patient-dashboard/26076.md), [OpenEMR Patient Flow Board](https://open-emr.org/wiki/index.php/Patient_Flow_Board), [OpenMRS O3 queue workflows](https://talk.openmrs.org/t/o3-queue-workflows-from-station-to-station/36869).
