//! Replays the lines of `re/harness/src/.../EtaHarness.java` (one step of
//! HRC's convergence tracker and progress listener each) with
//! [`theta_preflop::mc::TimeLeft`], which gets the same inputs: the time, the
//! number of deals and, where HRC made an estimate, the indicator.
//! Everything else must come out equal: the samples kept, the speed, the
//! progress bar, the time of arrival and the status line.
//!
//! A step during which HRC's clock ticked cannot be reproduced exactly (see
//! the harness); it is not compared, and the port continues from HRC's state.

use serde_json::Value;
use theta_preflop::mc::progress::Sample;
use theta_preflop::mc::TimeLeft;

fn double(v: &Value) -> f64 {
    f64::from_bits(v.as_str().expect("bits").parse::<i64>().expect("a long") as u64)
}

fn sample(v: &Value) -> Sample {
    Sample {
        index: v[0].as_i64().unwrap() as i32,
        time_ms: v[1].as_i64().unwrap(),
        deals: v[2].as_i64().unwrap(),
        ci: double(&v[3]),
    }
}

/// HRC's state after a step.
fn state(step: &Value) -> TimeLeft {
    TimeLeft {
        samples: step["samples"]
            .as_array()
            .unwrap()
            .iter()
            .map(sample)
            .collect(),
        first: (!step["first"].is_null()).then(|| sample(&step["first"])),
        ci: double(&step["ci"]),
        rate: double(&step["rate"]),
        last_update_ms: step["last_update"].as_i64().unwrap(),
        eta_ms: step["eta"].as_i64().unwrap(),
        worked: step["worked"].as_i64().unwrap() as i32,
    }
}

/// Bit for bit: a speed that is not a number equals itself here.
fn same(a: &TimeLeft, b: &TimeLeft) -> bool {
    let bits = |s: &Sample| (s.index, s.time_ms, s.deals, s.ci.to_bits());
    a.samples.iter().map(bits).eq(b.samples.iter().map(bits))
        && a.first.as_ref().map(bits) == b.first.as_ref().map(bits)
        && a.ci.to_bits() == b.ci.to_bits()
        && a.rate.to_bits() == b.rate.to_bits()
        && a.last_update_ms == b.last_update_ms
        && a.eta_ms == b.eta_ms
        && a.worked == b.worked
}

/// What [`replay`] found.
#[derive(Debug, Default)]
pub struct Replayed {
    pub compared: u32,
    pub equal: u32,
    /// Steps that are not comparable because HRC's clock ticked.
    pub ticks: u32,
    /// Compared steps of a sequence in which the port took over HRC's state after such a step.
    pub resumed: u32,
    pub estimates: u32,
    /// Looks at the indicator that were not due.
    pub waits: u32,
    pub with_eta: u32,
    /// How often the status line ended in no ETA, `<1min`, minutes, hours.
    pub texts: std::collections::BTreeMap<&'static str, u32>,
    pub differences: Vec<String>,
}

pub fn replay(lines: impl Iterator<Item = String>) -> Replayed {
    let mut out = Replayed::default();
    let mut ours = TimeLeft::new(1);
    let mut sequence = -1;
    // Whether `ours` was computed by the port alone since the start of the sequence.
    let mut own = true;
    for line in lines {
        if !line.starts_with('{') {
            continue;
        }
        let step: Value = serde_json::from_str(&line).expect("JSON");
        let (now, dt) = (step["now"].as_i64().unwrap(), step["dt"].as_i64().unwrap());
        let (deals, start) = (
            step["deals"].as_i64().unwrap(),
            step["start"].as_i64().unwrap(),
        );
        let target = double(&step["target"]);
        if step["seq"].as_i64().unwrap() != sequence {
            sequence = step["seq"].as_i64().unwrap();
            // `mq` is created when the run starts; the harness has aged it once since.
            ours = TimeLeft::new(start);
            own = true;
        } else {
            // Time has passed: the harness moved every stored time back.
            for s in ours.samples.iter_mut().chain(ours.first.iter_mut()) {
                s.time_ms -= dt;
            }
            ours.last_update_ms -= dt;
            if ours.eta_ms > 0 {
                ours.eta_ms -= dt;
            }
        }
        let theirs = state(&step);
        if step["ran"].as_bool().unwrap() {
            // HRC made an estimate if its last sample is a new one.
            let last = |t: &TimeLeft| t.samples.back().map(|s| s.index);
            let estimate = (last(&theirs) != last(&ours)).then_some(theirs.ci);
            out.estimates += u32::from(estimate.is_some());
            ours.update(target, now, deals, estimate);
        } else {
            out.waits += 1;
        }
        if step["tick"].as_bool().unwrap() {
            out.ticks += 1;
            ours = theirs;
            own = false;
            continue;
        }
        out.compared += 1;
        out.resumed += u32::from(!own);
        let status = ours.status(now, deals, start);
        let kind = match status.rsplit("ETA: ").next() {
            _ if !status.contains("ETA: ") => "none",
            Some("<1min") => "<1min",
            Some(t) if t.ends_with("min") => "minutes",
            _ => "hours",
        };
        if same(&ours, &theirs) && Some(status.as_str()) == step["status"].as_str() {
            out.equal += 1;
        } else {
            out.differences.push(format!(
                "seq {sequence} step {}: port {ours:?} \"{status}\"; HRC {line}",
                step["step"]
            ));
            ours = theirs;
            own = false;
        }
        out.with_eta += u32::from(ours.eta_ms > 0);
        *out.texts.entry(kind).or_default() += 1;
    }
    out
}
