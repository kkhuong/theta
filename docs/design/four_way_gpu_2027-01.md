# Four players on graphics cards: a plan (January 2027)

No code yet. Today every four-player postflop solve runs on the CPU (`docs/reference/multiway.md`, "Four players"); the GPU kernels
(`gpu_multiway.metal` and its CubeCL twin) take three players.

## What a card changes

| | CPU | Graphics card |
|---|---|---|
| State of one terminal | 3 card matrices, 3 of shared hands, rows by card: about 130 KB in f64 | the same in double-float is 130 KB **for each terminal at work**; 1,000 at once: 130 MB |
| Numbers | f64, exactly 0 under 1e-12 of the scale | f32 is not enough, double-float (`gpu_df.metal`, about 1e-14) is |
| A hand that enters | one after the other | the sweep is a chain: nothing inside one terminal's sweep runs side by side but the 52 cards |

**Cancellation.** A mass beside a hand is all deals, less those with card a, less those with card b, plus those with both. For
a hand that blocks most deals the four nearly cancel. In f32 (6e-8) the rest is noise from about 1e-6 of the scale on, and regret
matching then learns signs of noise. So double-float from the start, with the CPU's rule for zeros, as the three-player kernels do. A card that fails
the double-float probe solves four players on the CPU, and the run says so.

**Memory.** Store no products of matrices (as on the CPU since 2027-01-01): three matrices of 52 x 52 are enough, and only 26 x 51
numbers of each are different. In double-float 32 KB a terminal. The shared-hands matrices follow from them.

## Two ways to lay it out

1. **The sweep, one terminal per thread group, 52 lanes.** Each step is a row operation over the cards, which suits a SIMD group
   of 32 or 64. The steps of a terminal stay a chain of about 2 H entries and H reads. Work as on the CPU.
2. **Prefix states by strength.** Cut the strengths into blocks (say 16); the matrices at the block borders come from sums over
   hands, all at once; inside a block each strength starts from its border. Chain 16 times shorter, memory 16 times larger
   (0.5 MB a terminal), a little more work.

Start with 1, batched over terminals: a turn has thousands of terminals with the same strengths, so the order of the hands is shared. Take 2 only if the
profile shows idle groups.

**ICM and bounties.** Counting pairs touches 23,479 sets of cards for each terminal (560 KB in double-float) in random order. That does
not suit a card. First chips, then ICM for pots that only ask who wins (no side pot), where the gathered pairs are the matrices of way 1 again. Ends with side pots
stay on the CPU, in the CPU+GPU split that three players have, or refused with the reason.

## What it would bring

Not measured; from what three players gain. Nothing for a river with four players: an iteration takes tens of milliseconds on
four cores, and starting the card costs as much. Turns and flops are where the time goes. Whether a card is faster there has to be measured on the first
kernel, before the rest is built: if a turn with 350-560 hands a player is not at least twice as fast as the CPU of the same machine, stop.

## Steps

| Step | Done when |
|---|---|
| 1. The kernel for chips in Metal, one river, against the CPU kernel | within 1e-6 of the scale on the judge's random ends, exact zeros the same |
| 2. The stop-or-go measurement above | medians of 5, a turn, both machines |
| 3. Its CubeCL twin | the same test on Vulkan and CUDA |
| 4. The plan (`gpu_multiway_plan.rs`) for 2 to 4 players: a list, no constant 3 | three-player answers bit for bit as before |
| 5. Turn and flop, 16-bit storage, locks, bunching | CPU and card agree on each, in pairs of features |
| 6. `auto`: the class in `tuning_plan`, rows in `docs/devices.json` | `theta tune` races it |
| 7. ICM without side pots | the judge's prizes |

Steps 1 and 2 answer whether the rest is worth doing. Metal needs the owner's Mac, CUDA a rented card: both are the owner's to grant.
