//! Blocks (`theta/datagen/blocks.json`): who may make which spot numbers, so machines never collide. Block `b`
//! owns the numbers `b * block_size .. (b + 1) * block_size` of every mix; the workers of a block take them by
//! stride (slot `k` of `S`: first + k, first + k + S, ...). Reserved ranges (test and eval spots) are never made,
//! accepted or trained, whatever the block.

use theta_runtime::err;
use theta_runtime::error::{Context, Error};
use serde::{Deserialize, Serialize};

pub const BLOCKS_JSON: &str = include_str!("../../../../datagen/blocks.json");

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Block {
    pub block: u64,
    /// mac, runpod, colab, collaborator.
    pub kind: String,
    pub note: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reserved {
    /// Inclusive.
    pub from: u64,
    pub to: u64,
    /// Mix ids it applies to; empty: every mix.
    #[serde(default)]
    pub mixes: Vec<u32>,
    pub why: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blocks {
    #[serde(default)]
    pub about: String,
    pub block_size: u64,
    pub blocks: Vec<Block>,
    pub reserved: Vec<Reserved>,
}

impl Blocks {
    pub fn parse(text: &str) -> Result<Blocks, Error> {
        let b: Blocks = serde_json::from_str(text).context("blocks.json")?;
        if b.block_size == 0 || b.block_size > 1 << 40 {
            return Err(err!("blocks.json: block_size"));
        }
        for (i, x) in b.blocks.iter().enumerate() {
            if b.blocks[..i].iter().any(|y| y.block == x.block) {
                return Err(err!("blocks.json: block {} listed twice", x.block));
            }
        }
        if let Some(r) = b.reserved.iter().find(|r| r.from > r.to) {
            return Err(err!("blocks.json: reserved {}-{} is empty", r.from, r.to));
        }
        Ok(b)
    }

    pub fn builtin() -> &'static Blocks {
        static B: std::sync::OnceLock<Blocks> = std::sync::OnceLock::new();
        B.get_or_init(|| Blocks::parse(BLOCKS_JSON).unwrap_or_else(|e| panic!("built-in {e}")))
    }

    pub fn listed(&self, block: u64) -> bool {
        self.blocks.iter().any(|b| b.block == block)
    }

    /// The block number `n` belongs to.
    pub fn block_of(&self, n: u64) -> u64 {
        n / self.block_size
    }

    /// The numbers of `block`: `first..end`.
    pub fn range(&self, block: u64) -> (u64, u64) {
        (block * self.block_size, (block + 1) * self.block_size)
    }

    /// Why `n` is reserved for `mix`, if it is.
    pub fn reserved(&self, mix: u32, n: u64) -> Option<&Reserved> {
        self.reserved.iter().find(|r| r.from <= n && n <= r.to && (r.mixes.is_empty() || r.mixes.contains(&mix)))
    }
}

/// Slot `slot` of `of` in a block: the numbers `first + slot + i * of` below `end`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub block: u64,
    pub slot: u64,
    pub of: u64,
    pub first: u64,
    pub end: u64,
}

impl Slot {
    pub fn new(blocks: &Blocks, block: u64, slot: u64, of: u64) -> Result<Slot, Error> {
        if !blocks.listed(block) {
            return Err(err!("block {block} is not listed in blocks.json"));
        }
        if of == 0 || slot >= of {
            return Err(err!("slot {slot} of {of}: need 0 <= slot < of"));
        }
        if of > 4096 {
            return Err(err!("of {of}: at most 4,096 slots in a block"));
        }
        let (first, end) = blocks.range(block);
        Ok(Slot { block, slot, of, first, end })
    }

    /// Does `n` belong to this slot?
    pub fn owns(&self, n: u64) -> bool {
        n >= self.first && n < self.end && (n - self.first) % self.of == self.slot
    }

    /// The `i`-th number of the slot, if inside the block.
    pub fn nth(&self, i: u64) -> Option<u64> {
        let n = self.first.checked_add(self.slot)?.checked_add(i.checked_mul(self.of)?)?;
        (n < self.end).then_some(n)
    }

    /// The index of `n` in the slot (`n` must be owned).
    pub fn index_of(&self, n: u64) -> u64 {
        (n - self.first - self.slot) / self.of
    }
}
