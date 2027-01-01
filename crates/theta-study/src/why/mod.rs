//! WHY: why a hand bets, raises or calls (`postflop_why`). [`split`] takes what one action gains over another apart, hand by hand, by what the
//! other player holds and how he answers; [`kinds`] sums it by kind of hand and names the bet; [`words`] are what a player reads.

pub mod kinds;
pub mod split;
pub mod words;
