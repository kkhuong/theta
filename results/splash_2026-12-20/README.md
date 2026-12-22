# Splash pots in preflop (2026-12-20)

The owner approved splash pots on 2026-12-20, a GTOpen Preflop Lab feature that Theta lacked. GTOpen's definition
(vendor/GTOpen `docs/technical_reference.md`, "Splash pots"; `AGENTS.md`; CHANGELOG): money the card room adds to the
pot before the deal, in bb. Nobody pays it. Whoever wins the hand takes it, a preflop fold-out included. It is raked
with the pot and is in the flop pot. GTOpen refuses it together with tournament payouts.

Theta re-implements the idea in its own design (no code copied). `HandSetup::splash` (hundredths of a chip) is added
to `BettingState::dead`, the main pot's dead money that already held the big blind ante, so every engine and
every pot rule (side pots, rake and cap, uncalled chips, pot-relative sizes, the flop pot) handles it with no
engine-specific code. Where Theta differs from GTOpen:

- **ICM, MTT ICM and FGS take a splash.** The winner's stack grows by the splash and the prizes are shared on the
  final stacks. Under FGS the splash belongs to the hand being solved only (`Calculator::setup_at` zeroes it for the
  next hands). Only the continuation model refuses it, because its table is built for the chips at the table.
- **Units.** The API takes chips, like every other amount. The app's tournament form takes bb, the cash form $.

Identity test (`crates/theta-preflop/tests/splash.rs`): a splash of S on stacks [.., Y] is the same game as a BB ante
of S, posted first, by a big blind of Y + S. Every end state is equal under no rake, full rake and no flop no drop.
These are bit-identical: the enumerated FP and CFR+ strategies (chip EV and ICM, 60 iterations), the FGS strategies
(depth 2, with the next level restoring the ante), and the Monte Carlo strategies and EV sums (one thread, seed 11,
20,000 deals). Ranges widen. In heads-up 10bb push/fold chip EV with no ante, the SB's shove share rises from 0 to 2bb to 5bb of splash. In
3-handed ICM (12/9/15bb, 50/30/20, no ante) the button's share rises from 0 to 3bb.

Goldens: `nash_splash` (API: 3-handed 20bb, BB ante 1bb posted after the blind from the stack, a 3bb splash, 5% rake
capped at 3bb; then `hand_config` keeps `handdata.splash`) and `nash_splash` (CLI: the same without rake). No other
golden changed apart from the `nash` schema in `theta ops`.

Form mockups (light theme, 1440 px, the Table section): `splash_tournament_form.png` (More table settings: Straddle,
Splash (bb)) and `splash_cash_form.png` (Splash ($) under Straddle). The field's definition is in its tooltip.
