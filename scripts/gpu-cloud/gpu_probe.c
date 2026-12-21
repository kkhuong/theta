// The pod's GPU health probe (runpod.sh, 2026-12-21): the CUDA driver through libcuda only (no toolkit on the
// image): init, the first device, a context, a 1 MiB allocation. Exit 0 healthy; else the failing call's code.
// A host whose /dev/nvidia-uvm answers EIO passes nvidia-smi and fails here (cuInit 999), as two community RTX 4090
// pods on one host did on 2026-12-21.
#include <dlfcn.h>
#include <stdio.h>
#include <stddef.h>

int main(void) {
    void *h = dlopen("libcuda.so.1", RTLD_NOW);
    if (!h) {
        printf("gpu probe: no libcuda.so.1 (%s)\n", dlerror());
        return 2;
    }
    int (*init)(unsigned) = (int (*)(unsigned))dlsym(h, "cuInit");
    int (*get)(int *, int) = (int (*)(int *, int))dlsym(h, "cuDeviceGet");
    int (*ctx)(void **, unsigned, int) = (int (*)(void **, unsigned, int))dlsym(h, "cuCtxCreate_v2");
    int (*alloc)(unsigned long long *, size_t) = (int (*)(unsigned long long *, size_t))dlsym(h, "cuMemAlloc_v2");
    if (!init || !get || !ctx || !alloc) {
        printf("gpu probe: libcuda lacks a driver entry point\n");
        return 2;
    }
    int dev = 0;
    void *c = NULL;
    unsigned long long p = 0;
    int r = init(0);
    const char *what = "cuInit";
    if (!r) { r = get(&dev, 0); what = "cuDeviceGet"; }
    if (!r) { r = ctx(&c, 0, dev); what = "cuCtxCreate"; }
    if (!r) { r = alloc(&p, 1 << 20); what = "cuMemAlloc"; }
    if (r) {
        printf("gpu probe: %s failed with CUDA error %d\n", what, r);
        return 1;
    }
    printf("gpu probe: ok (context and 1 MiB on device 0)\n");
    return 0;
}
