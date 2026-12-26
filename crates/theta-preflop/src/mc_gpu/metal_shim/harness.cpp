// Runs `mcwalk` (mc.metal as C++) for every deal of a launch, one after the other, on the inputs of `in.bin`, and writes
// `out.bin`: ctl[2], the EVs, the log. Format: nine arrays (u32 length, then the words: nodes, kids, ends, eq, combos,
// evtab, hashoff, regrets, pexp), then Params (nine words).
// The standard headers first: metal_stdlib defines `thread` away, and Apple's libc++ names std::thread inside <vector>.
#include <cstdio>
#include <cstdlib>
#include <vector>
#include "mc.metal"

static std::vector<unsigned> read_array(FILE* f) {
    unsigned n = 0;
    if (fread(&n, 4, 1, f) != 1) { fprintf(stderr, "short read\n"); exit(2); }
    std::vector<unsigned> v(n ? n : 1);
    if (n && fread(v.data(), 4, n, f) != n) { fprintf(stderr, "short read\n"); exit(2); }
    return v;
}

int main(int argc, char** argv) {
    if (argc < 3) return 2;
    FILE* f = fopen(argv[1], "rb");
    if (!f) return 2;
    std::vector<unsigned> a[9];
    for (int i = 0; i < 9; i++) a[i] = read_array(f);
    unsigned w[9];
    if (fread(w, 4, 9, f) != 9) return 2;
    fclose(f);
    Params p;
    p.key0 = w[0]; p.key1 = w[1]; p.deals = w[2]; p.capacity = w[3]; p.seats = w[4]; p.runouts = w[5]; p.sampling = w[6];
    p.stride = w[7];
    std::memcpy(&p.inv, &w[8], 4);
    // Four entries' room behind the log, marked: a write past the capacity is a write past the buffer on a device.
    const unsigned MARK = 0xDEADBEEFu;
    const size_t room = (size_t)p.capacity * p.stride;
    std::vector<unsigned> evbits(p.deals * p.seats), log(room + 4 * (size_t)p.stride, MARK);
    std::vector<std::atomic<unsigned>> ctl(2);
    ctl[0] = 0; ctl[1] = 0;
    // The threads a grid rounded up to 64 adds, and 64 more: they must touch nothing.
    for (unsigned deal = 0; deal < (p.deals + 127) / 64 * 64; deal++) {
        mcwalk(a[0].data(), a[1].data(), a[2].data(), (const float*)a[3].data(), a[4].data(), a[5].data(), a[6].data(),
               (const float*)a[7].data(), (const float*)a[8].data(), (float*)evbits.data(), log.data(), ctl.data(), p, deal);
    }
    for (size_t i = room; i < log.size(); i++) {
        if (log[i] != MARK) { fprintf(stderr, "the kernel wrote past the log\n"); return 3; }
    }
    FILE* o = fopen(argv[2], "wb");
    unsigned head[2] = {ctl[0].load(), ctl[1].load()};
    fwrite(head, 4, 2, o);
    fwrite(evbits.data(), 4, p.deals * p.seats, o);
    unsigned kept = head[0] < p.capacity ? head[0] : p.capacity;
    fwrite(log.data(), 4, (size_t)kept * p.stride, o);
    fclose(o);
    return 0;
}
