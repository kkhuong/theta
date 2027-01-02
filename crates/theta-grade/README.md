# theta-grade

How good a play was, judged against a solve: `grade` gives what it lost, whether it is part of the solve's mix, and a verdict. It takes numbers
(each action's EV and how often the solve takes it) and knows no solver. `quiz::judge` is the quiz's verdict, before and after the
flop: by how often the solve makes the choice and what it costs as a share of the pot. Play (theta-play) and the study tools (theta-study) both use it and may
not use each other, so what several features need to judge a play goes here, below them.
