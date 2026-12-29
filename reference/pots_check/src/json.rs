//! A small JSON reader (std only).
#[derive(Debug, Clone)]
pub enum J { Null, Bool(bool), Num(f64), Str(String), Arr(Vec<J>), Obj(Vec<(String, J)>) }
static NULL: J = J::Null;
impl J {
    pub fn get(&self, k: &str) -> &J {
        if let J::Obj(v) = self { for (n, x) in v { if n == k { return x; } } }
        &NULL
    }
    pub fn arr(&self) -> &[J] { if let J::Arr(v) = self { v } else { &[] } }
    pub fn obj(&self) -> &[(String, J)] { if let J::Obj(v) = self { v } else { &[] } }
    pub fn num(&self) -> Option<f64> { match self { J::Num(x) => Some(*x), J::Str(s) => s.parse().ok(), _ => None } }
    pub fn f(&self, d: f64) -> f64 { self.num().unwrap_or(d) }
    pub fn str(&self) -> &str { if let J::Str(s) = self { s } else { "" } }
    pub fn is_null(&self) -> bool { matches!(self, J::Null) }
    pub fn nums(&self) -> Vec<f64> { self.arr().iter().map(|x| x.f(f64::NAN)).collect() }
    pub fn text(&self) -> String {
        match self {
            J::Null => "null".into(), J::Bool(b) => b.to_string(), J::Num(x) => format!("{x}"), J::Str(s) => format!("{s:?}"),
            J::Arr(v) => format!("[{}]", v.iter().map(|x| x.text()).collect::<Vec<_>>().join(",")),
            J::Obj(v) => format!("{{{}}}", v.iter().map(|(k, x)| format!("{k:?}:{}", x.text())).collect::<Vec<_>>().join(",")),
        }
    }
    pub fn set(&mut self, k: &str, x: J) {
        if let J::Obj(v) = self { v.retain(|(n, _)| n != k); v.push((k.into(), x)); }
    }
}
pub fn parse(s: &str) -> J { let b = s.as_bytes(); let mut i = 0; value(b, &mut i) }
fn ws(b: &[u8], i: &mut usize) { while *i < b.len() && b[*i].is_ascii_whitespace() { *i += 1; } }
fn string(b: &[u8], i: &mut usize) -> String {
    *i += 1; let mut o = Vec::new();
    while b[*i] != b'"' {
        if b[*i] == b'\\' {
            *i += 1;
            match b[*i] { b'n' => o.push(b'\n'), b't' => o.push(b'\t'), b'u' => { *i += 4; o.push(b'?') } c => o.push(c) }
        } else { o.push(b[*i]); }
        *i += 1;
    }
    *i += 1; String::from_utf8_lossy(&o).into_owned()
}
fn value(b: &[u8], i: &mut usize) -> J {
    ws(b, i);
    if *i >= b.len() { return J::Null; }
    match b[*i] {
        b'{' => { *i += 1; let mut v = vec![]; loop { ws(b, i); if b[*i] == b'}' { *i += 1; return J::Obj(v); } if b[*i] == b',' { *i += 1; continue; }
            let k = string(b, i); ws(b, i); assert!(b[*i] == b':', "json"); *i += 1; v.push((k, value(b, i))); } }
        b'[' => { *i += 1; let mut v = vec![]; loop { ws(b, i); if b[*i] == b']' { *i += 1; return J::Arr(v); } if b[*i] == b',' { *i += 1; continue; } v.push(value(b, i)); } }
        b'"' => J::Str(string(b, i)),
        b't' => { *i += 4; J::Bool(true) } b'f' => { *i += 5; J::Bool(false) } b'n' => { *i += 4; J::Null }
        _ => { let s = *i; while *i < b.len() && !b",]} \n\r\t".contains(&b[*i]) { *i += 1; }
            J::Num(std::str::from_utf8(&b[s..*i]).unwrap().parse().expect("json number")) }
    }
}
