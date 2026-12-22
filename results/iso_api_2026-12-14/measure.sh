T=$(cd "$(dirname "$0")/../.." && pwd)/target-iso/release/theta
BB="99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o"
BTN="22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo"
uptime
/usr/bin/time -l bin/theta-before postflop solve --board Kh7d2c --pot 1000 --stack 3500 --oop "$BB" --ip "$BTN" --bet 75,a --raise a --cap 2 --accuracy 0 --max-iterations 20 --threads 6 > rss/before_Kh7d2c.out 2> rss/before_Kh7d2c.time
for b in Ks7s2s Ks7s2h Kh7d2c; do
  /usr/bin/time -l $T postflop solve --board $b --pot 1000 --stack 3500 --oop "$BB" --ip "$BTN" --bet 75,a --raise a --cap 2 --accuracy 0 --max-iterations 20 --threads 6 > rss/v2_$b.out 2> rss/v2_$b.time
  /usr/bin/time -l $T call postflop_solve "{\"board\":\"$b\",\"pot\":1000,\"stack\":3500,\"oop_range\":\"$BB\",\"ip_range\":\"$BTN\",\"bets\":{\"flop\":{\"bet\":\"75,a\",\"raise\":\"a\"},\"turn\":{\"bet\":\"75,a\",\"raise\":\"a\"},\"river\":{\"bet\":\"75,a\",\"raise\":\"a\"}},\"cap\":2,\"accuracy\":0,\"max_iterations\":20,\"threads\":6,\"isomorphic\":false}" > rss/v2full_$b.out 2> rss/v2full_$b.time
done
/usr/bin/time -l $T call postflop_solve "{\"board\":\"Ks7s2s\",\"pot\":1000,\"stack\":3500,\"oop_range\":\"$BB\",\"ip_range\":\"$BTN\",\"bets\":{\"flop\":{\"bet\":\"75,a\",\"raise\":\"a\"},\"turn\":{\"bet\":\"75,a\",\"raise\":\"a\"},\"river\":{\"bet\":\"75,a\",\"raise\":\"a\"}},\"cap\":2,\"estimate_only\":true}" > rss/v2est_Ks7s2s.out 2> /dev/null
grep -H -E " real|maximum resident" rss/before_Kh7d2c.time rss/v2*.time
grep -h "EV OOP" rss/before_*.out rss/v2*.out
