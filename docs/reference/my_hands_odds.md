# My hands: ODDS and WHY against every choice

How `my_hands` computes the ODDS block and the WHY comparisons of an opened hand's postflop decisions
(`decisions[].odds`, `decisions[].whys`; the GUI's My hands replay draws them). Ideas from GTOpen
(github.com/MatthewPDingle/GTOpen, Apache-2.0): ODDS 1.53.0 / 1.54.0 (532d02028, bbff9eede), WHY against every choice
1.52.0 (e41e18efe). Re-implemented in theta (`crates/theta-study/src/myhands.rs`, `crates/theta-postflop/src/why.rs`);
no code copied (results/gtopen_port_2026-12-20).

Heads-up pots after the flop only, as the rest of My hands' postflop review. Amounts are the hand's own (the chips as
it was played, in bb); values are the solve's (the hero's exact combo, the solve's average strategy).

## The money at a decision

From the hand history, at the moment the hero acts:

- $P$: everything in the middle and in front of the players;
- $C$: what there is to call (0 when nothing is bet); a bet bigger than the hero can call counts only as far as he can
  call it, the rest goes back whatever he does (it leaves $P$ and the bet too);
- $B$: the chips the other player put in with the bet or raise faced, and $P_0 = P - B$, the pot before it;
- $R$: the chips the hero's own bet or raise puts in, or for a bet the solve makes, its size in the tree; capped by
  what the other player can still call.

## Facing a bet

$$\text{pot odds} = \frac{C}{P + C}$$

$\text{EQ}$: the combo's equity against the range the other player brings to the decision (his reach there, the hands
the hero's cards block left out), the rest of the board dealt with no more betting, a tie counting half
(`postflop_node`'s hand `equity`).

$\Delta = \text{EV}(\text{call}) - \text{EV}(\text{fold})$ for the combo, in chips (the solve's EV units over their
rate; under ICM, chips at the pot's prize value per chip). Then the share of the pot with the call in it that calling
brings back is

$$g = \frac{\Delta + C}{P + C}, \qquad \text{EQR}_{\text{call}} = \frac{g}{\text{EQ}}, \qquad
\text{net} = g - \frac{C}{P + C}$$

and the three close exactly:

$$\text{net} \times (P + C) = \Delta .$$

So "what you get less what you need, as a share of the pot with the call in it" is the call's EV edge over the fold
(test `reviews_preflop_and_postflop_decisions` in `crates/theta-api/tests/my_hands.rs` holds it). After a river or
all-in call nothing is left to come and $\text{EQR}_{\text{call}} = 1$ (without rake): the call is worth
$\text{EQ}(P + C) - C$.

$\text{EQR}_{\text{call}}$ is not the range viewer's EQR (GTO Wizard's, `theta_postflop::eqr`: the pot-share EV over
$\text{EQ} \times P_{\text{GTOW}}$). That one answers how much of its pot share a hand realises at the node; this one
answers whether the equity is enough for these pot odds, and is defined so that the sums above close.

MDF against the bet, beside the share of the hero's RANGE the solve continues with (calls plus raises, the node's
action frequencies):

$$\text{MDF} = \frac{P_0}{P_0 + B}$$

## The folds a bluff needs

For the hero's own bet or raise, and for each one the solve makes with his combo (its best action, or 5 % of its mix
and more), when it is a bluff or a semi-bluff with those cards: by its WHY split against a quieter action that is no bet
(the check or call first, else the fold); where no such split exists (the solve bets the whole range), a hand with no
made hand whose equity is under 50 %:

$$\text{needs} = \frac{R}{R + P}$$

beside how often the solve's other player folds to that bet as the solve answers someone holding the hero's two cards:
his reach at the reply, the hands holding either card left out,

$$\text{folds} = \frac{\sum_{h \,\cap\, \text{hero} = \emptyset} r_h\, \sigma_h(\text{fold})}{\sum_{h \,\cap\, \text{hero} = \emptyset} r_h}$$

(`spots::exploit::odds_reads`). Shown for bets the solve was trained on only (the hero's own, or one the range takes
at least 5 % of the time); two at most, the hero's own first. A semi-bluff needs fewer folds than this (it can still
win when called).

## WHY against every other choice

At each graded postflop decision, folds included, the hero's action is compared with every other action the solve has
there that is solved: the fold (nothing follows it), or one the range takes at least 5 % of the time. Each comparison
is the exact split of `postflop_why` (`theta_postflop::solver::why`) of the LOUDER action over the QUIETER one (fold,
then check or call, then bets and raises by size): the parts add up to
$\text{EV}(\text{louder}) - \text{EV}(\text{quieter})$ for the combo. `yours` says which of the two the hero played,
`edge_bb` is $\text{EV}(\text{yours}) - \text{EV}(\text{other})$. Where the hero's action is not the solve's best, the
best comes first (`best`), then the others by how often the solve plays them with the combo.

A call has no reply (the betting ends), so it gets one stand-in reply that every hand of the other player takes
(`closes`), and its gain over the fold falls in four parts (five with `split`), read as the call's own words:

| part    | words       | hands                                                    |
|---------|-------------|----------------------------------------------------------|
| `value` | Favourite   | hands the combo has over 50 % raw all-in equity against, whoever is ahead on the board as it lies: the call wins chips from them |
| `draw`  | Underdog, gains | hands it has at most 50 % against, and the call still gains against them |
| `pays`  | Underdog, loses | hands it has at most 50 % against, and the call loses to them |
| `bloat` | Favourite, loses | hands it has over 50 % against, and the call still loses to them |
| `split` | Chops       | the same hand (splits the pot on most runouts, neither 5 points ahead): kind `the same hand` |

Each hand's kind of call (`bet` of a call's split): before the river, a call that gains more by catching up than by
being ahead, or by splitting the pot, is a drawing call (a draw), an underdog call (a made hand) or a float; else a
call that "splits the pot" when it gains more by that than from worse hands, a value call otherwise. Either is a
bluff-catcher when what it loses to better hands is at least 30 % of its gains and worse hands bring at least that
share too (or more than the split does) (`theta_postflop::exploit::call_kind`).
