// Runs `fgs_settle` of fgs.metal, compiled with every product fused into the sum after it where the compiler may, on many
// averages: how many differ from products and a sum rounded one by one (the CPU's), printed.
// The standard headers first (see harness.cpp).
#include <cstdio>
#include <vector>
#include "fgs.metal"

int main() {
    const uint n = 1u << 20;
    Params p = {2, 1, 0, n, 1};
    std::vector<uint> thr(n, 0u), answer(n);
    std::vector<float> avg(n), want(n);
    uint x = 2463534242u, wrong = 0;
    for (uint round = 0; round < 8; round++) {
        float step = 1.0f / (1.5f + 3.1f * (float)round);
        Round r = {0u, 0u, step, 1.0f - step};
        for (uint i = 0; i < n; i++) {
            x ^= x << 13; x ^= x >> 17; x ^= x << 5;
            answer[i] = x % 169u;
            avg[i] = (float)(x >> 8) / 16777216.0f * 168.0f;
            volatile float fresh = (float)answer[i] * r.step;
            volatile float old = avg[i] * r.keep;
            want[i] = fresh + old;
        }
        for (uint i = 0; i < n; i++) fgs_settle(thr.data(), avg.data(), answer.data(), p, r, i);
        for (uint i = 0; i < n; i++) wrong += avg[i] != want[i];
    }
    printf("%u\n", wrong);
    return 0;
}
