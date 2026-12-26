// What the driver's compiler makes of each kernel (results/gpu_speed_2026-12-24): registers per thread, spilled bytes
// (local memory), static shared memory and code size, for PTX files written by CUBECL_CUDA_DUMP_PTX=DIR.
//   gcc -O1 -o gpu_ptx_info gpu_ptx_info.c -ldl && ./gpu_ptx_info DIR/*.ptx
// Through libcuda only, as gpu_probe.c (no toolkit on the image).
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(int argc, char **argv) {
    void *h = dlopen("libcuda.so.1", RTLD_NOW);
    if (!h) return 2;
    int (*init)(unsigned) = (int (*)(unsigned))dlsym(h, "cuInit");
    int (*get)(int *, int) = (int (*)(int *, int))dlsym(h, "cuDeviceGet");
    int (*ctx)(void **, unsigned, int) = (int (*)(void **, unsigned, int))dlsym(h, "cuCtxCreate_v2");
    int (*load)(void **, const void *) = (int (*)(void **, const void *))dlsym(h, "cuModuleLoadData");
    int (*fun)(void **, void *, const char *) = (int (*)(void **, void *, const char *))dlsym(h, "cuModuleGetFunction");
    int (*attr)(int *, int, void *) = (int (*)(int *, int, void *))dlsym(h, "cuFuncGetAttribute");
    int (*unload)(void *) = (int (*)(void *))dlsym(h, "cuModuleUnload");
    int dev = 0;
    void *c = NULL;
    if (!init || !get || !ctx || !load || !fun || !attr || !unload || init(0) || get(&dev, 0) || ctx(&c, 0, dev)) return 2;
    printf("registers\tlocal_bytes\tshared_bytes\tmax_threads\tptx_bytes\tfile\n");
    for (int i = 1; i < argc; i++) {
        FILE *f = fopen(argv[i], "rb");
        if (!f) continue;
        fseek(f, 0, SEEK_END);
        long n = ftell(f);
        rewind(f);
        char *s = calloc(n + 1, 1);
        size_t got = fread(s, 1, n, f);
        fclose(f);
        char *e = strstr(s, ".entry ");
        void *m = NULL, *k = NULL;
        char name[512] = "";
        if ((long)got == n && e) sscanf(e + 7, "%511[^( \n]", name);
        int r = load(&m, s);
        if (!r) r = fun(&k, m, name);
        if (r) {
            printf("error %d\t\t\t\t%ld\t%s\n", r, n, argv[i]);
        } else {
            int regs = -1, local = -1, shared = -1, threads = -1;
            attr(&threads, 0, k);
            attr(&shared, 1, k);
            attr(&local, 3, k);
            attr(&regs, 4, k);
            printf("%d\t%d\t%d\t%d\t%ld\t%s\n", regs, local, shared, threads, n, argv[i]);
        }
        if (m) unload(m);
        free(s);
    }
    return 0;
}
