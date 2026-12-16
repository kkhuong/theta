# Hand-history data sources (2026-12-16)

Kevin is looking for more hand data than VAULT's own hands, for player models, Play vs theta's opponent profiles,
bunching with real folding ranges, and tests of theta-history at scale. Nothing has been bought or downloaded yet.
**Leaning: Poker Pro Hands** (Kevin, 2026-12-16).

## Sellers (found 2026-12-16; activity, dates and prices not verified)

| Seller | What it sells | Notes |
|---|---|---|
| [Poker Pro Hands](http://www.pokerprohands.com/) | Tournament hand histories; choose rooms and buy-ins, files sent as a download link after a request with contact details | Closest to Kevin's game (MTTs). **Preferred.** |
| [Hand-Histories.org](https://www.hand-histories.org/) | Bulk online hand histories by site and stake (PokerStars, Full Tilt, PartyPoker, Ongame, Merge; mostly cash, incl. NL10) | Mostly older sites and cash games. Links HHDealer and hhSmithy as other sellers. |
| [Hand2Note Live Poker Database](https://hand2note.com/LivePokerDatabase) | Hands from live-streamed games; $499 with a year of daily updates | From public broadcasts; mostly live cash, not MTTs. |

## Before buying (checklist)

- [ ] Ask Poker Pro Hands for a sample file and for the date range, rooms, buy-ins and formats available.
- [ ] Check the sample: dates, rooms, format, whether hole cards appear only at showdown (they do in datamined
      hands: only shown hands carry the cards of other players), and that theta-history and VAULT read it.
- [ ] Prefer tournaments from the last one or two years on the sites Kevin plays; pools from 2009-2015 cash games skew
      player models.
- [ ] Decide the volume and price; Kevin pays (Claude does not buy).

## Risk

Datamined hands (hands you were not dealt into) break most poker sites' terms; the risk is to accounts on those
sites, highest when used in-game (HUDs), lower for offline study and model training. In New Jersey, using observed
hand histories can also count as a breach of state gaming rules (Kevin is not in NJ). Use for theta stays study-only
(Kevin's standing rule: no real-money bot use, no live overlays).
Sources: [PokerListings](https://www.pokerlistings.com/blog/five-rules-of-safe-mining-usage-in-poker),
[pokerfuse](https://pokerfuse.com/news/poker-room-news/bulk-purchase-hand-histories-briefly-available-for-partypoker-nj-16-05/),
[Wikipedia: Hand history](https://en.wikipedia.org/wiki/Hand_history).

## Free baseline: the PHH dataset

University of Toronto, [Zenodo v3 (2025-09-16)](https://zenodo.org/doi/10.5281/zenodo.10796885),
[GitHub](https://www.github.com/uoftcprg/phh-dataset) (MIT), format spec
[phh-std](https://github.com/uoftcprg/phh-std/blob/main/README.rst), paper
[arXiv 2312.11753](https://arxiv.org/pdf/2312.11753) (cite it when used). About 21.6 million NLHE hands from a 2009
HandHQ collection, all 10,000 Pluribus hands, ACPC 2009-2013 and 83 hands of a 2023 WSOP final table. Size of v3 not
checked (v2 was a 1.9 GB zip). Not downloaded; would go to `~/Code/.data/`, outside the repository.

## Uses in theta

- Player models (theta-study): fit and validate at scale before VAULT; empirical-Bayes shrinkage (I13) needs many
  players.
- Play vs theta: opponent profiles; replay the Pluribus hands as a benchmark.
- Bunching: folding ranges by seat from real play instead of the solver's (`results/bunching_2026-12-14.md`).
- theta-history: a PHH reader, and the bought files' format.
