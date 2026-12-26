//! A file opened in 16-bit storage without sums, with the regrets rounded at random too (`THETA_STOCHASTIC_ROUNDING=1`, not the default,
//! which rounds them to the nearest code): suit twins of the file stay equal. A program of its own, as the rounding is the process's.

use theta_postflop::cards::parse_board;
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{build_without_sums, set_stochastic_rounding, StreetSizes, TreeConfig};
use theta_postflop::{save, Game};

#[test]
fn a_file_in_16_bits_without_sums_keeps_twins_together() {
    set_stochastic_rounding(true);
    for board in ["Ks7s2c4c", "8s6s5s2s", "Ks7s2s"] {
        let cards = parse_board(board).unwrap();
        let flop = cards.len() == 3;
        let mut cfg = TreeConfig { board: cards, pot: 1000.0, eff_stack: 2500.0, cap: 1, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st] = StreetSizes { bet: vec![75.0], raise: if flop { vec![] } else { vec![60.0] }, ..Default::default() };
            }
        }
        let ranges = ["AA,AKs,AQs,A5s,QJs", "KK,AQs,AJs,JTs,87s"].map(|r| Range::parse(r).unwrap());
        let game = |compressed| Game::with_options(cfg.clone(), [&ranges[0], &ranges[1]], BuildOptions { compressed, isomorphic: true }).unwrap();
        let mut solved = game(false);
        (0..12).for_each(|_| solved.iterate());
        let mut file = std::io::Cursor::new(Vec::new());
        save::save(&solved, "{}", &mut file, save::Options::default()).unwrap();
        file.set_position(0);
        let mut opened = build_without_sums(|| game(true));
        opened.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
        assert!(opened.is_isomorphic() && opened.is_compressed());
        save::install(&mut opened, &mut file).unwrap();
        opened.exploitability_fast();
        assert_eq!(opened.left_out_walks(), 0, "{board}: the rounding set twins apart");
    }
}
