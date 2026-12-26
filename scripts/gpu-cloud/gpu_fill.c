// Holds GPU memory until killed, leaving about MB free (CUDA through libcuda alone): ./gpu_fill MB
// gcc -O1 -o gpu_fill gpu_fill.c -ldl. For the "too little memory" runs of gpu_speed_review_jobs.sh.
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
int main(int c, char **v) {
  size_t leave = (c > 1 ? strtoull(v[1], 0, 10) : 1000) << 20, fr = 0, all = 0;
  void *l = dlopen("libcuda.so.1", RTLD_NOW), *ctx = 0;
  unsigned long long p;
  int dev = 0;
  if (!l) return puts("no libcuda"), 1;
  int (*init)(unsigned) = dlsym(l, "cuInit"), (*get)(int *, int) = dlsym(l, "cuDeviceGet");
  int (*mk)(void **, unsigned, int) = dlsym(l, "cuCtxCreate_v2"), (*mem)(size_t *, size_t *) = dlsym(l, "cuMemGetInfo_v2");
  int (*al)(unsigned long long *, size_t) = dlsym(l, "cuMemAlloc_v2");
  if (init(0) || get(&dev, 0) || mk(&ctx, 0, dev) || mem(&fr, &all)) return puts("cuda failed"), 1;
  if (fr > leave && al(&p, fr - leave)) return puts("alloc failed"), 1;
  mem(&fr, &all);
  printf("free now %zu MB of %zu\n", fr >> 20, all >> 20);
  fflush(stdout);
  pause();
}
