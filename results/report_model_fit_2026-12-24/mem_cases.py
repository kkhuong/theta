#!/usr/bin/env python3
"""Writes mem_cases.json: reports whose peak memory is held against the plan. Pot 1000, 4000 behind, no ante, bets 33 % and 75 %
and all-in raises on every street, cap 2; 20 iterations (the peak does not grow with them). Models: "station" fixes every
decision, "bettor" leaves those facing a bet free, trust 0.5 keeps the free villain beside the read."""
import json
O, I = "AA-77,AK,AQ,AJs,KQ,QJs,JTs,T9s", "AA-77,AK,AQ,AJ,KQs,QJs,JTs,98s"
bettor = {"name": "bettor", "postflop": {"any": {"stab": 0.6, "cbet": 0.6, "lead": 0.6}}}
out = []
for name, flop in [("rainbow", "AhJc5d"), ("two-tone", "Js8s4d"), ("monotone", "Ah9h5h")]:
    for m, model, kw in [("station", "station", {}), ("bettor", bettor, {}), ("oop", "station", {"player": "oop"}), ("trust", bettor, {"trust": 0.5})]:
        if name != "two-tone" and m == "oop": continue
        spot = {"pot": 1000, "stack": 4000, "oop_range": O, "ip_range": I, "cap": 2, "accuracy": 0, "max_iterations": 20, "settle": False,
                "bets": {s: {"bet": "33,75", "raise": "a"} for s in ("flop", "turn", "river")}, "memory_mb": 12000}
        out.append(dict(id=f"{name}-{m}", group="memory", flop=flop, spot=spot, model=model, **kw))
json.dump(out, open("mem_cases.json", "w"), indent=0)
