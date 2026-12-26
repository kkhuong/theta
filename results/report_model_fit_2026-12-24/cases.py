#!/usr/bin/env python3
"""Writes cases.json: the 22 cases of the review of 2026-12-24 (results/report_locked_gpu_2026-12-24) and the ones added here."""
import json
def bets(b, r="a"):
    return {s: {"bet": b, "raise": r} for s in ("flop", "turn", "river")}
BETTOR = lambda size=None, x=0.6: {"name": "bettor", "postflop": {"any": dict(stab=x, cbet=x, lead=x, **({"bet_size_pct": size} if size else {}))}}
out = []
def case(id, group, flop, pot, stack, oop, ip, model, accuracy=0.3, cap=2, b="75", r="a", **kw):
    spot = {"pot": pot, "stack": stack, "oop_range": oop, "ip_range": ip, "bets": bets(b, r), "cap": cap, "accuracy": accuracy, "max_iterations": 1000, "settle": False}
    spot.update(kw.pop("spot", {}))
    out.append(dict(id=id, group=group, flop=flop, spot=spot, model=model, **kw))
# The review's: pot 100, no ante, one 75 % bet a street and all-in raises, cap 2, accuracy 0.3 %.
O, I = "AA,QQ,AKs,KQs,QJs,JTs", "KK,TT,AKs,KJs,QJs,T9s"
SIX = ["Kh7d2c", "9s8s4d", "Ah9h5h", "QsQd6h", "Tc7d3s", "JhTh8c"]
for stack, size, flops in [(200, None, SIX), (200, 75, SIX), (100, None, SIX), (400, None, SIX[:4])]:
    for f in flops:
        case(f"r{stack}{'s' if size else ''}-{f}", "review", f, 100, stack, O, I, BETTOR(size))
# New, in bb: single-raised and 3-bet pots, BB (OOP) against BTN or CO (IP). The pot holds the blinds and a big-blind ante of
# 1bb (0.5 + 1 + 1 + the raises); stacks behind. Ranges of about 40 to 330 combos.
BBW = "88-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,97s+,86s+,75s+,65s,54s,A9o-A5o,KTo-K8o,QTo-Q9o,J9o+,T9o"
BTNW = "22+,A2s+,K7s+,Q8s+,J8s+,T8s+,97s+,87s,76s,65s,A8o+,KTo+,QTo+,JTo"
BBM = "TT-55,AJs-A8s,A5s-A4s,KTs+,Q9s+,JTs,T9s,98s,87s,AJo-ATo,KQo"
BTNM = "99+,ATs+,A5s,KJs+,QJs,JTs,T9s,AQo+,KQo"
SB3, CO3 = "TT+,AQs+,A5s-A4s,KQs,AKo", "QQ-88,AQs-AJs,KQs-KJs,QJs,JTs,T9s,AQo"
M = BETTOR()
case("n12-As8d3h", "10-15bb", "As8d3h", 5.5, 12, BBM, BTNM, M)
case("n15-9c8c5d", "10-15bb", "9c8c5d", 5.5, 15, BBM, BTNM, M)
case("n25-Kc7c7h", "20-30bb", "Kc7c7h", 5.5, 25, BBM, BTNM, M, cap=1)
case("n30-Jd9d3d", "20-30bb", "Jd9d3d", 5.5, 30, BBM, BTNM, M, cap=1)
case("n45-Ts6h2c", "40-60bb", "Ts6h2c", 5.5, 45, SB3, CO3, M)
case("n60-Kd8d4s", "40-60bb", "Kd8d4s", 5.5, 60, SB3, CO3, M)
case("n50-Ah6h2h", "40-60bb", "Ah6h2h", 5.5, 50, BBM, BTNM, M, cap=1)
case("n100-Qh7s5c", "100bb", "Qh7s5c", 5.5, 100, SB3, CO3, M)
case("n100-8d8h3c", "100bb", "8d8h3c", 5.5, 100, SB3, CO3, M)
case("n85-3bet-Jc6c2d", "100bb", "Jc6c2d", 20.5, 85, SB3, CO3, M)
case("w20-Ac8h3d", "wide", "Ac8h3d", 5.5, 20, BBW, BTNW, M, cap=1, accuracy=0.5)
case("w40-Qd9d4d", "wide", "Qd9d4d", 5.5, 40, BBW, BTNW, M, cap=1, accuracy=0.5)
# OOP the player with the model, and a raiser (bets and raises free of a size).
case("p25-oop-Ks9h4d", "player OOP", "Ks9h4d", 5.5, 25, BTNM, BBM, M, player="oop")
R = {"name": "raiser", "postflop": {"any": {"stab": 0.5, "cbet": 0.7, "lead": 0.3, "raise_vs_bet": 0.25, "fold_to_bet": 0.35}}}
case("q30-raiser-Td8s4s", "raises", "Td8s4s", 5.5, 30, SB3, CO3, R, r="60,a", aggressor="ip")
# Deep spots of the above with a size told: what the warning asks for.
S = BETTOR(75)
case("n45s-Ts6h2c", "size told", "Ts6h2c", 5.5, 45, SB3, CO3, S)
case("n60s-Kd8d4s", "size told", "Kd8d4s", 5.5, 60, SB3, CO3, S)
case("n100s-8d8h3c", "size told", "8d8h3c", 5.5, 100, SB3, CO3, S)
case("n50s-Ah6h2h", "size told", "Ah6h2h", 5.5, 50, BBM, BTNM, S, cap=1)
# Tournament ICM, five left, payouts 50/30/20/12/8, unequal stacks (OOP and IP behind; the
# spot's stack is the smaller), three others.
def icm(id, flop, stack, behind, others, **kw):
    case(id, "ICM", flop, 5.5, stack, SB3, CO3, M, spot={"equity": {"model": "icm", "payouts": [50, 30, 20, 12, 8]}, "table": {"stacks": behind, "other_stacks": others}}, **kw)
icm("i14-covered-Kc8c3d", "Kc8c3d", 14, [14, 45], [20, 9, 30])
icm("i25-covering-9h7d2s", "9h7d2s", 25, [60, 25], [18, 12, 35])
icm("i40-Js5d5h", "Js5d5h", 40, [40, 55], [22, 10, 28])
json.dump(out, open("cases.json", "w"), indent=0)
print(len(out))
# More boards for the size noise alone (model_size_noise): the review's ranges, 200 and 400 behind.
base, out = out, []
for stack in (200, 400):
    for f in ["Ad7s3c", "Kc9c4d", "8h6h5s", "7s7d2c", "Qd8d5d", "AcAd9s", "Th9d6c", "Jc4s2h", "5c5h4d", "KsJd3s"]:
        case(f"x{stack}-{f}", "noise", f, 100, stack, O, I, BETTOR())
json.dump(out + [c for c in base if c["group"] != "ICM" and "s-" not in c["id"] and c["group"] not in ("raises", "wide", "size told")], open("noise_cases.json", "w"), indent=0)
