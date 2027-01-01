# Five and more players after the flop: a plan (January 2027)

Nothing is built, and no number here is measured. Four players are counted exactly (`docs/reference/multiway.md`, "Four players").

## Why not the same count with one more opponent

With three opponents the one hard sum has one opponent between the traverser's two cards: he may not hold the side cards of the two others. With four,
two stand between them and may also hit each other. What is read for a hand today (a few rows of 52 numbers) is then needed for every hand that enters, and
reading a hand takes whole tables of 52 x 52. By that reckoning an end costs 10 to 50 times what it costs with four players. Each further player does that again,
and a tree with five players has many more ends.

## Draw the fifth, count the others exactly

Each iteration, for each traverser:

1. Draw one opponent's hand for this walk, by his range at the root. (Which opponent: in turn, or the one with the widest range. To be tried.)
2. Take its two cards out of everybody's range, as a dealt card is today.
3. Walk the tree. His reach at a decision is how often his drawn hand plays so. At a showdown his hand stands fixed: it changes what each order of the
   others pays, and the other three are counted exactly as now.
4. Weigh the values by how likely that hand was to be drawn.

On average this is the exact value: the draw does not lean to one side. What it costs is noise, which more iterations average out. Two or more drawn hands a walk make it
smaller and cost as much more. Six to nine players: draw all but three.

## What has to be found out first

| Question | How |
|---|---|
| Is the average right? | a small river with five players: the mean over all hands that can be drawn is the count of every deal |
| How many more iterations does the noise cost? | four players, one of them drawn, against today's exact four: both must come to the same EVs |
| How is the accuracy measured? | a best response needs every hand of every opponent. By drawing it is an estimate, and the answer must say so with its margin; exactly, it is one slow walk at the end |
| The payoff tables | `payoff::code_of` and `codes` hold four players; the order of five hands needs more |

The second line decides: it can be tried with what is there today. If one drawn hand costs more than about ten times the iterations, look for another way.
