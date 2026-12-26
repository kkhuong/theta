//! `calc_results` on nodelocked trees. Theta's own nodelock (`Game::lock_strategy`, what `postflop_lock` sets) is honoured in it since 2026-12-25; Pio's
//! locks (`lock_node`, `combo_lock_node`) and a tree without any print what they printed before, to the byte: other programs read this text.
//! River Kc Qd 7h 4s 2c, pot 100 (dead money, no ante modelled), stacks 100, one bet of the pot each.

use theta_pio::{Outcome, Session};
use theta_postflop::Game;

fn say(s: &mut Session, cmd: &str) -> String {
    let r = match s.execute(cmd) {
        Outcome::Reply(t) => t,
        _ => String::new(),
    };
    assert!(!r.contains("ERROR"), "{}: {r}", &cmd[..cmd.len().min(60)]);
    r
}

/// Solved 50 iterations by Theta's kernel, `lock` put on after 20. `calc_results`, and the exploitability Theta stops on.
fn results(lock: &dyn Fn(&mut Session)) -> (String, f64) {
    let mut s = Session::new();
    for c in ["set_range OOP KK,65s", "set_range IP QQ,AJs", "set_board KcQd7h4s2c", "set_pot 100", "set_eff_stack 100", "set_bet_sizes oop,river,bet,100", "set_bet_sizes ip,river,bet,100", "build_tree"] {
        say(&mut s, c);
    }
    let go = |s: &mut Session, n: u32| s.with_game(|g| (0..n).for_each(|_| g.iterate())).unwrap();
    go(&mut s, 20);
    lock(&mut s);
    go(&mut s, 30);
    (say(&mut s, "calc_results"), s.with_game(|g| g.exploitability_fast().0).unwrap())
}

fn nodelock(g: &mut Game) {
    let n = g.t.hands[0].len();
    let mut st = vec![0.0f32; 2 * n];
    st[..n].fill(1.0);
    g.lock_strategy("r:0", &st, None).unwrap();
}

#[test]
fn thetas_nodelock_is_honoured() {
    // (Until 2026-12-25: OOP's MES 67.569, exploitable for 12.356.)
    let (text, stops_on) = results(&|s| s.with_game(nodelock).unwrap());
    assert_eq!(text, "EV OOP: 42.857\nEV IP: 57.143\nOOP's MES: 42.857\nIP's MES: 57.143\nExploitable for: 0.000\n");
    assert!(stops_on.abs() < 1e-4, "{stops_on}");
}

/// The texts of the program before that change.
#[test]
fn pios_own_locks_print_what_they_printed() {
    assert_eq!(results(&|_| ()).0, "EV OOP: 64.253\nEV IP: 35.747\nOOP's MES: 65.102\nIP's MES: 36.556\nExploitable for: 0.829\n");
    let (whole, measured) = results(&|s| drop(say(s, "lock_node r:0")));
    assert_eq!(whole, "EV OOP: 37.335\nEV IP: 62.665\nOOP's MES: 37.335\nIP's MES: 64.286\nExploitable for: 0.811\n");
    assert!((measured - 0.811).abs() < 1e-3, "Theta's own measure: {measured}");
    let half: String = (0..1326).map(|i| if i % 2 == 0 { "1 " } else { "0 " }).collect();
    let (part, measured) = results(&|s| drop(say(s, &format!("combo_lock_node r:0 {half}"))));
    assert_eq!(part, "EV OOP: 56.920\nEV IP: 43.080\nOOP's MES: 65.157\nIP's MES: 48.346\nExploitable for: 6.751\n");
    // Theta's own measure leaves out what the locked hands could win.
    assert!((0.0..3.0).contains(&measured), "{measured}");
}
