//! How a step of many iterations is cut into the commands a graphics card runs, one after the other.
//!
//! The system ends a command that takes too long (macOS: "GPU Timeout"), and the solve then starts again on the CPU.
//! How many iterations are too many depends on the tree, the card and what else the card is doing, so a command is
//! sized by time: the first has one iteration, each later one as many as take [`COMMAND_AIM_S`] by the time of the
//! command before. The iterations run in the same order however they are cut, so the answer is the same to the bit.
//!
//! An iteration is the smallest command there is. Where a single one takes too long, the card cannot solve that tree,
//! and the CPU does, with the reason in the answer.
//!
//! Start at [`CommandSize`]; [`in_commands`] is the short form for one step of a kernel on its own.

use std::time::{Duration, Instant};

use theta_runtime::error::Error;
use theta_runtime::part_size::next_size;

/// How long a command should take, seconds: far below what macOS allows, also when the card turns many times slower
/// from one command to the next, and far above the cost of one more command.
pub const COMMAND_AIM_S: f64 = 0.5;

/// The most iterations in one command, however fast they are: as many as a solve runs between two checks, where it
/// stops anyway.
pub const MOST_IN_A_COMMAND: u32 = crate::settle::MOST_BETWEEN_CHECKS as u32;

/// How many iterations the next command gets.
#[derive(Clone, Debug)]
pub enum CommandSize {
    /// Always as many as this.
    Fixed(u32),
    /// As many as take about [`COMMAND_AIM_S`], at most [`MOST_IN_A_COMMAND`]. `next` follows the commands run so far.
    ByTime { next: u32 },
}

impl CommandSize {
    /// By time, before the first command: nothing is known about the card's speed yet, so that one is the smallest.
    pub fn by_time() -> CommandSize {
        CommandSize::ByTime { next: 1 }
    }

    /// Runs `count` iterations, one command after the other: `command` runs as many as it is told and waits for them.
    /// The first error ends the step.
    pub fn run(
        &mut self,
        count: u32,
        mut command: impl FnMut(u32) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.run_timed(count, |iterations| {
            let started = Instant::now();
            command(iterations)?;
            Ok(started.elapsed())
        })
    }

    /// [`run`](CommandSize::run) with a `command` that says itself how long it took.
    fn run_timed(
        &mut self,
        count: u32,
        mut command: impl FnMut(u32) -> Result<Duration, Error>,
    ) -> Result<(), Error> {
        let mut left = count;
        while left > 0 {
            let iterations = self.next().min(left);
            let took = command(iterations)?;
            self.learn(iterations, took);
            left -= iterations;
        }
        Ok(())
    }

    fn next(&self) -> u32 {
        match *self {
            CommandSize::Fixed(iterations) => iterations.max(1),
            CommandSize::ByTime { next } => next,
        }
    }

    /// A command of `iterations` took this long.
    fn learn(&mut self, iterations: u32, took: Duration) {
        if let CommandSize::ByTime { next } = self {
            let allowed = 1..=u64::from(MOST_IN_A_COMMAND);
            *next = next_size(
                iterations.into(),
                took.as_secs_f64(),
                COMMAND_AIM_S,
                allowed,
            ) as u32;
        }
    }
}

/// One step of `count` iterations of a kernel, cut by time ([`CommandSize::run`]).
pub fn in_commands(count: u32, command: impl FnMut(u32) -> Result<(), Error>) -> Result<(), Error> {
    CommandSize::by_time().run(count, command)
}

// (In every build: these need no card.)
#[cfg(test)]
mod tests {
    use super::*;

    /// The commands of a step of `count` iterations on a made-up card: how many iterations each got.
    /// `seconds(done)`: what an iteration takes once `done` have run.
    fn cut(size: &mut CommandSize, count: u32, seconds: impl Fn(u32) -> f64) -> Vec<u32> {
        let (mut commands, mut done) = (vec![], 0);
        size.run_timed(count, |iterations| {
            commands.push(iterations);
            let took = f64::from(iterations) * seconds(done);
            done += iterations;
            Ok(Duration::from_secs_f64(took))
        })
        .unwrap();
        assert_eq!(done, count, "every iteration once");
        commands
    }

    #[test]
    fn a_command_takes_about_half_a_second() {
        let by_time = CommandSize::by_time;
        // A small flop on a Mac (0.1 s an iteration), and a river, which the most in a command holds.
        assert_eq!(cut(&mut by_time(), 20, |_| 0.1), [1, 5, 5, 5, 4]);
        assert_eq!(cut(&mut by_time(), 120, |_| 0.0001), [1, 50, 50, 19]);
        // An iteration that takes longer than a command should: there is nothing to cut.
        assert_eq!(cut(&mut by_time(), 3, |_| 2.0), [1, 1, 1]);
        assert!(cut(&mut by_time(), 0, |_| 0.1).is_empty());
    }

    /// The card turns five times slower in the middle (another program uses it), and fast again later: the command
    /// that meets the change is five times too long (2.5 s), the next ones are right again.
    #[test]
    fn a_card_that_changes_its_speed_is_followed() {
        let busy = |done| if (20..60).contains(&done) { 0.1 } else { 0.02 };
        let commands = cut(&mut CommandSize::by_time(), 80, busy);
        assert_eq!(commands, [1, 25, 25, 5, 5, 5, 14]);
    }

    /// A step begins with what the step before taught.
    #[test]
    fn the_next_step_goes_on_at_the_same_speed() {
        let mut size = CommandSize::by_time();
        assert_eq!(cut(&mut size, 11, |_| 0.1), [1, 5, 5]);
        assert_eq!(cut(&mut size, 10, |_| 0.1), [5, 5]);
    }

    #[test]
    fn a_fixed_size_does_not_follow_the_clock() {
        assert_eq!(cut(&mut CommandSize::Fixed(7), 20, |_| 9.0), [7, 7, 6]);
        assert_eq!(cut(&mut CommandSize::Fixed(u32::MAX), 20, |_| 9.0), [20]);
    }

    #[test]
    fn an_error_ends_the_step() {
        let mut commands = 0;
        let done = in_commands(200, |_| {
            commands += 1;
            if commands == 2 {
                Err("the card".into())
            } else {
                Ok(())
            }
        });
        assert!(done.is_err() && commands == 2, "{commands}");
    }

    /// The default distance between two checks fits one command (a solve's own pace: theta-study's `pace`).
    #[test]
    fn a_fast_card_gets_one_command_between_two_checks() {
        let most = u64::from(MOST_IN_A_COMMAND);
        assert!((0..2000).all(|done| crate::settle::spacing(done) <= most));
    }
}
