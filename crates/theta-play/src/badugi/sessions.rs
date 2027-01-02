//! The sessions a program holds open, by number. Each has a lock of its own, so that one player's solve does not keep
//! the others waiting.

use super::{HuPlay, PlayError, PlayView, Reviewed, TablePlay};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;
use theta_draw::rules::BetAction;
use theta_runtime::registry::{Limits, Registry};

/// A session holds the solves of its hand for the review, some tens of megabytes each.
const MOST: usize = 8;
const IDLE: Duration = Duration::from_secs(60 * 60);

/// Either kind of sitting, as whoever plays it sees it.
pub enum Game {
    HeadsUp(HuPlay),
    Table(TablePlay),
}

/// The same call to whichever it is.
macro_rules! ask {
    ($game:expr, $g:ident => $call:expr) => {
        match $game {
            Game::HeadsUp($g) => $call,
            Game::Table($g) => $call,
        }
    };
}

impl Game {
    pub fn view(&self) -> PlayView {
        ask!(self, g => g.view())
    }

    pub fn human_bet(&mut self, action: BetAction) -> Result<(), PlayError> {
        ask!(self, g => g.human_bet(action))
    }

    pub fn human_discard(&mut self, discard: &str) -> Result<(), PlayError> {
        ask!(self, g => g.human_discard(discard))
    }

    pub fn deal_next(&mut self) -> Result<(), PlayError> {
        ask!(self, g => g.deal_next())
    }

    pub fn review(&mut self) -> Result<Vec<Reviewed>, PlayError> {
        ask!(self, g => g.review())
    }
}

type Open = Arc<Mutex<Game>>;

fn sessions() -> &'static Registry<u64, Open> {
    static R: OnceLock<&'static Registry<u64, Open>> = OnceLock::new();
    R.get_or_init(|| {
        let limits = Limits {
            max_entries: MOST,
            idle: Some(IDLE),
            ..Default::default()
        };
        Registry::new("play.badugi", limits)
            .in_use(|s| Arc::strong_count(s) > 1)
            .global()
    })
}

/// Keep a session open. Its number names it from now on.
pub fn open(play: Game) -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = theta_runtime::run_id::number(NEXT.fetch_add(1, Ordering::Relaxed));
    sessions().insert(id, Arc::new(Mutex::new(play)), 0);
    id
}

/// Do something with an open session.
pub fn with<T>(id: u64, f: impl FnOnce(&mut Game) -> Result<T, PlayError>) -> Result<T, PlayError> {
    let session = sessions().get(&id).ok_or(PlayError::NoSession(id))?;
    // After a fault the hand may be half played; the next deal starts afresh.
    let mut play = session.lock().unwrap_or_else(PoisonError::into_inner);
    f(&mut play)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::badugi::Budget;

    #[test]
    fn a_busy_session_does_not_hold_up_another() {
        let quick = Budget {
            last_iters: 1,
            street_iters: 1,
            max_bets: 2,
            review_samples: 1,
        };
        let [a, b] =
            [1, 2].map(|seed| open(Game::HeadsUp(HuPlay::with_budget(seed, quick).unwrap())));
        assert_ne!(a, b);
        // Asked from inside the other: one lock for both would wait for ever.
        let seen = with(a, |_| with(b, |g| Ok(g.view().hand_no))).unwrap();
        assert_eq!(seen, 1);
        assert_eq!(
            with(u64::MAX, |_| Ok(())),
            Err(PlayError::NoSession(u64::MAX))
        );
    }
}
