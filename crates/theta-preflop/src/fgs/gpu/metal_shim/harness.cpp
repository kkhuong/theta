// Runs fgs.metal as C++ on `in.bin` (five words of Params, the number of rounds, four words per round, then ix, tab, eq and
// thr, each a u32 length and its words) and writes the values' words to `out.bin`.
// The standard headers first: metal_stdlib defines `thread` away, and Apple's libc++ names std::thread inside <vector>.
#include <cstdio>
#include <cstdlib>
#include <vector>
#ifdef FLUSH_SUBNORMALS
#include <xmmintrin.h>
#endif
#include "fgs.metal"

static FILE *in;
static std::vector<uint> words(size_t n) {
    std::vector<uint> v(n ? n : 1);
    if (n && fread(v.data(), 4, n, in) != n) { fprintf(stderr, "short read\n"); exit(2); }
    return v;
}
static std::vector<uint> array() { return words(words(1)[0]); }

int main(int argc, char **argv) {
#ifdef FLUSH_SUBNORMALS
    // x86: subnormal numbers are zero, read or written, as on GPUs (GCC's -mdaz-ftz; clang has no such option).
    _mm_setcsr(_mm_getcsr() | 0x8040);
#endif
    if (argc < 3 || !(in = fopen(argv[1], "rb"))) return 2;
    std::vector<uint> pw = words(5);
    Params p = {pw[0], pw[1], pw[2], pw[3], pw[4]};
    size_t rounds = words(1)[0];
    std::vector<uint> rw = words(4 * rounds);
    std::vector<uint> ix = array(), tab = array(), eq = array(), thr = array();
    size_t elements = (size_t)p.hands * p.searches;
    // The threads a grid rounded up to 64 adds, and 64 more: they must touch nothing.
    size_t threads = (elements + 127) / 64 * 64;
    std::vector<uint> list(elements), answer(elements), out(2 * (size_t)p.hands * p.n);
    std::vector<float> avg(elements);
    for (size_t e = 0; e < elements; e++) { answer[e] = thr[e] & 255u; avg[e] = (float)answer[e]; }
    std::vector<atomic_uint> count(rounds ? p.searches * rounds : 1);
    for (auto &c : count) c = 0;
    const float *t = (const float *)tab.data(), *q = (const float *)eq.data();
    for (size_t k = 0; k < rounds; k++) {
        const Round &r = ((const Round *)rw.data())[k];
        for (uint e = 0; e < threads; e++) fgs_choose(ix.data(), thr.data(), list.data(), count.data(), p, r, e);
        for (uint e = 0; e < threads; e++) fgs_search(ix.data(), t, q, thr.data(), list.data(), (const uint *)count.data(), answer.data(), p, r, e);
        for (uint e = 0; e < threads; e++) fgs_settle(thr.data(), avg.data(), answer.data(), p, r, e);
    }
    for (uint e = 0; e < (p.hands * p.n + 127) / 64 * 64; e++) fgs_values(ix.data(), t, q, thr.data(), (float *)out.data(), p, e);
    FILE *o = fopen(argv[2], "wb");
    fwrite(out.data(), 4, out.size(), o);
    fclose(o);
    return 0;
}
