use super::super::review::JudgedBy;
use super::super::Verdict;
use super::*;
use theta_draw::solve::pairs::{Grouping, SamplerSpec};
use theta_draw::solve::strategy::Method;

/// A blueprint trained for a moment, with few buckets.
fn small() -> Arc<Blueprint> {
    static B: std::sync::OnceLock<Arc<Blueprint>> = std::sync::OnceLock::new();
    B.get_or_init(|| {
        let mut spec = SamplerSpec::full_hand(200, 3);
        spec.cuts.groups = Grouping::Strength {
            buckets: 20,
            by_draw: true,
        };
        Arc::new(Blueprint::train(Method::Pairs, spec, 40_000, 4, |_| {}).unwrap())
    })
    .clone()
}

/// An action taken often is still a mistake when its value says so, and the bot cannot hold a thrown card.
#[test]
fn a_review_judges_by_value() {
    let h = |s: &str| theta_cards::badugi::parse_hand(s).unwrap();
    let mut setup = Setup::heads_up(1);
    setup.stacks = vec![200; 2];
    let mut hand = Hand::start(setup).unwrap();
    theta_draw::solve::tree::skip_to(&mut hand, 0).unwrap();
    hand.bet(BetAction::Bet).unwrap();
    // Not trained at all: every action a third of the time.
    let hole = h("As2h3d4c");
    let taken = |act, dead, opp: Vec<f32>| {
        let ones = vec![1.0; combos().len()];
        let g = for_hand(&hand, Hands::all(), None, [ones.clone(), ones], Some(4)).unwrap();
        Taken {
            street: Street::Draw3,
            pot: hand.pot(),
            hole,
            dead,
            act: Act::Bet(act),
            judge: Judge::Round(Arc::new(g), vec![]),
            opp,
        }
    };
    let fold = review_one(&taken(BetAction::Fold, 0, vec![1.0; combos().len()]), 1, 1);
    assert!(fold.options[0].1 > 0.1, "{fold:?}");
    assert_eq!(fold.verdict, Verdict::Mistake);
    assert!(fold.loss.unwrap() > 15.0);
    // The only hand that ties is ruled out by a thrown card, so a call wins the whole pot.
    let mut opp = vec![0f32; combos().len()];
    for s in ["Ah2s3c4d", "KsQhJdTc"] {
        opp[theta_draw::hands::combo_index(h(s))] = 1.0;
    }
    let call = |dead| review_one(&taken(BetAction::Call, dead, opp.clone()), 1, 1).options[1].2;
    assert!(call(theta_cards::cards::mask_of(&[h("Ah2s3c4d")[0]])) > call(0) + 5.0);
}

const QUICK: Budget = Budget {
    last_iters: 4,
    street_iters: 4,
    max_bets: 3,
    review_samples: 200,
};

fn blue(seed: u64) -> HuPlay {
    HuPlay::open(seed, QUICK, Source::Fixed(small())).unwrap()
}

#[test]
fn blueprint_bot_plays_its_strategy_from_both_seats() {
    let b = small();
    let mut g = blue(4);
    assert!(g.review().is_err());
    for hand in 0..4 {
        if hand > 0 {
            g.deal_next().unwrap();
        }
        assert_eq!(g.view().bot_kind, BotKind::Blueprint);
        let mut k = 0;
        while g.view().your_turn {
            let v = g.view();
            if g.hand.street() != Street::Draw3 && !v.drawing {
                assert!(g.solved.is_none(), "earlier rounds come from the blueprint");
                assert_eq!(b.find(&g.hand), g.at);
                assert!(g.at.is_some());
            }
            if v.drawing {
                assert!(v.draw_hint.is_some());
            }
            passive(&mut g);
            k += 1;
        }
        let r = g.review().unwrap();
        assert_eq!(r.len(), k);
        assert_eq!(r[0].source, JudgedBy::Blueprint);
        for x in &r {
            if x.source != JudgedBy::Nothing {
                assert!(x.loss.unwrap() >= 0.0, "{x:?}");
                assert!((x.options.iter().map(|o| o.1).sum::<f64>() - 1.0).abs() < 1e-4);
            }
        }
    }
    // The bot on the button takes an action its strategy allows, and its range follows.
    let mut seen = 0;
    for seed in 0..6 {
        let mut g = blue(seed);
        g.human_bet(BetAction::Fold).unwrap();
        g.deal_next().unwrap();
        let first = g
            .log
            .iter()
            .rev()
            .find(|l| l.starts_with("Bot:"))
            .unwrap()
            .clone();
        let a = BetAction::parse(first.trim_start_matches("Bot: ").trim_end_matches('.')).unwrap();
        let st = b.strategy(0, g.hand.hole(1)).unwrap();
        assert!(st.iter().any(|x| x.0 == Act::Bet(a) && x.1 > 0.0));
        let f = b.bet_freq(0, a).unwrap();
        let mut want = vec![1.0; f.len()];
        weigh(&mut want, f.into_iter());
        assert_eq!(g.range[1], want);
        seen += 1;
    }
    assert_eq!(seen, 6);
}

#[test]
fn leaving_the_blueprint_tree_falls_back() {
    let mut g = blue(1);
    g.human_bet(BetAction::Call).unwrap();
    assert!(g.view().drawing);
    g.human_draw(15).unwrap();
    assert!(g.at.is_none());
    assert!(g.view().bot_status.contains("outside its tree"));
    finish(&mut g);
    let r = g.review().unwrap();
    assert!(r[1].verdict == Verdict::NotJudged && r[1].outside_choices && r[1].loss.is_none(), "{:?}", r[1]);
    assert_eq!(r[2].source, JudgedBy::CheckDown);
}

#[test]
fn reduced_solves_play_out() {
    let mut g = HuPlay::with_budget(6, QUICK).unwrap();
    g.reduced = true;
    g.solved = None;
    g.ensure_solved().unwrap();
    let s = g.solved.as_ref().unwrap();
    let i = theta_draw::hands::combo_index(g.hand.hole(0));
    let st = s.game.strategy_for(s.game.root(), g.hand.hole(0)).unwrap();
    assert!((s.freq(s.game.root(), 1)[i] as f64 - st[1].1).abs() < 1e-6);
    finish(&mut g);
    g.deal_next().unwrap();
    finish(&mut g);
}

#[test]
fn review_marks_a_folded_monster() {
    let mut g = blue(2);
    g.hand
        .set_hole(0, theta_cards::badugi::parse_hand("As2h3d4c").unwrap());
    g.human_bet(BetAction::Fold).unwrap();
    let r = g.review().unwrap();
    assert_eq!(r[0].options[0].2, -5.0);
    assert_eq!(r[0].verdict, Verdict::Mistake);
}

fn passive(g: &mut HuPlay) {
    let v = g.view();
    if v.drawing {
        let m = g.hint.unwrap();
        g.human_draw(m).unwrap();
    } else {
        g.human_bet(if v.legal.contains(&BetAction::Check) {
            BetAction::Check
        } else {
            BetAction::Call
        })
        .unwrap();
    }
}

fn finish(g: &mut HuPlay) {
    for _ in 0..100 {
        let v = g.view();
        if v.phase == Phase::Showdown || v.phase == Phase::Over {
            return;
        }
        assert!(v.your_turn);
        let s = g.solved.as_ref();
        if !v.drawing {
            let s = s.expect("a solve for this round");
            assert_eq!(
                s.game.actor_at(s.game.follow(&s.line).unwrap()),
                Some(g.human)
            );
        } else {
            assert!(v.draw_hint.is_some());
        }
        passive(g);
    }
    panic!("hand did not finish");
}

#[test]
fn the_human_keeps_the_seat_and_every_hand_starts_alike() {
    let mut g = HuPlay::with_budget(1, QUICK).unwrap();
    g.human_bet(BetAction::Fold).unwrap();
    assert_eq!(g.view().stacks, [195, 205]);
    assert!(g.view().shown[1].is_none(), "a folded hand is not shown");
    g.deal_next().unwrap();
    let v = g.view();
    assert_eq!((v.human, v.button), (0, 1));
    assert_eq!(g.hand.stacks()[0] + g.hand.contrib(0), 200);
    assert_eq!(g.won, -5);
    assert_eq!(v.hero.cards, hand_text(g.hand.hole(0)));
}

#[test]
fn bot_answers_the_action_taken() {
    let mut g = HuPlay::with_budget(2, QUICK).unwrap();
    let s = g.solved.as_ref().unwrap();
    assert_eq!(
        s.game.actions(s.game.root()),
        [BetAction::Fold, BetAction::Call, BetAction::Raise]
    );
    g.bet(BetAction::Raise).unwrap();
    let s = g.solved.as_ref().unwrap();
    let node = s.game.follow(&s.line).unwrap();
    assert_eq!(s.game.actor_at(node), Some(1));
    assert_eq!(
        s.game.actions(node),
        [BetAction::Fold, BetAction::Call, BetAction::Raise]
    );
}

#[test]
fn whole_hands_play_out_and_raises_past_the_tree_are_answered() {
    let mut g = HuPlay::with_budget(3, QUICK).unwrap();
    for _ in 0..6 {
        if g.view().legal.contains(&BetAction::Raise) {
            g.human_bet(BetAction::Raise).unwrap();
        }
    }
    finish(&mut g);
    for _ in 0..3 {
        g.deal_next().unwrap();
        finish(&mut g);
        assert_eq!(g.view().stacks.iter().sum::<u32>(), 2 * START);
    }
}

/// Train the shared blueprint, then let it play the quick bot. Each deal is played twice
/// with the cards swapped.
#[test]
#[ignore]
fn blueprint_against_quick() {
    let b = loop {
        match shared(START) {
            Shared::Ready(b) => break b,
            Shared::Failed(e) => panic!("{e}"),
            _ => std::thread::sleep(std::time::Duration::from_secs(5)),
        }
    };
    let budget = Budget {
        last_iters: 20,
        street_iters: 20,
        max_bets: 4,
        review_samples: 1,
    };
    let hands: u32 = std::env::var("HANDS")
        .ok()
        .and_then(|x| x.parse().ok())
        .unwrap_or(200);
    let run = |w: u32| -> Vec<f64> {
        let mut g = HuPlay::with_budget(9 + w as u64, budget).unwrap();
        g.reduced = true;
        let mut out = vec![];
        for k in (w..hands).step_by(8) {
            let mut x = 0.0;
            for swap in [false, true] {
                g.hand = deal(9, k, [START, START], (k / 8 % 2) as usize).unwrap();
                if swap {
                    let (a, c) = (g.hand.hole(0), g.hand.hole(1));
                    g.hand.set_hole(0, c);
                    g.hand.set_hole(1, a);
                }
                g.range = [vec![1.0; combos().len()], vec![1.0; combos().len()]];
                g.dead = [0; 2];
                g.solved = None;
                g.log.clear();
                g.advance().unwrap();
                while g.hand.actor() == Some(0) {
                    let st = b.find(&g.hand).and_then(|n| b.strategy(n, g.hand.hole(0)));
                    match st.map(|st| sample(&mut g.rng, &st)) {
                        Some(Act::Bet(a)) => g.bet(a).unwrap(),
                        Some(Act::Draw(m)) => g.draw(m).unwrap(),
                        None if g.hand.phase() == Phase::Drawing => {
                            g.draw(g.hint.unwrap()).unwrap()
                        }
                        None => {
                            let l = g.hand.legal_bets();
                            g.bet(if l.contains(&BetAction::Check) {
                                BetAction::Check
                            } else {
                                BetAction::Call
                            })
                            .unwrap();
                        }
                    }
                    g.advance().unwrap();
                }
                x += (g.hand.payouts()[0] as f64 - g.hand.contrib(0) as f64) / 2.0;
            }
            eprintln!("B deal {k}: {x}");
            out.push(x);
        }
        out
    };
    let all: Vec<f64> = std::thread::scope(|sc| {
        let run = &run;
        let hs: Vec<_> = (0..8).map(|w| sc.spawn(move || run(w))).collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    let n = all.len() as f64;
    let m = all.iter().sum::<f64>() / n;
    let var = all.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / n;
    eprintln!("B {n} deals: {m:.2} +- {:.2}", (var / n).sqrt());
}

#[test]
#[ignore]
fn play_timing() {
    let t = std::time::Instant::now();
    DrawTable::get();
    eprintln!("draw table {:?}", t.elapsed());
    let t = std::time::Instant::now();
    let mut g = HuPlay::new(5).unwrap();
    eprintln!("first deal {:?}", t.elapsed());
    for _ in 0..4 {
        while g.view().your_turn {
            let t = std::time::Instant::now();
            passive(&mut g);
            let v = g.view();
            if t.elapsed().as_millis() > 200 {
                let e = v.last_exploitability.map(|e| 100.0 * e / v.last_pot);
                eprintln!(
                    "  {:?} -> {} ({} iterations, {e:?}% pot)",
                    t.elapsed(),
                    v.street,
                    v.last_iterations
                );
            }
        }
        g.deal_next().unwrap();
    }
    eprintln!("{}", g.log.join("\n"));
}
