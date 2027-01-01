//! A file's words read into the struct that knows them. Everything the struct writes has to be there and is read as it was written, or it is an error with
//! the place in it (`target.check_every: …`): a field missing, a misspelled one, a value the struct would take for another. So a struct with a default
//! somewhere, for the calls it is of as well, reads a file no more lightly than one without.

use crate::err;
use crate::error::{through_serde, Error};
use crate::objects::{held, refusal};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};

/// `v` as a `T`, and the names in it that `T` does not know (a struct that denies unknown fields has refused them).
pub fn read<T: DeserializeOwned + Serialize>(v: &Value) -> Result<(T, Vec<String>), Error> {
    let t = part(v)?;
    let mut beyond = vec![];
    same(v, &json!(t), "", &mut beyond)?;
    Ok((t, beyond))
}

/// `v` as a `T` whose own defaults count: a part that a call gives in one of several forms.
pub fn part<T: DeserializeOwned>(v: &Value) -> Result<T, Error> {
    let refused = |v: &Value| held::<T>(v).err().map(|e| e.to_string());
    through_serde(|| held(v)).map_err(|e| said(&place(v, &e.to_string(), &refused), crate::error::in_plain_words(e)))
}

/// The same of an operation's arguments.
pub fn arguments<T: DeserializeOwned>(args: &Value) -> Result<T, Error> {
    part(args).map_err(crate::error::invalid_arguments)
}

/// The same from the body of a request.
pub fn body<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Error> {
    part(&serde_json::from_slice(bytes)?)
}

fn said(at: &str, e: Error) -> Error {
    if at.is_empty() { e } else { e.context(at) }
}

fn under(at: &str, k: &str) -> String {
    if at.is_empty() { k.into() } else { format!("{at}.{k}") }
}

/// `v`, said by a file, against `written`, how its reader writes what it read.
fn same(v: &Value, written: &Value, at: &str, beyond: &mut Vec<String>) -> Result<(), Error> {
    let short = |v: &Value| v.to_string().chars().take(60).collect::<String>();
    match (v, written) {
        (Value::Object(a), Value::Object(b)) => {
            if let Some(k) = b.keys().find(|k| !a.contains_key(*k)) {
                return Err(said(at, err!("missing field `{k}`")));
            }
            a.iter().try_for_each(|(k, x)| match b.get(k) {
                Some(y) => same(x, y, &under(at, k), beyond),
                None => {
                    beyond.push(under(at, k));
                    Ok(())
                }
            })
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => a.iter().zip(b).enumerate().try_for_each(|(i, (x, y))| same(x, y, &format!("{at}[{i}]"), beyond)),
        (Value::Number(a), Value::Number(b)) if a.as_f64() == b.as_f64() => Ok(()),
        _ if v == written => Ok(()),
        _ => Err(said(at, err!("{} is not how this Theta writes it ({})", short(v), short(written)))),
    }
}

/// Where in `v` the error `e` of reading it is: serde says what is wrong, not where. `read`: the error of reading other words.
fn place(v: &Value, e: &str, read: &dyn Fn(&Value) -> Option<String>) -> String {
    // A name that is missing: the object which, given one, is refused otherwise.
    if let Some(name) = e.split("missing field `").nth(1).and_then(|r| r.split('`').next()) {
        let unknown = format!("unknown field `{name}`");
        return lacks(v, name, "", &|w| read(w).is_none_or(|now| now != e && !now.contains(&unknown) && !now.contains("unknown field `\u{1}`"))).unwrap_or_default();
    }
    // A list where an object belongs: itself, none of what is in it.
    if e == refusal(v) {
        return String::new();
    }
    let refused_so = |v: Value| read(&v).as_deref() == Some(e);
    let (inner, step): (&Value, Value) = match v {
        // Of a list, the first element with which the error is this one.
        Value::Array(l) => match (0..l.len()).find(|i| refused_so(l[..=*i].into())) {
            Some(i) => (&l[i], json!(i)),
            None => return String::new(),
        },
        Value::Object(m) => {
            let without = |gone: &[&String]| Value::Object(m.iter().filter(|(k, _)| !gone.contains(k)).map(|(k, x)| (k.clone(), x.clone())).collect());
            // Without what cannot be read the error is another. (So it is without what a reader of several structs looks at before: the last one looked at is it.)
            let mut at: Option<&String> = None;
            for k in m.keys().filter(|k| !refused_so(without(&[k]))) {
                at = at.filter(|b| read(&without(&[b, k])) != read(&without(&[b]))).or(Some(k));
            }
            let Some(k) = at else { return String::new() };
            (&m[k], json!(k))
        }
        _ => return String::new(),
    };
    let inside = place(inner, e, &|x| {
        let mut w = v.clone();
        match step.as_str() {
            Some(k) => w[k] = x.clone(),
            None => w[step.as_u64().unwrap_or(0) as usize] = x.clone(),
        }
        read(&w)
    });
    let step = step.as_str().map_or_else(|| format!("[{step}]"), String::from);
    let dot = if inside.is_empty() || inside.starts_with('[') { "" } else { "." };
    format!("{step}{dot}{inside}")
}

/// The object in `v` that lacks `name`: `changes` says whether other words are refused otherwise.
fn lacks(v: &Value, name: &str, at: &str, changes: &dyn Fn(&Value) -> bool) -> Option<String> {
    let within = |x: &Value, at: String, put: &dyn Fn(&mut Value, Value)| lacks(x, name, &at, &|x| {
        let mut w = v.clone();
        put(&mut w, x.clone());
        changes(&w)
    });
    match v {
        Value::Object(m) => {
            // (A map takes any name: there another one changes the error as well.)
            let with = |k: &str| {
                let mut with = m.clone();
                with.insert(k.into(), Value::Null);
                changes(&Value::Object(with))
            };
            if !m.contains_key(name) && with(name) && !with("\u{1}") {
                return Some(at.into());
            }
            m.iter().find_map(|(k, x)| within(x, under(at, k), &|w, x| w[k.as_str()] = x))
        }
        Value::Array(l) => l.iter().enumerate().find_map(|(i, x)| within(x, format!("{at}[{i}]"), &|w, x| w[i] = x)),
        _ => None,
    }
}

/// For tests: `v` with one thing wrong at a time, and what: each name taken away, and misspelled; each value of another kind, and one that cannot be; in each
/// object a name nobody knows. Of a list its first and its last, and the list without its first.
pub fn each_wrong(v: &Value, tell: &mut dyn FnMut(&str, &str, &Value)) {
    fn walk(v: &Value, at: &str, tell: &mut dyn FnMut(&str, &str, &Value)) {
        let mut odd = |what: &str, x: Value| tell(at, what, &x);
        match v {
            Value::Null => odd("of another kind", json!([["x"]])),
            Value::Bool(_) => odd("of another kind", json!("yes")),
            Value::Number(_) => [("of another kind", json!("7")), ("impossible", json!(-1))].into_iter().for_each(|(what, x)| odd(what, x)),
            Value::String(_) => [("of another kind", json!(7)), ("impossible", json!("zzz"))].into_iter().for_each(|(what, x)| odd(what, x)),
            Value::Array(l) => {
                odd("of another kind", json!("list"));
                if !l.is_empty() {
                    tell(&format!("{at}[0]"), "missing", &json!(l[1..]));
                }
                for i in (0..l.len()).filter(|i| *i == 0 || i + 1 == l.len()) {
                    walk(&l[i], &format!("{at}[{i}]"), &mut |at, what, x| {
                        let mut l = l.clone();
                        l[i] = x.clone();
                        tell(at, what, &Value::Array(l));
                    });
                }
            }
            Value::Object(m) => {
                odd("of another kind", json!(7));
                let mut more = m.clone();
                more.insert("zzz".into(), json!(1));
                tell(&under(at, "zzz"), "unknown", &Value::Object(more));
                for (k, x) in m {
                    let (mut without, inner) = (m.clone(), under(at, k));
                    without.remove(k);
                    tell(&inner, "missing", &Value::Object(without.clone()));
                    without.insert(format!("{k}x"), x.clone());
                    tell(&inner, "misspelled", &Value::Object(without));
                    walk(x, &inner, &mut |at, what, x| {
                        let mut m = m.clone();
                        m.insert(k.clone(), x.clone());
                        tell(at, what, &Value::Object(m));
                    });
                }
            }
        }
    }
    walk(v, "", tell);
}

/// For tests: what `open` lets pass of the words `v` with one thing wrong ([`each_wrong`]), or refuses without the place's name or that of `file`, but for
/// `passed`: beginnings of places (with `: what`, that alone; with `*` for anything between, to the end), and why. Each of those has to be needed; where the why
/// begins with "refused", they are refused all the same, in other words.
pub fn all_refused(v: &Value, file: &str, passed: &[(&str, &str)], open: &mut dyn FnMut(&Value) -> Result<(), Error>) -> Vec<String> {
    let (mut bad, mut used) = (vec![], vec![false; passed.len()]);
    each_wrong(v, &mut |at, what, words| {
        let wrong = match open(words) {
            Ok(()) => "passes".to_string(),
            Err(e) => {
                let e = e.to_string();
                let name = at.rsplit('.').next().unwrap_or(at).split('[').next().unwrap_or(at);
                // (Not in the file's own path: a temporary folder's name has any letter, "x" among them.)
                let said: Vec<&str> = e.split_whitespace().filter(|w| !w.contains(file)).collect();
                if said.join(" ").contains(name) && e.contains(file) {
                    return;
                }
                format!("does not say what or where: {e}")
            }
        };
        let place = format!("{at}: {what}");
        let is = |p: &str| {
            let mut parts = p.split('*');
            let rest = parts.next().and_then(|first| place.strip_prefix(first));
            let rest = parts.fold(rest, |rest, part| rest.and_then(|r| r.split_once(part)).map(|(_, after)| after));
            rest.is_some_and(|r| r.is_empty() || !p.contains('*'))
        };
        match passed.iter().position(|(p, _)| is(p)) {
            Some(i) if wrong == "passes" && passed[i].1.starts_with("refused") => bad.push(format!("{place} passes, and is said to be refused")),
            Some(i) => used[i] = true,
            None => bad.push(format!("{place} {wrong}")),
        }
    });
    bad.extend(passed.iter().zip(used).filter(|(_, used)| !used).map(|((p, _), _)| format!("{p}: on the list, and refused")));
    bad
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Serialize, Deserialize)]
    struct All {
        #[serde(flatten)]
        first: First,
        #[serde(flatten)]
        second: Second,
        list: Vec<Second>,
    }
    #[derive(Serialize, Deserialize)]
    struct First {
        a: u64,
        #[serde(default)]
        b: Option<f64>,
    }
    #[derive(Serialize, Deserialize)]
    struct Second {
        c: u64,
        d: String,
    }

    #[derive(Deserialize)]
    struct Holds {
        #[serde(rename = "many")]
        _many: Vec<Second>,
    }

    #[test]
    fn a_list_is_no_arguments() {
        let list = json!([1, null]);
        assert_eq!(part::<First>(&list).err().unwrap().to_string(), "an object with names is needed, not [1,null]");
        assert_eq!(part::<Second>(&json!({"c": 1, "d": "x", "e": [1]})).err(), None);
        assert!(part::<First>(&json!({"a": 1})).is_ok());
        assert!(body::<First>(b"{\"a\": 1}").is_ok() && body::<First>(b"[1, null]").is_err_and(|e| e.to_string().ends_with("not [1,null]")) && body::<First>(b"{").is_err());
        // Further down, with its place.
        let v = json!({"many": [{"c": 1, "d": "x"}, [2, "y"]]});
        assert_eq!(part::<Holds>(&v).err().unwrap().to_string(), "many[1]: an object with names is needed, not [2,\"y\"]");
    }

    #[test]
    fn what_is_wrong_is_said_with_its_place() {
        let good = json!({"a": 1, "b": null, "c": 2, "d": "x", "list": [{"c": 3, "d": "y"}, {"c": 4, "d": "z"}]});
        assert!(read::<All>(&good).unwrap().1.is_empty());
        let wrong = |put: &dyn Fn(&mut Value)| {
            let mut v = good.clone();
            put(&mut v);
            read::<All>(&v).map(|(_, beyond)| beyond.join(" "))
        };
        let drop_it = |v: &mut Value, k: &str| drop(v.as_object_mut().unwrap().remove(k));
        for (at, put) in [
            ("a: \"1\" is no whole number: write 1", &(|v: &mut Value| v["a"] = json!("1")) as &dyn Fn(&mut Value)),
            ("d: invalid type", &|v| v["d"] = json!(3)),
            ("list[1].c: \"4\" is no whole number: write 4", &|v| v["list"][1]["c"] = json!("4")),
            ("list[1]: missing field `d`", &|v| drop_it(&mut v["list"][1], "d")),
            ("missing field `d`", &|v| drop_it(v, "d")),
            // (serde lets this one go.)
            ("missing field `b`", &|v| drop_it(v, "b")),
        ] {
            let e = wrong(put).unwrap_err();
            assert!(e.to_string().starts_with(at), "{at}: {e}");
        }
        assert_eq!(wrong(&|v| v["list"][0]["new"] = json!(1)).unwrap(), "list[0].new");
        assert_eq!(wrong(&|v| v["b"] = json!(7)).unwrap(), "", "a whole number is one with a point");
    }
}
