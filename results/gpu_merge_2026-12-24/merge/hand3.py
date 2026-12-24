import re
C=re.compile(r"<<<<<<< [^\n]*\n(.*?)=======\n(.*?)>>>>>>> [^\n]*\n",re.S)
def res(f,fn,n):
    t=open(f).read(); k=len(C.findall(t)); assert k==n,(f,k)
    open(f,"w").write(C.sub(lambda m:fn(m[1],m[2]),t))
res("crates/theta-api/src/tune.rs",lambda a,b:b,1)
f="crates/theta-api/src/tune.rs"; t=open(f).read()
a='''    m.insert("features".into(), json!(features(cfg!(target_os = "macos"))));
'''
assert t.count(a)==1
t=t.replace(a,'''    let features = features(cfg!(target_os = "macos"));
    if !features.is_empty() {
        m.insert("gpu_kernels".into(), json!(theta_postflop::GPU_SPEED_SINCE));
    }
    m.insert("features".into(), json!(features));
    m.insert("cpu_walk".into(), json!(if theta_postflop::kernel::PHASES_DEFAULT { "phases" } else { "node by node" }));
''')
open(f,"w").write(t)
def usage(a,b):
    assert "gpu_kernels" in a and "gpu_adapter" in b, b
    print("USAGE theirs:",b); return a
res("docs/USAGE.md",usage,1)
