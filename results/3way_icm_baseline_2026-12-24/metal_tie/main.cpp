// The `tie` kernel of gpu_multiway.metal compiled as C++ (run.sh), on a made-up plan: two decisions of different players
// and action counts, their rows apart in the state, the second entry of the list first. Not a Metal test: Apple's
// compiler, bindings and GPUs are untouched.
#include "shader.h"
#include <barrier>
#include <cstdio>
#include <vector>

thread_local std::barrier<> *tg_barrier = nullptr;

int main() {
    // Players of 5, 3 and 4 hands. Decision 7: player 2, 3 actions, row at 11. Decision 2: player 0, 2 actions, row at 40.
    P p{};
    p.n0 = 5, p.n1 = 3, p.n2 = 4, p.maxn = 5, p.lo = 3, p.count = 2;
    std::vector<uint> list(6, 99), tpay(6, 0), player(8, NONE), nch(8, 0), soff(8, NONE), perm(100, 77);
    list[3] = 7, list[4] = 2;
    player[7] = 2, nch[7] = 3, soff[7] = 11;
    player[2] = 0, nch[2] = 2, soff[2] = 40;
    tpay[3] = 90, tpay[4] = 95;
    const uint a[5] = {0, 0, 2, 0, 4}, b[5] = {0, 1, 1, 3, 1}; // hand -> the hand it copies
    for (uint h = 0; h < 5; h++) perm[90 + h] = a[h], perm[95 + h] = b[h];
    std::vector<float> strat(64), want;
    for (uint i = 0; i < 64; i++) strat[i] = float(i);
    want = strat;
    for (uint c = 0; c < 3; c++) for (uint h = 0; h < 4; h++) want[11 + c * 4 + h] = float(11 + c * 4 + a[h]);
    for (uint c = 0; c < 2; c++) for (uint h = 0; h < 5; h++) want[40 + c * 5 + h] = float(40 + c * 5 + b[h]);
    // Every thread of the grid (and one row and column past it), in both orders.
    for (int back = 0; back < 2; back++) {
        std::vector<float> s = strat;
        for (uint k = 0; k < 18; k++) {
            uint i = back ? 17 - k : k;
            tie(p, list.data(), tpay.data(), player.data(), nch.data(), soff.data(), perm.data(), s.data(), uint2{i % 6, i / 6});
        }
        if (s != want) { puts("tie: WRONG"); return 1; }
    }
    puts("tie: right, in both thread orders");
}
