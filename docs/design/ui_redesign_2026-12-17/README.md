# App redesign (2026-12-17): research and principles

Kevin found the app hard to use and asked for a redesign around ease of use, mobile first, better than GTO Wizard
on phones, with no signs of being AI-generated. This folder keeps the research the redesign is built from. The
mockups are on a private design canvas ("Theta Solver redesign"); screenshot names in these notes refer to files
that were kept outside the repository.

| File | What it is |
|---|---|
| `theta_app_audit.md` | theta's app as of today: every page, the top 15 problems ranked, clicks to three common answers, what to keep, and data bugs found on the way (the 40bb pack missing BB's pocket pairs, stale summaries). |
| `gtow_patterns.md` | GTO Wizard's desktop patterns (payout designer, players-left and field controls, runout reports, the line strip, grid modes, Compare EV, bubble-factor matrix) and where theta can beat them. |
| `gtow_mobile.md` | GTO Wizard on a 390 / 430 px phone: the 10 biggest pain points with measured sizes and tap counts, and 10 ways theta's phone layout should beat it. |
| `solver_ui_survey.md` | 19 study and solver products plus general UI patterns, with sources. Nothing new was taken from GTO Lab (Kevin's rule: no AI tools on GTO Lab). |
| `look_amex_palette.md` | The look: americanexpress.com's palette and tone for the app chrome only (never its logo, name, imagery or licensed font). |

## Principles (Kevin, 2026-12-17)

1. **Mobile first.** Phone layouts (390 px) are designed first; tap targets of 44 px or more, primary actions at the
   bottom, number keypads for numbers, nothing scrolls sideways, tables become cards on phones.
2. **Spot first.** One compact spot header everywhere; advanced options only on request.
3. **One strategy layout.** The line on top (wrapping, never a sideways strip on phones), the actions, the 13x13 grid
   that never scrolls and is **always square** at any screen size, the hand detail beside it (a sheet on phones)
   with every exact combo (mix, EV, EQ, EQR) and the **WHY** view (value / bluff / denial / draw / costs). Postflop,
   every next card (runout hotness) sits beside the grid.
4. **Live, and nothing you typed is ever wiped.** Every input recomputes what depends on it as you type. A value the
   user typed is kept and marked; generated values change only on Regenerate (GTO Wizard's players-left field
   resets the whole table of stacks: never here). Every form edit has an interaction test.
5. **Poker words only.** Positions counted back from the BB; postflop sizes as bNN, preflop sizes in bb; frequencies
   as "X% of the time"; EV / EQ / EQR shown the GTO Wizard way; ante structure always stated.
6. **Colour only where it means something.** Strategy charts keep the GTO Lab action palette theta already has
   (`web/app/js/actions.js`: all-in #6616bb, bets/raises #b0574a #c9705f #da9083 #e4aba0, call/check #a5c9a2,
   fold #6da2c0); WHY reasons use colours that never clash with them. The chrome is calm blue and navy on white
   panels over light grey.
7. **Honest status.** Every solve shows its accuracy and time left; a result that no longer matches the form says so.
8. **No AI look.** No gradients (except a colour-scale legend), glass, glow, emoji, sparkle icons, card-everything
   grids, gratuitous badges or marketing copy; a strict spacing grid and plain sentence-case wording.
