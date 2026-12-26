// The preflop Monte Carlo kernel in Metal Shading Language (class `preflop.mc`; native Metal, macOS): one thread per
// deal. It is `mc_gpu/reference.rs` (the safe Rust twin) and `cubecl_backend.rs` (the CubeCL kernel) written a third
// time, operation for operation and in the same order of random draws, on the same flat arrays (`mc_gpu::Plan`). Its
// log must equal the twin's entry for entry, bit for bit: the decisions use 32-bit integers, f32 additions,
// comparisons, `max` and multiplications by a power of two or by one f32 only (no division, square root, fma, or
// precise functions on any path that deals a card or picks an action), so compiling with or without fast math gives
// the same bits.
//
// DMAX (stack frames), AMAX (actions) and DEALTRIES are #defined in front of this source by the host. The source also
// compiles as C++ against `metal_shim.h` (`mc_gpu::metal_shim_tests`: the same kernel function run on the CPU against
// the twin, on machines without Metal).

#include <metal_stdlib>
using namespace metal;

#define ME 296
#define HANDS 0
#define BOARD 10
#define MAIN 15
#define EXTRA 25
#define EXSTR 100
#define TAKEN 250
#define RNG 252
#define C7 256
#define SCR 263
#define FLAGS 284
#define USED 290
#define T2 292

#define F_NODE 0
#define F_KIND 1
#define F_PLAYER 2
#define F_OWN 3
#define F_SAMPLED 4
#define F_A 5
#define F_STATE 6
#define F_REN 7
#define F_ROUT 8
#define F_CLASS 9
#define FIELDS 10

#define NONE 0xFFFFFFFFu

struct Params {
    uint key0;
    uint key1;
    uint deals;
    uint capacity;
    uint seats;
    uint runouts;
    uint sampling;
    uint stride;
    float inv;
};

// The tables of a launch: a struct of pointers built on the thread's stack from the kernel's buffers (it keeps the helper
// functions' signatures short).
struct Tables {
    device const uint* nodes;
    device const uint* kids;
    device const uint* ends;
    device const float* eq;
    device const uint* ctab;
    device const uint* evtab;
    device const uint* hashoff;
};

static inline uint mix(uint x) {
    x ^= x >> 16;
    x *= 0x7feb352du;
    x ^= x >> 15;
    x *= 0x846ca68bu;
    return x ^ (x >> 16);
}

static inline uint next(thread uint* me, uint o) {
    uint c = me[o + 1] + 0x9E3779B9u;
    me[o + 1] = c;
    return mix(me[o] ^ mix(c));
}

static inline float unit(thread uint* me, uint o) {
    return float(next(me, o) >> 8) * (1.0f / 16777216.0f);
}

static inline uint below(thread uint* me, uint o, uint n) {
    uint x = next(me, o);
    return (((x >> 16) * n) + (((x & 0xFFFFu) * n) >> 16)) >> 16;
}

static inline bool has(thread uint* me, uint m, uint c) {
    return ((me[m + (c >> 5)] >> (c & 31u)) & 1u) != 0u;
}

static inline void add(thread uint* me, uint m, uint c) {
    me[m + (c >> 5)] |= 1u << (c & 31u);
}

// A free card for the set at `m` from the stream at `o`; after DEALTRIES misses the first free one, with fault bit 2.
static inline uint draw_card(thread uint* me, uint o, uint m, thread uint& fault) {
    uint card = 99u;
    uint tries = 0u;
    while (card == 99u && tries < 1024u) {
        uint c = below(me, o, 52u);
        if (!has(me, m, c)) {
            card = c;
        }
        tries += 1u;
    }
    if (card == 99u) {
        fault |= 2u;
        uint i = 0u;
        while (i < 52u && card == 99u) {
            if (!has(me, m, i)) {
                card = i;
            }
            i += 1u;
        }
    }
    if (card == 99u) {
        card = 0u;
    }
    return card;
}

// theta_cards::eval::evaluate on the seven cards at me[C7..], 32-bit words (reference::eval7).
static inline uint eval7(thread uint* me, device const uint* evtab, device const uint* hashoff) {
    for (uint i = 0; i < 21u; i++) {
        me[SCR + i] = 0u;
    }
    for (uint i = 0; i < 7u; i++) {
        uint c = me[C7 + i];
        uint s = c & 3u;
        me[SCR + s] |= 1u << (c >> 2);
        me[SCR + 4 + s] += 1u;
        me[SCR + 8 + (c >> 2)] += 1u;
    }
    uint res = 0u;
    bool done = false;
    for (uint s = 0; s < 4u; s++) {
        if (!done && me[SCR + 4 + s] >= 5u) {
            uint r = 0u;
            for (uint rank = 0; rank < 13u; rank++) {
                if (((me[SCR + s] >> rank) & 1u) != 0u) {
                    r |= 1u << ((4u * rank) % 13u);
                }
            }
            uint i = 111541u ^ r;
            res = (evtab[i >> 1] >> ((i & 1u) * 16u)) & 0xFFFFu;
            done = true;
        }
    }
    if (!done) {
        uint clo = 0u, chi = 0u, xlo = 0u, xhi = 0u;
        bool quads = false;
        for (uint r = 0; r < 13u; r++) {
            uint v = me[SCR + 8 + r];
            uint bits = 0u;
            if (v == 4u) {
                quads = true;
                bits = 2u;
            } else if (v > 0u) {
                bits = 1u;
            }
            if (r < 8u) {
                clo |= v << (4u * r);
                xlo |= bits << (4u * r);
            } else {
                chi |= v << (4u * (r - 8u));
                xhi |= bits << (4u * (r - 8u));
            }
        }
        uint sig = (clo | (clo >> 26) | (chi << 6)) & 0xFFFFFFu;
        if (quads) {
            uint y = xlo | (xlo >> 26) | (xhi << 6);
            sig = ((~y) & 0x1FFFFFFu) >> 1;
        }
        uint i = sig ^ hashoff[(sig >> 18) & 63u];
        res = (evtab[i >> 1] >> ((i & 1u) * 16u)) & 0xFFFFu;
    }
    return res;
}

// Strength of `seat` on the board whose five cards are at me[bsrc..].
static inline uint strength(thread const Tables& t, thread uint* me, uint seat, uint bsrc) {
    uint h = me[HANDS + seat] * 3u;
    me[C7] = t.ctab[h];
    me[C7 + 1] = t.ctab[h + 1];
    for (uint j = 0; j < 5u; j++) {
        me[C7 + 2 + j] = me[bsrc + j];
    }
    return eval7(me, t.evtab, t.hashoff);
}

// The showdown outcome of end `off`'s k players over the strengths at me[so..].
static inline uint outcome(thread const Tables& t, uint off, uint k, thread uint* me, uint so) {
    uint index = 0u;
    uint best = 0u;
    if (k >= 2u) {
        best = me[so + t.ends[off + t.ends[off + k]]];
        for (uint i = 1; i < k; i++) {
            uint mine = me[so + t.ends[off + t.ends[off + k + i]]];
            uint rel = 0u;
            if (mine > best) {
                rel = 2u;
                best = mine;
            } else if (mine == best) {
                rel = 1u;
            }
            index = index * 3u + rel;
        }
    }
    return index;
}

static inline uint main_outcome(thread const Tables& t, thread uint* me, uint node) {
    uint nb = node * 4u;
    uint k = t.nodes[nb + 1];
    uint off = t.nodes[nb + 2];
    uint out = 0u;
    if (k >= 2u) {
        for (uint i = 0; i < k; i++) {
            uint p = t.ends[off + i];
            if (me[MAIN + p] == NONE) {
                uint st = strength(t, me, p, BOARD);
                me[MAIN + p] = st;
            }
        }
        out = outcome(t, off, k, me, MAIN);
    }
    return out;
}

// The extra boards of the deal: five cards each from the cards no hand holds, from the second stream.
static inline void draw_extra(thread const Tables& t, thread uint* me, thread uint& fault, uint seats, uint runouts) {
    me[USED] = 0u;
    me[USED + 1] = 0u;
    for (uint seat = 0; seat < seats; seat++) {
        uint h = me[HANDS + seat] * 3u;
        add(me, USED, t.ctab[h]);
        add(me, USED, t.ctab[h + 1]);
    }
    for (uint b = 0; b < runouts - 1u; b++) {
        me[T2] = me[USED];
        me[T2 + 1] = me[USED + 1];
        for (uint j = 0; j < 5u; j++) {
            uint card = draw_card(me, RNG + 2, T2, fault);
            add(me, T2, card);
            me[EXTRA + 5u * b + j] = card;
        }
        for (uint seat = 0; seat < seats; seat++) {
            me[EXSTR + b * seats + seat] = NONE;
        }
    }
    me[FLAGS] = 1u;
}

// `player`'s share at end `node` whose dealt-board outcome is `out`: the mean over the dealt board and the extra ones.
static inline float equity(thread const Tables& t, thread uint* me, thread uint& fault, uint node, uint out, uint player,
                           uint seats, uint runouts, float inv) {
    uint nb = node * 4u;
    uint k = t.nodes[nb + 1];
    uint off = t.nodes[nb + 2];
    uint eqo = t.nodes[nb + 3];
    float first = t.eq[eqo + out * seats + player];
    float res = first;
    if (runouts >= 2u && k >= 2u) {
        if (me[FLAGS] == 0u) {
            draw_extra(t, me, fault, seats, runouts);
        }
        float sum = first;
        for (uint b = 0; b < runouts - 1u; b++) {
            for (uint i = 0; i < k; i++) {
                uint p = t.ends[off + i];
                uint at = EXSTR + b * seats + p;
                if (me[at] == NONE) {
                    uint st = strength(t, me, p, EXTRA + 5u * b);
                    me[at] = st;
                }
            }
            uint o = outcome(t, off, k, me, EXSTR + b * seats);
            sum += t.eq[eqo + o * seats + player];
        }
        res = sum * inv;
    }
    return res;
}

// Regret matching's weights of a decision and their total.
static inline float weights(device const float* reg, uint base, uint n, bool never_first, thread float* wv, uint wo) {
    uint first = never_first ? 1u : 0u;
    float total = 0.0f;
    for (uint a = 0; a < n; a++) {
        float x = max(reg[base + a], 0.0f);
        if (a < first) {
            x = 0.0f;
        }
        wv[wo + a] = x;
        total += x;
    }
    if (!(total > 0.0f)) {
        if (!never_first) {
            for (uint a = 0; a < n; a++) {
                wv[wo + a] = 1.0f;
            }
            total = float(n);
        } else {
            for (uint a = 0; a < n; a++) {
                wv[wo + a] = 0.0f;
            }
            if (n == 2u) {
                wv[wo + 1] = 1.0f;
                total = 1.0f;
            } else if (n == 3u && reg[base + 1] == reg[base + 2]) {
                wv[wo + 1] = 1.0f;
                wv[wo + 2] = 1.0f;
                total = 2.0f;
            } else {
                uint best = 1u;
                for (uint a = 2; a < n; a++) {
                    if (reg[base + a] > reg[base + best]) {
                        best = a;
                    }
                }
                wv[wo + best] = 1.0f;
                total = 1.0f;
            }
        }
    }
    return total;
}

// McSolver::sample: an exploration draw, a sure action without a draw, else one draw against the cumulative weights.
static inline uint sample(thread uint* me, thread float* wv, uint wo, uint n, float total, float pexp, uint sampling) {
    uint res = NONE;
    if (sampling != 0u) {
        float u = unit(me, RNG);
        if (u < pexp) {
            res = below(me, RNG, n);
        }
    }
    if (res == NONE) {
        uint positive = 0u;
        uint last = 0u;
        for (uint a = 0; a < n; a++) {
            if (wv[wo + a] > 0.0f) {
                positive += 1u;
                last = a;
            }
        }
        if (positive == 1u) {
            res = last;
        } else {
            float t = unit(me, RNG) * total;
            float cum = 0.0f;
            for (uint a = 0; a < n; a++) {
                float x = wv[wo + a];
                cum += x;
                if (res == NONE && x > 0.0f && t < cum) {
                    res = a;
                }
            }
            if (res == NONE) {
                res = last;
            }
        }
    }
    return res;
}

// One deal: dealt, walked and logged exactly as reference::walk_deal.
static inline void walk_one_deal(uint deal, thread const Tables& t, constant Params& p, device const float* regrets,
                                 device const float* pexp, device float* out_ev, device uint* log,
                                 device atomic_uint* ctl) {
    uint me[ME];
    uint stk[FIELDS * DMAX];
    float wv[2 * DMAX * AMAX];
    uint fault = 0u;
    const uint d = DMAX;
    const uint amax = AMAX;
    const uint seats = p.seats;
    for (uint i = 0; i < ME; i++) {
        me[i] = 0u;
    }
    uint key = mix(p.key0 ^ mix(deal ^ p.key1));
    uint ctr = mix(p.key1 ^ mix(deal ^ p.key0 ^ 0xA511E9B3u));
    me[RNG] = key;
    me[RNG + 1] = ctr;
    me[RNG + 2] = mix(key ^ 0xC2B2AE35u);
    me[RNG + 3] = mix(ctr ^ 0x27D4EB2Fu);
    for (uint i = 0; i < 10u; i++) {
        me[MAIN + i] = NONE;
    }
    // Deal: hole cards, then the board.
    for (uint seat = 0; seat < seats; seat++) {
        uint chosen = NONE;
        uint tries = 0u;
        while (chosen == NONE && tries < 1024u) {
            uint c = below(me, RNG, 1326u);
            uint a = t.ctab[3u * c];
            uint b = t.ctab[3u * c + 1u];
            if (!has(me, TAKEN, a) && !has(me, TAKEN, b)) {
                chosen = c;
            }
            tries += 1u;
        }
        if (chosen == NONE) {
            fault |= 2u;
            uint c = 0u;
            while (c < 1326u && chosen == NONE) {
                if (!has(me, TAKEN, t.ctab[3u * c]) && !has(me, TAKEN, t.ctab[3u * c + 1u])) {
                    chosen = c;
                }
                c += 1u;
            }
            if (chosen == NONE) {
                chosen = 0u;
            }
        }
        me[HANDS + seat] = chosen;
        add(me, TAKEN, t.ctab[3u * chosen]);
        add(me, TAKEN, t.ctab[3u * chosen + 1u]);
    }
    for (uint j = 0; j < 5u; j++) {
        uint card = draw_card(me, RNG, TAKEN, fault);
        add(me, TAKEN, card);
        me[BOARD + j] = card;
    }

    const uint vo = d * amax;
    stk[F_NODE * d] = 0u;
    stk[F_KIND * d] = 0u;
    stk[F_STATE * d] = 0u;
    stk[F_PLAYER * d] = 0u;
    stk[F_OWN * d] = 0u;
    uint sp = 1u;
    float ret_val = 0.0f;
    uint ret_kind = 0u;
    uint r_end = 0u;
    uint r_out = 0u;
    bool stack_fault = false;
    while (sp > 0u && !stack_fault) {
        uint tt = sp - 1u;
        uint node = stk[F_NODE * d + tt];
        uint nb = node * 4u;
        uint w0 = t.nodes[nb];
        uint w1 = t.nodes[nb + 1];
        uint state = stk[F_STATE * d + tt];
        uint kind = stk[F_KIND * d + tt];
        bool returned = false;
        if (state == 0u && (w0 & 0xFFu) == 1u) {
            // An end: the outcome on the dealt board.
            uint out = main_outcome(t, me, node);
            if (kind == 0u) {
                r_end = node;
                r_out = out;
                ret_kind = 0u;
            } else {
                ret_val = equity(t, me, fault, node, out, stk[F_PLAYER * d + tt], seats, p.runouts, p.inv);
                ret_kind = 1u;
            }
            returned = true;
        } else {
            uint n = w1 & 0xFFu;
            uint actor = w1 >> 8;
            uint kb = t.nodes[nb + 2];
            if (state == 0u) {
                // A decision entered: the strategy's weights and the sampled action.
                uint cls = t.ctab[3u * me[HANDS + actor] + 2u];
                // A nodelocked decision's rows are its strategy, then how often the class is explored (FLAG_GIVEN).
                bool given = (w0 & 1024u) != 0u;
                uint base = t.nodes[nb + 3] + cls * (given ? n + 1u : n);
                float explore = given ? regrets[base + n] : pexp[node];
                bool never_first = (w0 & 512u) != 0u;
                float total = weights(regrets, base, n, never_first, wv, tt * amax);
                uint sampled = sample(me, wv, tt * amax, n, total, explore, p.sampling);
                stk[F_CLASS * d + tt] = cls;
                stk[F_SAMPLED * d + tt] = sampled;
                stk[F_A * d + tt] = 0u;
                if (kind == 0u) {
                    stk[F_STATE * d + tt] = 1u;
                } else if (actor == stk[F_PLAYER * d + tt]) {
                    uint own = stk[F_OWN * d + tt];
                    bool prune = false;
                    if (p.sampling == 2u) {
                        prune = below(me, RNG, 2u + own) == 0u;
                    }
                    if (prune) {
                        stk[F_OWN * d + tt] = own + 1u;
                        stk[F_NODE * d + tt] = t.kids[kb + sampled];
                    } else {
                        stk[F_STATE * d + tt] = 1u;
                    }
                } else {
                    stk[F_NODE * d + tt] = t.kids[kb + sampled];
                }
            } else if (stk[F_A * d + tt] == n) {
                // Every action valued: the update, and the return.
                uint slot = atomic_fetch_add_explicit(&ctl[0], 1u, memory_order_relaxed);
                if (slot < p.capacity) {
                    uint at = slot * p.stride;
                    log[at] = node;
                    log[at + 1] = deal;
                    log[at + 2] = stk[F_CLASS * d + tt] | (kind << 16);
                    for (uint a = 0; a < n; a++) {
                        log[at + 3 + a] = as_type<uint>(wv[tt * amax + a]);
                        log[at + 3 + amax + a] = as_type<uint>(wv[vo + tt * amax + a]);
                    }
                }
                if (kind == 0u) {
                    r_end = stk[F_REN * d + tt];
                    r_out = stk[F_ROUT * d + tt];
                    ret_kind = 0u;
                } else {
                    ret_val = wv[vo + tt * amax + stk[F_SAMPLED * d + tt]];
                    ret_kind = 1u;
                }
                returned = true;
            } else {
                // The next action's value: a child frame.
                uint a = stk[F_A * d + tt];
                uint ckind = 1u;
                uint cplayer = stk[F_PLAYER * d + tt];
                uint cown = stk[F_OWN * d + tt];
                if (kind == 0u) {
                    cplayer = actor;
                    cown = 0u;
                    bool all = a == stk[F_SAMPLED * d + tt];
                    if (!all && a == 0u && (w0 & 256u) != 0u) {
                        all = unit(me, RNG) < 0.01f;
                    }
                    if (all) {
                        ckind = 0u;
                        cplayer = 0u;
                    }
                }
                if (sp >= d) {
                    stack_fault = true;
                } else {
                    uint c = sp;
                    stk[F_NODE * d + c] = t.kids[kb + a];
                    stk[F_KIND * d + c] = ckind;
                    stk[F_PLAYER * d + c] = cplayer;
                    stk[F_OWN * d + c] = cown;
                    stk[F_STATE * d + c] = 0u;
                    sp += 1u;
                }
            }
        }
        if (returned) {
            sp -= 1u;
            if (sp > 0u) {
                // Deliver the value to the parent's pending action.
                uint pp = sp - 1u;
                uint pn = stk[F_NODE * d + pp];
                uint a = stk[F_A * d + pp];
                float value = ret_val;
                if (ret_kind == 0u) {
                    if (a == stk[F_SAMPLED * d + pp]) {
                        stk[F_REN * d + pp] = r_end;
                        stk[F_ROUT * d + pp] = r_out;
                    }
                    uint actor = t.nodes[pn * 4u + 1u] >> 8;
                    value = equity(t, me, fault, r_end, r_out, actor, seats, p.runouts, p.inv);
                }
                wv[vo + pp * amax + a] = value;
                stk[F_A * d + pp] = a + 1u;
            }
        }
    }
    if (stack_fault) {
        fault |= 1u;
    }
    for (uint seat = 0; seat < seats; seat++) {
        float e = 0.0f;
        if (!stack_fault) {
            e = equity(t, me, fault, r_end, r_out, seat, seats, p.runouts, p.inv);
        }
        out_ev[deal * seats + seat] = e;
    }
    if (fault != 0u) {
        atomic_fetch_or_explicit(&ctl[1], fault, memory_order_relaxed);
    }
}

kernel void mcwalk(device const uint* nodes [[buffer(0)]],
                   device const uint* kids [[buffer(1)]],
                   device const uint* ends [[buffer(2)]],
                   device const float* eq [[buffer(3)]],
                   device const uint* ctab [[buffer(4)]],
                   device const uint* evtab [[buffer(5)]],
                   device const uint* hashoff [[buffer(6)]],
                   device const float* regrets [[buffer(7)]],
                   device const float* pexp [[buffer(8)]],
                   device float* out_ev [[buffer(9)]],
                   device uint* log [[buffer(10)]],
                   device atomic_uint* ctl [[buffer(11)]],
                   constant Params& p [[buffer(12)]],
                   uint deal [[thread_position_in_grid]]) {
    if (deal < p.deals) {
        Tables t = {nodes, kids, ends, eq, ctab, evtab, hashoff};
        walk_one_deal(deal, t, p, regrets, pexp, out_ev, log, ctl);
    }
}
