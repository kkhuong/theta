// LD_PRELOAD sampler: program counters by CPU time, written at exit or on SIGUSR2 (toggles) with /proc/self/maps.
#define _GNU_SOURCE
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/time.h>
#include <ucontext.h>
#include <unistd.h>
#include <fcntl.h>
#define N (1<<22)
static unsigned long pcs[N]; static volatile long n; static char out[512];
static void prof(int s, siginfo_t*i, void*u){ long k=__sync_fetch_and_add(&n,1); if(k<N) pcs[k]=((ucontext_t*)u)->uc_mcontext.gregs[REG_RIP]; }
static void dump(void){ char b[4096]; int f=open(out,O_CREAT|O_TRUNC|O_WRONLY,0644),m=open("/proc/self/maps",O_RDONLY); int r; while((r=read(m,b,4096))>0) write(f,b,r); close(m); write(f,"PCS\n",4); long c=n<N?n:N; for(long k=0;k<c;k++){ int l=snprintf(b,64,"%lx\n",pcs[k]); write(f,b,l);} close(f); }
static void timer(long us){ struct itimerval t={{0,us},{0,us}}; setitimer(ITIMER_PROF,&t,0); }
static int on; static void tog(int s){ if(!on){ on=1; n=0; timer(1000);} else { on=0; timer(0); dump(); } }
__attribute__((constructor)) static void init(void){ const char*o=getenv("SAMP_OUT"); if(!o) return; strncpy(out,o,500); struct sigaction a; memset(&a,0,sizeof a); a.sa_sigaction=prof; a.sa_flags=SA_SIGINFO|SA_RESTART; sigaction(SIGPROF,&a,0); signal(SIGUSR2,tog); if(getenv("SAMP_NOW")){ on=1; timer(1000); atexit(dump);} }
