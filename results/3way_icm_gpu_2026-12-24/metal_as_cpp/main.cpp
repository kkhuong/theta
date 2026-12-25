// Runs `term`, `term3` and `pairs` of gpu_multiway.metal, compiled as C++, on the terminals the Rust test
// `gpu3_dump_for_the_metal_twin` wrote (host plan, reaches, the CPU engine's values): main DUMP THREADS
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include THREAD_HEADER
#include <vector>
#include "shader.h"
// The bunching bindings exist in the shader only with MARG.
#if MARG
#define WEIGHTS tbd.data(), mq.data(),
#else
#define WEIGHTS
#endif
thread_local std::barrier<> *tg_barrier = nullptr;
template <class T> std::vector<T> arr(FILE *f) {
    uint n;
    if (fread(&n, 4, 1, f) != 1) { puts("short dump"); exit(2); }
    std::vector<T> v(n + 1);
    if (n && fread(v.data(), sizeof(T), n, f) != n) { puts("short dump"); exit(2); }
    v.resize(n);
    return v;
}
int main(int argc, char **argv) {
    FILE *f = fopen(argv[1], "rb");
    const uint tn = atoi(argv[2]);
    double all = 0;
    uint spots = arr<uint>(f)[0];
    for (uint sp = 0; sp < spots; sp++) {
        auto name = arr<uint>(f);
        auto head = arr<uint>(f); // n0 n1 n2 maxn tabg value_len reach_len nodes, snap's bits, times the bar
        auto list = arr<uint>(f), tpay = arr<uint>(f), tctx = arr<uint>(f), rr = arr<uint>(f), nzi = arr<uint>(f), vs = arr<uint>(f);
        auto utab = arr<float>(f), ptab = arr<float>(f);
        auto ctxs = arr<uint>(f);
        auto gstr = arr<ushort>(f), hg = arr<ushort>(f);
        auto seg = arr<uint>(f), sego = arr<uint>(f), rofs = arr<uint>(f);
        auto cstr = arr<ushort>(f), hcombo = arr<ushort>(f), cidx = arr<ushort>(f), cc = arr<ushort>(f), rank = arr<ushort>(f);
        auto tbd = arr<uint>(f);
        auto mq = arr<float>(f); // bunching (MARG): the board blocks' numbers and the blocks
        if ((MARG != 0) != !mq.empty()) { puts("the dump and MARG disagree"); return 2; }
        uint terms = arr<uint>(f)[0];
        P p{};
        p.count = 1; p.n0 = head[0]; p.n1 = head[1]; p.n2 = head[2]; p.maxn = head[3]; p.tabg = head[4];
        memcpy(&p.snap, &head[8], 4);
        std::vector<float> val(head[5]), reach(head[6]);
        std::vector<uint> nz(head[7] * 3);
        // Each terminal runs as threadgroup 1: its tables are the second slots, of the sizes the host allocates
        // (gpu_multiway.rs). The first slots and the words after the second must come back untouched, so a stride that is
        // not the host's shows.
        const size_t term_n = (size_t)p.tabg * 3 * DF_W, pair_n = (size_t)(p.tabg * 4 + 212 + p.maxn * 4) * DF_W, ab_n = 159 * DF_W;
        const float clean = 12345.0f;
        auto outside = [&](const std::vector<float> &x, size_t slot) {
            for (size_t g = 0; g < x.size(); g++) if ((g < slot || g >= 2 * slot) && x[g] != clean) return true;
            return false;
        };
        double worst = 0;
        for (uint i = 0; i < terms; i++) {
            auto t = arr<uint>(f); // list entry, traverser, three hands live, pair entry (or NONE)
            std::vector<float> rows[3] = {arr<float>(f), arr<float>(f), arr<float>(f)};
            auto cpu = arr<float>(f);
            double scale = arr<float>(f)[0], gap = 0;
            std::vector<float> tab(2 * term_n + 64, clean), ptabs(2 * pair_n + 64, clean), atab(2 * ab_n + 64, clean);
            uint v = list[t[0]];
            for (uint q = 0; q < 3; q++) {
                std::copy(rows[q].begin(), rows[q].end(), reach.begin() + rr[v * 3 + q]);
                nz[nzi[v * 3 + q]] = 1;
            }
            p.trav = t[1];
            auto group = [&](auto run) {
                std::barrier<> b(tn);
                std::vector<std::jthread> ts;
                for (uint k = 0; k < tn; k++) ts.emplace_back([&, k] { tg_barrier = &b; run(k); });
            };
            const Ctx *cx = (const Ctx *)ctxs.data();
            p.lo = t[0] - 1;
            group([&](uint k) {
                (t[2] ? term_t<true> : term_t<false>)(p, list.data(), tpay.data(), tctx.data(), rr.data(), nz.data(), reach.data(), val.data(),
                    vs.data(), utab.data(), cx, gstr.data(), hg.data(), seg.data(), sego.data(), cstr.data(), hcombo.data(), cidx.data(),
                    cc.data(), tab.data(), atab.data(), nzi.data(), rank.data(), rofs.data(), WEIGHTS 1, k, tn);
            });
            if (t[3] != NONE) {
                p.lo = t[3] - 1;
                group([&](uint k) {
                    pairs(p, list.data(), tpay.data(), tctx.data(), rr.data(), nz.data(), reach.data(), val.data(), vs.data(), ptab.data(), cx,
                          hg.data(), seg.data(), sego.data(), cstr.data(), hcombo.data(), cidx.data(), cc.data(), ptabs.data(), nzi.data(),
                          rank.data(), rofs.data(), WEIGHTS 1, k, tn);
                });
            }
            if (outside(tab, term_n) || outside(ptabs, pair_n) || outside(atab, ab_n)) { puts("a write past the table"); return 1; }
            for (size_t h = 0; h < cpu.size(); h++)
                gap = std::max(gap, std::fabs((double)val[vs[v] + h] - cpu[h]));
            if (!(gap / scale <= worst)) worst = gap / scale;
        }
        std::vector<char> s(name.begin(), name.end());
        printf("%.*s: %u terminals, worst %.2e of the terminal's scale (DF %d, %u threads)\n", (int)s.size(), s.data(), terms, worst, DF, tn);
        if (!(worst / head[9] <= all)) all = worst / head[9];
    }
    double bar = DF ? 1e-6 : 3e-5;
    printf("%s: worst %.2e (a third for the random payoffs), bar %.0e\n", all <= bar ? "PASS" : "FAIL", all, bar);
    return all <= bar ? 0 : 1;
}
