//! What nodelocks a game holds, for the choice of the device and the GPU kernels.

use crate::tree::Node;
use crate::Game;

/// Whether some decision of `game` has a lock, frozen hands or is locked (`subtree_plan::lock_entry` is Some).
pub fn has_locks(game: &Game) -> bool {
    fn walk(n: &Node) -> bool {
        match n {
            Node::Action(a) => a.locked || a.extra.as_deref().is_some_and(|e| e.lock.is_some() || e.frozen.is_some()) || a.children.iter().any(walk),
            Node::Chance(c) => c.built_children().iter().any(walk),
            _ => false,
        }
    }
    walk(&game.root)
}

/// Bytes of one copy of the list of `game`'s locks a GPU run is given (`subtree_plan::lock_entry`: a flag per hand and the strategy rows, 4 bytes
/// each).
pub fn lock_list_bytes(game: &Game) -> u64 {
    fn walk(n: &Node, hands: [u64; 2]) -> u64 {
        match n {
            Node::Action(a) => {
                let mine = if a.locked || a.strategy_lock().is_some() || a.frozen().is_some() { 4 * hands[a.player] * (1 + a.actions.len() as u64) } else { 0 };
                mine + a.children.iter().map(|c| walk(c, hands)).sum::<u64>()
            }
            Node::Chance(c) => c.built_children().iter().map(|c| walk(c, hands)).sum(),
            _ => 0,
        }
    }
    walk(&game.root, [game.t.hands[0].len() as u64, game.t.hands[1].len() as u64])
}
