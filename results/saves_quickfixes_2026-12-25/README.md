# Saves: quick fixes after the eighth merge (2026-12-25)

## Thought through first

- A trusted read (`postflop_trust`) changes what the villain's hands face: a mix of the hero as solved and the hero as trusted. The free villain's regrets and averages are numbers of the solve, so a name and a percentage alone would not let
  a solve go on. They go into the file as records of their own, with who trusts and how much by name. A file without a trusted read says "none".
- It is walked in f32 with averages only. So such a file is opened in that storage or not at all.
- What else is lost the same way? Every field of the game is in `Game::hash_problem` by name. The list in `docs/reference/saves.md` follows it, and the round trip compares the fingerprint of the saved and the opened spot.
- What cannot go into the file is said by the save, and by a ladder, whose copy is such a file.
- A set-aside file is found by the spot that wrote it, never by a name someone chose. A number is enough for that; the comparison on reading is for what else could change the file.

## What was wrong, and who meets it

| | In the app | Only through operations (command line, scripts, agents) |
|---|---|---|
| A ladder on a spot with a trusted read solved its steps without it, silently: with 30 % trust a step of 0.1 points moved the game value by 0.39 chips in a pot of 100, on a plain spot by 0.0004 | yes: Trust, then Ladder | yes |
| A trusted read was not in a save, and such a spot was never set aside for want of memory | yes | yes |
| `incentives` that are no list were read as none; the message of what a file leaves out said it twice | the message: yes | a damaged or foreign file |
| Two open spots shared one set-aside file where their names differ in signs or suits only; one came back as the other, silently | no: the app's spots are called pf1, pf2, ... | yes: whoever names a `handle` |
| Two ladders with one `save_to`: the later wrote over the earlier's step trees, which the earlier still listed; both at once shared the private copy | no: a folder of its own each time | yes |
| Two Theta programs at once could share the passing file of a live preflop hand without a working file (`theta-live-ID.hrcz`) | yes, app and command line together; rare | yes |
| A ladder's copy could take the GPU past the `memory_mb` a user allowed (only since the eighth merge's last commit) | yes, with a memory limit set | yes |
| A set-aside spot was read back before the others made room: for a moment both in memory | yes, with many large spots open | yes |

Not fixed here: the inner counters of Pio's v4 algorithms are in no file (a solve goes on with fresh ones; said by the save).
