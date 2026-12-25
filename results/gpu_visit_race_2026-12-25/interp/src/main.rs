//! Runs a DXIL compute kernel (dxc's .ll) on the host, the threads of a group one after another between barriers, in a given
//! order, and reports every element shared without a barrier, every read before a write, every undefined value that is used, and
//! barriers that not every thread reaches.
use std::collections::{BTreeMap, HashMap};
type V = [u32; 5]; // value(s) or pointer (region, offset); [4]: taint (undefined)
#[derive(Clone, Debug)]
enum O { R(usize), C(V) }
#[derive(Clone, Copy, Debug, PartialEq)]
enum B { Add, Sub, Mul, Udiv, Urem, Shl, Lshr, Ashr, And, Or, Xor, Fadd, Fsub, Fmul, Fdiv }
#[derive(Clone, Debug)]
enum I {
    Bin(usize, B, O, O), Icmp(usize, String, O, O), Fcmp(usize, String, O, O), Sel(usize, O, O, O), Mov(usize, O), U2f(usize, O), I2f(usize, O),
    Gep(usize, O, O), Load(usize, O), Store(O, O), Rmw(usize, String, O, O), Alloca(usize, u32, usize),
    BufLoad(usize, O, O, u32), BufStore(O, O, Vec<O>), Ext(usize, O, usize), Lid(usize), Gid(usize, usize), Tid(usize, usize), BufRmw(usize, u32, O, O, O, O), Switch(O, usize, Vec<(u32, usize)>), F2u(usize, O), F2i(usize, O), Sext(usize, O, u32), Special(usize, u32, O), Una(usize, u32, O), Two(usize, u32, O, O), Mad(usize, O, O, O),
    Phi(usize, Vec<(O, usize)>), Br(usize), Cbr(O, usize, usize), Ret, Barrier(u32), Nop,
}
struct Prog { tg: usize, code: Vec<Vec<(I, usize)>>, nregs: usize, nalloca: usize, shared: Vec<(String, u32)>, names: Vec<String> }

fn parse(t: &str) -> Prog {
    let mut regs: HashMap<String, usize> = HashMap::new();
    let mut shared: Vec<(String, u32)> = vec![];
    for l in t.lines().filter(|l| l.starts_with("@\"") && l.contains("addrspace(3) global")) {
        let name = l.split('"').nth(1).unwrap().to_string();
        let n = l.split("global ").nth(1).unwrap();
        let n = if n.starts_with('[') { n[1..].split(' ').next().unwrap().parse().unwrap() } else { 1 };
        shared.push((name, n));
    }
    let body: Vec<&str> = t.lines().skip_while(|l| !l.starts_with("define")).skip(1).take_while(|l| !l.starts_with('}')).collect();
    let mut labels: HashMap<String, usize> = HashMap::new();
    let mut nb = 1;
    // The entry block is the unnamed value 0.
    labels.insert("0".into(), 0);
    let label = |l: &str| -> Option<String> {
        if let Some(r) = l.strip_prefix("; <label>:") { return Some(r.split_whitespace().next().unwrap().to_string()); }
        None
    };
    for l in &body { if let Some(x) = label(l) { labels.insert(x, nb); nb += 1; } }
    let nreg = |regs: &mut HashMap<String, usize>, s: &str| { let n = regs.len(); *regs.entry(s.trim_start_matches('%').to_string()).or_insert(n) };
    let mut code: Vec<Vec<(I, usize)>> = vec![vec![]; nb];
    let mut cur = 0; let mut nalloca = 0;
    let sh = shared.clone();
    let shp = move |s: &str| -> Option<V> { // a constant pointer into shared memory
        for (i, (n, _)) in sh.iter().enumerate() {
            if s.contains(&format!("\"{n}\"")) {
                let off = if s.contains("getelementptr") { s.trim_end_matches(|c| c == ')' || c == ' ').rsplit(' ').next().unwrap().parse().unwrap() } else { 0 };
                return Some([i as u32, off, 0, 0, 0]);
            }
        }
        None
    };
    let lit = |s: &str| -> V {
        let s = s.trim();
        let x = if s == "undef" { return [0, 0, 0, 0, 1] } else if s == "true" { 1 } else if s == "false" || s == "null" { 0 }
            else if let Some(h) = s.strip_prefix("0x") { (f64::from_bits(u64::from_str_radix(h, 16).unwrap()) as f32).to_bits() }
            else if s.contains('.') { (s.parse::<f64>().unwrap() as f32).to_bits() } else { s.parse::<i64>().unwrap_or_else(|_| panic!("literal {s:?}")) as u32 };
        [x, 0, 0, 0, 0]
    };
    // An operand with its type in front ("i32 %5", "float* %3", "i32 addrspace(3)* getelementptr ...").
    macro_rules! op { ($s:expr) => {{ let s: &str = $s.trim(); if let Some(v) = shp(s) { O::C(v) } else { let w = s.rsplit(' ').next().unwrap(); if w.starts_with('%') { O::R(nreg(&mut regs, w)) } else { O::C(lit(w)) } } }}; }
    fn split(s: &str) -> Vec<String> { // top-level commas
        let (mut out, mut d, mut c) = (vec![], 0, String::new());
        for ch in s.chars() { match ch { '(' | '[' | '{' => { d += 1; c.push(ch) } ')' | ']' | '}' => { d -= 1; c.push(ch) } ',' if d == 0 => out.push(std::mem::take(&mut c)), _ => c.push(ch) } }
        out.push(c); out.into_iter().map(|x| x.trim().to_string()).collect()
    }
    for (ln, l) in body.iter().enumerate() {
        if let Some(x) = label(l) { cur = labels[&x]; continue; }
        let l = l.split("  ;").next().unwrap().trim(); if l.is_empty() || l.starts_with(';') { continue; }
        let l = l.split(", !").next().unwrap();
        let (dst, rhs) = match l.split_once(" = ") { Some((d, r)) if d.starts_with('%') => (Some(nreg(&mut regs, d)), r), _ => (None, l) };
        let d = dst.unwrap_or(0);
        let w: Vec<&str> = rhs.split_whitespace().collect();
        let strip = |s: &str| { let mut s = s.to_string(); for f in ["nuw ", "nsw ", "exact ", "fast ", "inbounds ", "volatile ", "tail "] { s = s.replace(f, ""); } s };
        let i = match w[0] {
            "add" | "sub" | "mul" | "udiv" | "urem" | "shl" | "lshr" | "ashr" | "and" | "or" | "xor" | "fadd" | "fsub" | "fmul" | "fdiv" => {
                let k = match w[0] { "add" => B::Add, "sub" => B::Sub, "mul" => B::Mul, "udiv" => B::Udiv, "urem" => B::Urem, "shl" => B::Shl, "lshr" => B::Lshr, "ashr" => B::Ashr, "and" => B::And, "or" => B::Or, "xor" => B::Xor, "fadd" => B::Fadd, "fsub" => B::Fsub, "fmul" => B::Fmul, _ => B::Fdiv };
                let s = strip(rhs); let s = split(s.split_once(' ').unwrap().1); I::Bin(d, k, op!(s[0]), op!(s[1]))
            }
            "icmp" | "fcmp" => { let s = strip(rhs); let r = s.split_once(' ').unwrap().1; let (p, r) = r.split_once(' ').unwrap(); let s = split(r); if w[0] == "icmp" { I::Icmp(d, p.into(), op!(s[0]), op!(s[1])) } else { I::Fcmp(d, p.into(), op!(s[0]), op!(s[1])) } }
            "select" => { let s = strip(rhs); let s = split(s.split_once(' ').unwrap().1); I::Sel(d, op!(s[0]), op!(s[1]), op!(s[2])) }
            "zext" | "bitcast" | "addrspacecast" => { let r = rhs.split_once(' ').unwrap().1; I::Mov(d, op!(r.rsplit_once(" to ").unwrap().0)) }
            "uitofp" => I::U2f(d, op!(rhs.split_once(' ').unwrap().1.rsplit_once(" to ").unwrap().0)),
            "sitofp" => I::I2f(d, op!(rhs.split_once(' ').unwrap().1.rsplit_once(" to ").unwrap().0)),
            "getelementptr" => { let s = strip(rhs); let s = split(s.split_once(' ').unwrap().1); assert!(s.len() == 4 && s[2] == "i32 0", "{l}"); I::Gep(d, op!(s[1]), op!(s[3])) }
            "load" => { let s = strip(rhs); let s = split(s.split_once(' ').unwrap().1); I::Load(d, op!(s[1])) }
            "store" => { let s = split(rhs.split_once(' ').unwrap().1); I::Store(op!(s[1]), op!(s[0])) }
            "atomicrmw" => { let s = split(rhs.splitn(3, ' ').nth(2).unwrap()); let v = s[1].replace(" seq_cst", ""); I::Rmw(d, w[1].into(), op!(s[0]), op!(v)) }
            "alloca" => { let n: u32 = w[1][1..].parse().unwrap(); nalloca += 1; I::Alloca(d, n, nalloca - 1) }
            "extractvalue" => { let s = split(rhs.split_once(' ').unwrap().1); I::Ext(d, op!(s[0]), s[1].parse().unwrap()) }
            "phi" => { let s = split(rhs.splitn(3, ' ').nth(2).unwrap()); let s = if s[0].starts_with('[') { s } else { split(rhs.split_once('[').map(|x| &rhs[rhs.len() - x.1.len() - 1..]).unwrap()) };
                I::Phi(d, s.iter().map(|p| { let p = split(&p[1..p.len() - 1]); (op!(p[0]), labels[p[1].trim_start_matches('%')]) }).collect()) }
            "br" => { let s = split(&rhs[3..]); let lb = |x: &str| labels[x.trim_start_matches("label %")]; if s.len() == 1 { I::Br(lb(&s[0])) } else { I::Cbr(op!(s[0]), lb(&s[1]), lb(&s[2])) } }
            "ret" | "unreachable" => I::Ret,
            "trunc" | "freeze" => { let r = rhs.split_once(' ').unwrap().1; I::Mov(d, op!(r.rsplit_once(" to ").map_or(r, |x| x.0))) }
            "sext" => { let r = rhs.split_once(' ').unwrap().1; I::Sext(d, op!(r.rsplit_once(" to ").unwrap().0), r[1..].split(' ').next().unwrap().parse().unwrap()) }
            "fptoui" => I::F2u(d, op!(rhs.split_once(' ').unwrap().1.rsplit_once(" to ").unwrap().0)),
            "fptosi" => I::F2i(d, op!(rhs.split_once(' ').unwrap().1.rsplit_once(" to ").unwrap().0)),
            "switch" => { let (h, r) = rhs[7..].split_once('[').unwrap_or((&rhs[7..], "")); let s = split(h); let lb = |x: &str| labels[x.trim().trim_start_matches("label %").trim()];
                let c: Vec<&str> = r.trim_end_matches(']').split_whitespace().collect(); I::Switch(op!(s[0]), lb(&s[1]), c.chunks(4).filter(|c| c.len() == 4).map(|c| (c[1].trim_end_matches(',').parse::<i64>().unwrap() as u32, labels[c[3].trim_start_matches('%')])).collect()) }
            "call" | "tail" => {
                let a = rhs.find('@').unwrap(); let f = rhs[a + 1..].split('(').next().unwrap(); let args = &rhs[a + 1 + f.len() + 1..rhs.rfind(')').unwrap()]; let s = split(args);
                if f.starts_with("llvm.lifetime") { I::Nop }
                else if f.contains("createHandleFromBinding") { let x = s[1].split("i32 ").nth(1).unwrap().split(',').next().unwrap().parse().unwrap(); I::Mov(d, O::C([x, 0, 0, 0, 0])) }
                else if f.contains("cbufferLoadLegacy") { let n = DIM.get().unwrap(); I::Mov(d, O::C([n[0], n[1], n[2], 0, 0])) } // (the one constant buffer: the number of groups)
                else if f.contains("annotateHandle") { I::Mov(d, op!(s[1])) }
                else if f.contains("rawBufferLoad") { assert!(s[3].ends_with("undef")); I::BufLoad(d, op!(s[1]), op!(s[2]), s[4].rsplit(' ').next().unwrap().parse().unwrap()) }
                else if f.contains("rawBufferStore") { let m: u32 = s[8].rsplit(' ').next().unwrap().parse().unwrap(); I::BufStore(op!(s[1]), op!(s[2]), (0..4).filter(|k| m >> k & 1 == 1).map(|k| op!(s[4 + k])).collect()) }
                else if f.contains("flattenedThreadId") { I::Lid(d) }
                else if f.contains("groupId") { I::Gid(d, s[1][4..].parse().unwrap()) }
                else if f.contains("dx.op.threadId.") { I::Tid(d, s[1][4..].parse().unwrap()) }
                else if f.contains("threadIdInGroup") { if s[1] == "i32 0" { I::Lid(d) } else { I::Mov(d, O::C([0; 5])) } }
                else if f.contains("atomicBinOp") { I::BufRmw(d, s[2][4..].parse().unwrap(), op!(s[1]), op!(s[3]), op!(s[6]), O::C([0; 5])) }
                else if f.contains("atomicCompareExchange") { I::BufRmw(d, 100, op!(s[1]), op!(s[2]), op!(s[6]), op!(s[5])) }
                else if f.contains("isSpecialFloat") { I::Special(d, s[0][4..].parse().unwrap(), op!(s[1])) }
                else if f.contains("barrier") { I::Barrier(s[1].rsplit(' ').next().unwrap().parse().unwrap()) }
                else if f.contains("unary") { I::Una(d, s[0][4..].parse().unwrap(), op!(s[1])) }
                else if f.contains("binary") { I::Two(d, s[0][4..].parse().unwrap(), op!(s[1]), op!(s[2])) }
                else if f.contains("tertiary") { assert!(s[0] == "i32 46", "{l}"); I::Mad(d, op!(s[1]), op!(s[2]), op!(s[3])) }
                else { panic!("call {l}") }
            }
            _ => panic!("instruction {l}"),
        };
        code[cur].push((i, ln));
    }
    Prog { tg: t.lines().find_map(|l| l.strip_prefix("; NumThreads=(")).unwrap().trim_end_matches(')').split(',').map(|x| x.parse::<usize>().unwrap()).product(), code, nregs: regs.len(), nalloca, shared, names: body.iter().map(|s| s.trim().to_string()).collect() }
}

struct Th { r: Vec<V>, b: usize, ip: usize, prev: usize, loc: Vec<Vec<(u32, bool)>>, done: bool }
#[derive(Clone, Copy, Default)]
struct Acc { w: u32, r: u32, r2: bool, atomic: u32, kinds: u8, ln: u32 } // thread + 1; kinds: 1 or, 2 store, 4 load
struct Sim<'a> { p: &'a Prog, buf: Vec<Vec<u32>>, ga: Vec<Vec<Acc>>, gt: Vec<Vec<u32>>, da: Vec<Vec<Acc>>, dt: Vec<Vec<u32>>, wrote: Vec<Vec<bool>>, rep: BTreeMap<String, (u64, String)>, cover: Vec<bool>, steps: u64 }

impl Sim<'_> {
    fn note(&mut self, k: &str, ln: usize, extra: String) { let key = format!("{k} | {}", self.p.names[ln]); let e = self.rep.entry(key).or_insert((0, extra)); e.0 += 1; }
    fn touch(&mut self, a: &mut Acc, t: u32, write: bool, atomic: u8, ln: usize, what: &str) {
        let me = t + 1;
        if atomic != 0 {
            if a.w != 0 && a.w != me || a.r != 0 && (a.r != me || a.r2) { self.note(&format!("RACE atomic against plain, {what}"), ln, self.p.names[a.ln as usize].clone()); }
            // Not a data race, but the result depends on the order: a store beside another thread's or / load; an or beside a load.
            if a.kinds != 0 && a.atomic != me { let both = a.kinds | atomic; if both & 2 != 0 || both & 5 == 5 { self.note(&format!("ORDER atomic kinds {both}, {what}"), ln, self.p.names[a.ln as usize].clone()); } }
            a.kinds |= atomic; a.atomic = if a.atomic == 0 || a.atomic == me { me } else { u32::MAX }; a.ln = ln as u32; return;
        }
        if a.atomic != 0 && a.atomic != me { self.note(&format!("RACE plain against atomic, {what}"), ln, String::new()); }
        if write {
            if a.w != 0 && a.w != me { self.note(&format!("RACE two writers, {what}"), ln, self.p.names[a.ln as usize].clone()); }
            if a.r != 0 && (a.r != me || a.r2) { self.note(&format!("RACE written after another thread's read, {what}"), ln, self.p.names[a.ln as usize].clone()); }
            a.w = me; a.ln = ln as u32;
        } else {
            if a.w != 0 && a.w != me { self.note(&format!("RACE read of another thread's write, {what}"), ln, self.p.names[a.ln as usize].clone()); }
            if a.r == 0 { a.r = me } else if a.r != me { a.r2 = true }
            if a.w == 0 { a.ln = ln as u32; }
        }
    }
    /// A buffer's word: against the other threads of the group since the last barrier that covers buffers, and against every
    /// other group of the launch.
    fn btouch(&mut self, b: usize, e: u32, t: u32, g: u32, write: bool, atomic: u8, ln: usize) {
        let mut c = self.ga[b][e as usize]; if c.w == 0 && c.r == 0 && c.atomic == 0 { self.gt[b].push(e); } self.touch(&mut c, t, write, atomic, ln, &format!("buffer {b}, one group")); self.ga[b][e as usize] = c;
        let mut c = self.da[b][e as usize]; if c.w == 0 && c.r == 0 && c.atomic == 0 { self.dt[b].push(e); } self.touch(&mut c, g, write, atomic, ln, &format!("buffer {b}, two groups")); self.da[b][e as usize] = c;
    }
    fn clear_group(&mut self) { for b in 0..self.ga.len() { for e in std::mem::take(&mut self.gt[b]) { self.ga[b][e as usize] = Acc::default(); } } }
    fn group(&mut self, gid: u32, gd: [u32; 3], tg: usize, order: &mut dyn FnMut(usize) -> Vec<usize>, fill: Option<u32>) {
        let p = self.p;
        let mut sh: Vec<Vec<(u32, bool)>> = p.shared.iter().map(|&(_, n)| vec![(fill.unwrap_or(0x7f12_3456), fill.is_some()); n as usize]).collect();
        let mut th: Vec<Th> = (0..tg).map(|_| Th { r: vec![[0, 0, 0, 0, 1]; p.nregs], b: 0, ip: 0, prev: 0, loc: vec![vec![]; p.nalloca], done: false }).collect();
        let mut phase = 0;
        let mut keep: Option<Vec<Vec<Acc>>> = None;
        self.clear_group();
        loop {
            let (mut modes, mut ands) = (0u32, u32::MAX);
            let mut acc: Vec<Vec<Acc>> = keep.take().unwrap_or_else(|| sh.iter().map(|s| vec![Acc::default(); s.len()]).collect());
            let mut at: BTreeMap<usize, u32> = BTreeMap::new();
            for t in order(tg) {
                let gt = t as u32;
                if th[t].done { *at.entry(usize::MAX).or_default() += 1; continue; }
                let mut s = std::mem::replace(&mut th[t], Th { r: vec![], b: 0, ip: 0, prev: 0, loc: vec![], done: false });
                loop {
                    let (i, ln) = &p.code[s.b][s.ip]; let ln = *ln; self.cover[ln] = true; self.steps += 1;
                    let g = |o: &O| -> V { match o { O::R(r) => s.r[*r], O::C(v) => *v } };
                    s.ip += 1;
                    let f = f32::from_bits;
                    match i {
                        I::Nop => {}
                        I::Bin(d, k, a, b) => { let (a, b) = (g(a), g(b)); let (x, y) = (a[0], b[0]);
                            let v = match k { B::Add => x.wrapping_add(y), B::Sub => x.wrapping_sub(y), B::Mul => x.wrapping_mul(y), B::Udiv => { if y == 0 { self.note("division by zero", ln, String::new()); u32::MAX } else { x / y } } B::Urem => if y == 0 { u32::MAX } else { x % y },
                                B::Shl => x << (y & 31), B::Lshr => x >> (y & 31), B::Ashr => ((x as i32) >> (y & 31)) as u32, B::And => x & y, B::Or => x | y, B::Xor => x ^ y,
                                B::Fadd => (f(x) + f(y)).to_bits(), B::Fsub => (f(x) - f(y)).to_bits(), B::Fmul => (f(x) * f(y)).to_bits(), B::Fdiv => (f(x) / f(y)).to_bits() };
                            s.r[*d] = [v, 0, 0, 0, a[4] | b[4]]; }
                        I::Icmp(d, c, a, b) => { let (a, b) = (g(a), g(b)); let (x, y) = (a[0], b[0]); let (i, j) = (x as i32, y as i32);
                            let v = match c.as_str() { "eq" => x == y, "ne" => x != y, "ult" => x < y, "ule" => x <= y, "ugt" => x > y, "uge" => x >= y, "slt" => i < j, "sle" => i <= j, "sgt" => i > j, "sge" => i >= j, _ => panic!("{c}") }; s.r[*d] = [v as u32, 0, 0, 0, a[4] | b[4]]; }
                        I::Fcmp(d, c, a, b) => { let (a, b) = (g(a), g(b)); let (x, y) = (f(a[0]), f(b[0]));
                            let v = match c.as_str() { "ogt" => x > y, "olt" => x < y, "oge" => x >= y, "ole" => x <= y, "oeq" => x == y, "une" => x != y, "ugt" => !(x <= y), "ult" => !(x >= y), "ule" => !(x > y), "uge" => !(x < y), "ueq" => !(x < y || x > y), "one" => x < y || x > y, "ord" => !x.is_nan() && !y.is_nan(), "uno" => x.is_nan() || y.is_nan(), _ => panic!("{c}") }; s.r[*d] = [v as u32, 0, 0, 0, a[4] | b[4]]; }
                        I::Sel(d, c, a, b) => { let c = g(c); let mut v = if c[0] != 0 { g(a) } else { g(b) }; v[4] |= c[4]; s.r[*d] = v; }
                        I::Mov(d, a) => { s.r[*d] = g(a); }
                        I::U2f(d, a) => { let a = g(a); s.r[*d] = [(a[0] as f32).to_bits(), 0, 0, 0, a[4]]; }
                        I::I2f(d, a) => { let a = g(a); s.r[*d] = [(a[0] as i32 as f32).to_bits(), 0, 0, 0, a[4]]; }
                        I::Una(d, k, a) => { let a = g(a); let x = f(a[0]); let v = match k { 6 => x.abs().to_bits(), 24 => x.sqrt().to_bits(), 22 => (x - x.floor()).to_bits(), 26 => x.round_ties_even().to_bits(), 27 => x.floor().to_bits(), 28 => x.ceil().to_bits(), 29 => x.trunc().to_bits(), 30 => a[0].reverse_bits(), 33 => { if a[0] == 0 { u32::MAX } else { a[0].leading_zeros() } } 21 => x.exp2().to_bits(), 23 => x.log2().to_bits(), 31 => a[0].count_ones(), 32 => { if a[0] == 0 { u32::MAX } else { a[0].trailing_zeros() } } _ => panic!("unary {k}: {}", p.names[ln]) }; s.r[*d] = [v, 0, 0, 0, a[4]]; }
                        I::Two(d, k, a, b) => { let (a, b) = (g(a), g(b)); let v = match k { 35 => f(a[0]).max(f(b[0])).to_bits(), 36 => f(a[0]).min(f(b[0])).to_bits(), 37 => (a[0] as i32).max(b[0] as i32) as u32, 38 => (a[0] as i32).min(b[0] as i32) as u32, 39 => a[0].max(b[0]), 40 => a[0].min(b[0]), _ => panic!("binary {k}: {}", p.names[ln]) }; s.r[*d] = [v, 0, 0, 0, a[4] | b[4]]; }
                        I::Mad(d, a, b, c) => { let (a, b, c) = (g(a), g(b), g(c)); s.r[*d] = [(f(a[0]) * f(b[0]) + f(c[0])).to_bits(), 0, 0, 0, a[4] | b[4] | c[4]]; }
                        I::Alloca(d, n, k) => { s.loc[*k] = vec![(0x7f65_4321, false); *n as usize]; s.r[*d] = [1000 + *k as u32, 0, 0, 0, 0]; }
                        I::Gep(d, a, b) => { let (a, b) = (g(a), g(b)); if a[4] | b[4] != 0 { self.note("UNDEFINED value in an address", ln, String::new()); } s.r[*d] = [a[0], a[1].wrapping_add(b[0]), 0, 0, 0]; }
                        I::Load(d, a) => { let a = g(a); if a[0] >= 1000 { let x = s.loc[a[0] as usize - 1000].get(a[1] as usize).copied(); match x { Some((v, i)) => { s.r[*d] = [v, 0, 0, 0, !i as u32]; } None => { self.note("local array past its end", ln, format!("{a:?}")); s.r[*d] = [0, 0, 0, 0, 1]; } } }
                            else { let (q, o) = (a[0] as usize, a[1] as usize); if o >= sh[q].len() { self.note("shared memory past its end (read)", ln, format!("{a:?}")); s.r[*d] = [0, 0, 0, 0, 1]; continue; }
                                let (v, i) = sh[q][o]; if !i { self.note("READ of shared memory nobody wrote", ln, format!("group {gid} thread {t} element {o} phase {phase}")); } let mut c = acc[q][o]; self.touch(&mut c, gt, false, 0, ln, &p.shared[q].0); acc[q][o] = c; s.r[*d] = [v, 0, 0, 0, !i as u32]; } }
                        I::Store(a, v) => { let (a, v) = (g(a), g(v)); if a[0] >= 1000 { let k = a[0] as usize - 1000; if let Some(x) = s.loc[k].get_mut(a[1] as usize) { *x = (v[0], v[4] == 0); } else { self.note("local array past its end", ln, format!("{a:?}")); } }
                            else { let (q, o) = (a[0] as usize, a[1] as usize); if o >= sh[q].len() { self.note("shared memory past its end (write)", ln, format!("{a:?}")); continue; } let mut c = acc[q][o]; self.touch(&mut c, gt, true, 0, ln, &p.shared[q].0); acc[q][o] = c; sh[q][o] = (v[0], v[4] == 0); if v[4] != 0 { self.note("UNDEFINED value into shared memory", ln, String::new()); } } }
                        I::Rmw(d, k, a, v) => { let (a, v) = (g(a), g(v)); let (q, o) = (a[0] as usize, a[1] as usize); assert!(q < 1000); let (old, i) = sh[q][o];
                            let kind = if k == "xchg" { 2 } else if v[0] == 0 { 4 } else { 1 }; if kind != 2 && !i { self.note("READ of an atomic nobody wrote", ln, format!("group {gid} thread {t} phase {phase}")); }
                            let mut c = acc[q][o]; self.touch(&mut c, gt, true, kind, ln, &p.shared[q].0); acc[q][o] = c;
                            sh[q][o] = (match k.as_str() { "or" => old | v[0], "xchg" => v[0], "add" => old.wrapping_add(v[0]), _ => panic!("rmw {k}") }, true); s.r[*d] = [old, 0, 0, 0, !i as u32]; }
                        I::BufLoad(d, h, o, m) => { let (h, o) = (g(h), g(o)); if o[4] != 0 { self.note("UNDEFINED value in an address", ln, String::new()); } let mut v = [0; 5]; let q = h[0] as usize; for k in 0..4 { if m >> k & 1 == 1 { let e = o[0] / 4 + k;
                            match self.buf[q].get(e as usize) { Some(&x) => { v[k as usize] = x; self.btouch(q, e, gt, gid, false, 0, ln); } None => { self.note("buffer past its end (read)", ln, format!("buffer {q} word {e} of {}", self.buf[q].len())); } } } } s.r[*d] = v; }
                        I::BufStore(h, o, vs) => { let (h, o) = (g(h), g(o)); let q = h[0] as usize; if o[4] != 0 { self.note("UNDEFINED value in an address", ln, String::new()); } for (k, v) in vs.iter().enumerate() { let v = g(v); if v[4] != 0 { self.note("UNDEFINED value into a buffer", ln, String::new()); } let e = o[0] / 4 + k as u32; if (e as usize) < self.buf[q].len() { self.btouch(q, e, gt, gid, true, 0, ln); self.buf[q][e as usize] = v[0]; self.wrote[q][e as usize] = true; } else { self.note("buffer past its end (write)", ln, format!("buffer {q} word {e} of {}", self.buf[q].len())); } } }
                        I::BufRmw(d, k, h, o, v, c) => { let (h, o, v, c) = (g(h), g(o), g(v), g(c)); let q = h[0] as usize; let e = (o[0] / 4) as usize; if o[4] | v[4] != 0 { self.note("UNDEFINED value in an atomic", ln, String::new()); }
                            if e >= self.buf[q].len() { self.note("buffer past its end (atomic)", ln, format!("buffer {q} word {e}")); s.r[*d] = [0, 0, 0, 0, 1]; continue; }
                            let old = self.buf[q][e]; let x = v[0]; let new = match k { 0 => old.wrapping_add(x), 1 => old & x, 2 => old | x, 3 => old ^ x, 4 => (old as i32).min(x as i32) as u32, 5 => (old as i32).max(x as i32) as u32, 6 => old.min(x), 7 => old.max(x), 8 => x, _ => if old == c[0] { x } else { old } };
                            // Adds, ands, ors and extremes commute; reading what they left does not.
                            let kind = if *k == 8 || *k == 100 { 2 } else if (*k == 2 || *k == 0 || *k == 3) && x == 0 || *k == 1 && x == u32::MAX { 4 } else { 1 };
                            self.btouch(q, e as u32, gt, gid, true, kind, ln); if new != old { self.wrote[q][e] = true; } self.buf[q][e] = new; s.r[*d] = [old, 0, 0, 0, 0]; }
                        I::F2u(d, a) => { let a = g(a); s.r[*d] = [f(a[0]) as u32, 0, 0, 0, a[4]]; }
                        I::F2i(d, a) => { let a = g(a); s.r[*d] = [f(a[0]) as i32 as u32, 0, 0, 0, a[4]]; }
                        I::Sext(d, a, n) => { let a = g(a); let k = 32 - n; s.r[*d] = [(((a[0] << k) as i32) >> k) as u32, 0, 0, 0, a[4]]; }
                        I::Special(d, k, a) => { let a = g(a); let x = f(a[0]); s.r[*d] = [match k { 8 => x.is_nan(), 9 => x.is_infinite(), 10 => x.is_finite(), _ => x.is_normal() } as u32, 0, 0, 0, a[4]]; }
                        I::Ext(d, a, k) => { let a = g(a); s.r[*d] = [a[*k], 0, 0, 0, a[4]]; }
                        I::Lid(d) => s.r[*d] = [t as u32, 0, 0, 0, 0],
                        I::Gid(d, k) => s.r[*d] = [gd[*k], 0, 0, 0, 0],
                        I::Tid(d, k) => s.r[*d] = [if *k == 0 { gd[0] * tg as u32 + t as u32 } else { gd[*k] }, 0, 0, 0, 0],
                        I::Phi(..) => unreachable!(),
                        I::Br(_) | I::Cbr(..) | I::Switch(..) => {
                            let to = match i { I::Br(b) => *b, I::Cbr(c, a, b) => { let c = g(c); if c[4] != 0 { self.note("UNDEFINED value decides a branch", ln, String::new()); } if c[0] != 0 { *a } else { *b } } I::Switch(c, df, cs) => { let c = g(c); if c[4] != 0 { self.note("UNDEFINED value decides a branch", ln, String::new()); } cs.iter().find(|x| x.0 == c[0]).map_or(*df, |x| x.1) } _ => unreachable!() };
                            let from = s.b; let mut n = 0; let mut set: Vec<(usize, V)> = vec![];
                            for (q, l) in &p.code[to] { if let I::Phi(d, xs) = q { let x = xs.iter().find(|x| x.1 == from).unwrap_or_else(|| panic!("phi without its edge: {}", p.names[*l])); set.push((*d, match &x.0 { O::R(r) => s.r[*r], O::C(v) => *v })); self.cover[*l] = true; n += 1; } else { break; } }
                            for (d, v) in set { s.r[d] = v; }
                            s.prev = from; s.b = to; s.ip = n;
                        }
                        I::Ret => { s.done = true; *at.entry(usize::MAX).or_default() += 1; break; }
                        I::Barrier(m) => { if m & 1 == 0 { continue; } modes |= m; ands &= m; *at.entry(ln).or_default() += 1; break; }
                    }
                }
                th[t] = s;
            }
            if at.len() > 1 { let l = *at.keys().next().unwrap(); let msg = format!("group {gid} phase {phase}: {at:?}"); self.note("BARRIER not reached by every thread", l, msg); }
            if at.keys().all(|&k| k == usize::MAX) { break; }
            phase += 1;
            // A barrier that does not cover workgroup memory (8) or buffers (2 or 4) leaves those accesses open.
            if modes & 8 == 0 { keep = Some(acc); }
            if ands & 6 != 0 { self.clear_group(); }
        }
    }
}

static DIM: std::sync::OnceLock<Vec<u32>> = std::sync::OnceLock::new();
fn main() {
    let a: Vec<String> = std::env::args().collect(); let (ll, dir) = (&a[1], &a[2]); let budget: u64 = a[3].parse().unwrap();
    let rd = |i: usize, t: &str| -> Option<Vec<u32>> { Some(std::fs::read(format!("{dir}/{i}.{t}")).ok()?.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect()) };
    let first: Vec<Vec<u32>> = (0..).map_while(|i| rd(i, "a")).collect(); let after: Vec<Vec<u32>> = (0..first.len()).map(|i| rd(i, "b").unwrap()).collect();
    let dim: Vec<u32> = std::fs::read_to_string(format!("{dir}/dim")).unwrap().split(' ').map(|x| x.parse().unwrap()).collect(); DIM.set(dim.clone()).unwrap(); let n = dim[0] * dim[1] * dim[2];
    let p = parse(&std::fs::read_to_string(ll).unwrap());
    let mut results: Vec<Vec<Vec<u32>>> = vec![]; let mut found: BTreeMap<String, (u64, String)> = BTreeMap::new(); let mut cover = vec![false; p.names.len()]; let mut ran = 0; let mut diff = String::new();
    let mut sets: Vec<Vec<(u32, bool)>> = vec![];
    let mut take: Vec<u32> = (0..n).collect(); let mut wrote: Vec<Vec<bool>> = vec![];
    for (pass, mode) in ["forward", "reverse", "random"].iter().enumerate() {
        let sz: Vec<usize> = first.iter().map(|b| b.len()).collect();
        let mut sim = Sim { p: &p, buf: first.clone(), ga: sz.iter().map(|&n| vec![Acc::default(); n]).collect(), gt: vec![vec![]; sz.len()], da: sz.iter().map(|&n| vec![Acc::default(); n]).collect(), dt: vec![vec![]; sz.len()], wrote: sz.iter().map(|&n| vec![false; n]).collect(), rep: BTreeMap::new(), cover: vec![false; p.names.len()], steps: 0 };
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut order = |n: usize| -> Vec<usize> { let mut v: Vec<usize> = (0..n).collect(); match *mode { "forward" => {} "reverse" => v.reverse(), _ => for i in (1..n).rev() { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; v.swap(i, (seed % (i as u64 + 1)) as usize); } } v };
        if pass == 0 { // Groups spread over the launch until the budget is spent; the same ones in every order.
            let mut used = vec![]; let step = (n as u64 * 2654435761 % n.max(1) as u64) as u32; let mut st = (n as f64 * 0.618) as u32 | 1; while gcd(st, n) != 1 { st += 2; } let _ = step;
            for k in 0..n { let g = ((k as u64 * st as u64) % n as u64) as u32; sim.group(g, [g % dim[0], g / dim[0] % dim[1], g / dim[0] / dim[1]], p.tg, &mut order, None); used.push(g); if sim.steps > budget { break; } }
            take = used;
        } else { for k in order(take.len()) { let g = take[k]; sim.group(g, [g % dim[0], g / dim[0] % dim[1], g / dim[0] / dim[1]], p.tg, &mut order, None); } }
        ran += sim.steps; for (c, x) in cover.iter_mut().zip(&sim.cover) { *c |= x; } for (k, v) in sim.rep { found.entry(k).or_insert(v); }
        if pass == 0 {
            let (mut w, mut d, mut rel) = (0, 0, 0f64); let mut codes = vec![[0u32; 6]; first.len()]; let mut worst = String::new();
            for b in 0..first.len() { for e in 0..first[b].len() { if sim.wrote[b][e] { w += 1; let (x, y) = (sim.buf[b][e], after[b][e]); if x != y { d += 1; let c = &mut codes[b]; let by = (0..4).map(|i| ((x >> (8 * i)) as u8).abs_diff((y >> (8 * i)) as u8) as u32).max().unwrap(); let ha = (0..2).map(|i| ((x >> (16 * i)) as u16).abs_diff((y >> (16 * i)) as u16) as u32).max().unwrap(); c[0] = c[0].max(by); c[1] = c[1].max(ha); c[2] += 1; c[3] += (by > 1) as u32; c[4] += (ha > 1) as u32; let (fx, fy) = (f32::from_bits(x), f32::from_bits(y)); c[5] += ((fx - fy).abs() > 1e-3 * fx.abs().max(fy.abs())) as u32; let (p, q) = (f32::from_bits(x) as f64, f32::from_bits(y) as f64); let r = (p - q).abs() / p.abs().max(q.abs()).max(1e-30); let r = if r.is_nan() { 9.0 } else { r }; if r > rel { rel = r; worst = format!("buffer {b} word {e}: {p:e} against {q:e}"); } } } } }
            diff = format!("{d} of {w} written words differ from the device's (relative {rel:.1e}{}{worst})", if d > 0 { "; " } else { "" }); for (b, c) in codes.iter().enumerate() { if c[2] > 0 { println!("CODES buffer {b}: {} differ, {} as floats by more than 1e-3; read as bytes at most {} apart ({} words by more than 1), as halves {} ({})", c[2], c[5], c[0], c[3], c[1], c[4]); } } wrote = sim.wrote.clone();
        }
        // RECS=LIST,STRIDE,COUNTER: a list whose slots the threads take from an atomic counter (word 0 of buffer COUNTER). Its order is
        // the threads', so its records are compared as a set: between the orders, and with the device's by their first three words.
        if let Ok(r) = std::env::var("RECS") {
            let v: Vec<usize> = r.split(',').map(|x| x.parse().unwrap()).collect(); let (l, st, c) = (v[0], v[1], v[2]);
            let n = (sim.buf[c][0] as usize).min(sim.buf[l].len() / st);
            let mut set: Vec<Vec<(u32, bool)>> = (0..n).map(|k| (k * st..k * st + st).map(|e| if sim.wrote[l][e] { (sim.buf[l][e], true) } else { (0, false) }).collect()).collect(); set.sort();
            if pass == 0 {
                let m = (after[c][0] as usize).min(after[l].len() / st); let mut dev: BTreeMap<&[u32], Vec<&[u32]>> = BTreeMap::new(); for k in 0..m { let w = &after[l][k * st..k * st + st]; dev.entry(&w[..3]).or_default().push(w); }
                let twice = dev.values().filter(|v| v.len() > 1).count(); let (mut lost, mut worst, mut off) = (0, 0f32, 0);
                for q in &set { let key: Vec<u32> = q[..3].iter().map(|x| x.0).collect(); match dev.get(&key[..]) { None => lost += 1, Some(v) => { let g = v.iter().map(|w| (3..st).filter(|&i| q[i].1).map(|i| { let (x, y) = (f32::from_bits(q[i].0), f32::from_bits(w[i])); if x == y { 0.0 } else { (x - y).abs() / x.abs().max(y.abs()) } }).fold(0f32, f32::max)).fold(f32::INFINITY, f32::min); worst = worst.max(g); off += (g > 1e-4) as u32; } } }
                println!("RECORDS {n} of {} groups; the device wrote {m} ({twice} keys twice); of mine {lost} are not the device's, {off} hold another value by more than 1e-4 (worst {worst:.1e})", take.len());
                sets = set;
            } else { println!("RECORDS {mode}: {}", if set == sets { "the same set" } else { "ANOTHER SET" }); }
            sim.buf[l].clear();
        }
        results.push(sim.buf);
    }
    let _ = wrote;
    let same = results.iter().all(|r| *r == results[0]);
    let cov = cover.iter().filter(|x| **x).count(); let tot: usize = p.code.iter().map(|b| b.len()).sum();
    let bars: Vec<usize> = p.code.iter().flatten().filter(|x| matches!(x.0, I::Barrier(_))).map(|x| x.1).collect();
    println!("{}: {} of {n} groups of {}, {ran} instructions, {cov} of {tot} covered, barriers reached {} of {}; {diff}; orders {}; {} findings", dir.rsplit('/').next().unwrap(), take.len(), p.tg, bars.iter().filter(|&&b| cover[b]).count(), bars.len(), if same { "agree" } else { "DISAGREE" }, found.len());
    println!("COVER {}", cover.iter().enumerate().filter(|x| *x.1).map(|x| x.0.to_string()).collect::<Vec<_>>().join(","));
    println!("TOTAL {tot} {}", bars.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(","));
    for (k, (n, e)) in found.iter().take(12) { println!("  FOUND {n}x {k}  [{e}]"); }
}
fn gcd(a: u32, b: u32) -> u32 { if b == 0 { a } else { gcd(b, a % b) } }
