import re
C=re.compile(r"<<<<<<< [^\n]*\n(.*?)=======\n(.*?)>>>>>>> [^\n]*\n",re.S)
def res(f,fn,n=1):
    t=open(f).read(); assert len(C.findall(t))==n,(f,len(C.findall(t)))
    open(f,"w").write(C.sub(lambda m:fn(m[1],m[2]),t))
res("crates/theta-api/src/tune.rs",lambda a,b:'''/// was built with, the date of its GPU kernels' speed, the GPU it would use with its driver, and the postflop CPU walk this
/// build runs by default (a measurement on another GPU, driver, build or older kernels is redone, and a faster CPU walk moves
/// the CPU / GPU crossovers). The build's default, not `THETA_RIVER_PHASES`: a run with the variable set must not discard the
/// machine's file.
''')
res("crates/theta-cli/tests/tune.rs",lambda a,b:a+"    }\n}\n\n"+b)
def cube(a,b):
    assert "averaging: game.averaging(), " in a
    x=b.replace("iteration: game.iteration, sums_note","iteration: game.iteration, averaging: game.averaging(), sums_note"); assert x!=b; return x
res("crates/theta-postflop/src/gpu_cubecl.rs",cube)
res("crates/theta-postflop/src/gpu_subtree.rs",lambda a,b:a.replace("pad: 0","first: 0"))
res("docs/USAGE.md",lambda a,b:'''- **Fingerprint**: also the build's GPU features, the date its GPU kernels last changed speed (`gpu_kernels`), the GPU with its driver (`gpu_adapter`: the Metal device and macOS
  version; wgpu's adapter, backend and driver), and the CPU's river walk this build runs by default (`cpu_walk`). Any change measures again; a solve that found the file stale says so
''')
