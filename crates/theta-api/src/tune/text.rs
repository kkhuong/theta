//! The calibration as text: the table of a run and `theta tune --show`. (Moved out of tune.rs, 2026-12-25, unchanged.)

use super::label;
use serde_json::Value;
use theta_preflop::tuning;

pub(super) fn table_text(doc: &Value) -> String {
    let mut out = format!(
        "theta tune ({} profile, {:.1} s) on {} ({} cores{}), {}\n",
        doc["profile"].as_str().unwrap_or("?"),
        doc["seconds"].as_f64().unwrap_or(0.0),
        doc["fingerprint"]["cpu"].as_str().unwrap_or("?"),
        doc["fingerprint"]["cores"],
        doc["fingerprint"]["performance_cores"].as_u64().map_or(String::new(), |p| format!(", {p} performance")),
        match (doc["fingerprint"]["gpu"].as_str(), doc["fingerprint"]["gpu_note"].as_str()) {
            (Some(g), None) => g.to_string(),
            (Some(g), Some(why)) => format!("{g}; no GPU path: {why}"),
            (None, why) => format!("no GPU path ({})", why.unwrap_or("none")),
        },
    );
    for (name, k) in doc["knobs"].as_object().into_iter().flatten() {
        if let Some(classes) = k["classes"].as_object() {
            out.push_str(&format!("{name}:\n"));
            for (class, c) in classes {
                match c.get("error") {
                    Some(e) => out.push_str(&format!("  {class:<24} not measured: {e}\n")),
                    None if c.get("paths").is_none() => out.push_str(&format!("  {class:<24} {}\n", c["note"].as_str().unwrap_or("not measured"))),
                    None => {
                        let choice = tuning::TunedDevice::parse(&c["choice"]).map_or("?".to_string(), |d| match d {
                            tuning::TunedDevice::Both(x) => format!("both {x:.1}"),
                            d => d.name().to_string(),
                        });
                        let paths: Vec<String> = c["paths"].as_object().into_iter().flatten().map(|(n, p)| {
                            let flag = if p["converged"] == false { " (target not reached)" } else if p["agrees"] == false { " (differs)" } else { "" };
                            format!("{n} {} ms ±{:.0}%{flag}", p["median_ms"], p["noise"].as_f64().unwrap_or(0.0) * 100.0)
                        }).collect();
                        out.push_str(&format!(
                            "  {class:<26} {choice:<8} margin {:>+5.1}%{}  [{}]\n",
                            c["margin"].as_f64().unwrap_or(0.0) * 100.0,
                            if c["low_confidence"] == true { " (low confidence)" } else { "" },
                            paths.join(", ")
                        ));
                    }
                }
            }
            if classes.is_empty() {
                out.push_str(&format!("  {}\n", k["note"].as_str().unwrap_or("not measured")));
            }
            continue;
        }
        if k.get("both_ms").is_some() {
            out.push_str(&format!(
                "{name:<18} flop {} (CPU worker alone {} ms, with a GPU worker {} ms, x{}{})\n",
                k["value"]["flop"].as_str().unwrap_or("?"),
                k["cpu_ms"],
                k["both_ms"],
                k["speedup"],
                if k["agrees"] == true { "" } else { ", answers differ" }
            ));
            continue;
        }
        if k["value"].is_null() || k["candidates"].is_null() {
            out.push_str(&format!("{name:<18} default ({})\n", k["note"].as_str().unwrap_or("not measured")));
            continue;
        }
        let cands: Vec<String> = k["candidates"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(c, r)| format!("{c}: {} ms{}", r["median_ms"], if r["agrees"] == true { "" } else { " (differs)" }))
            .collect();
        out.push_str(&format!("{name:<18} {:<6} x{:<6} [{}]\n", label(&k["value"]), k["speedup"], cands.join(", ")));
    }
    if let Some(h) = doc.get("device_holdout").filter(|h| h.is_object()) {
        if h["spots"].as_array().is_none_or(|a| a.is_empty()) {
            out.push_str("device holdout: none measured (the device measurements' time was used up)\n");
        } else {
            out.push_str(&format!("device holdout: max regret {:.1}%, mean {:.1}%\n", h["max_regret"].as_f64().unwrap_or(f64::NAN) * 100.0, h["mean_regret"].as_f64().unwrap_or(f64::NAN) * 100.0));
        }
        for r in h["spots"].as_array().into_iter().flatten() {
            out.push_str(&format!("  {:<12} {:<26} table {:<8} fastest {:<8} regret {:.1}%\n", r["board"].as_str().unwrap_or("?"), r["class"].as_str().unwrap_or("?"),
                r["table_choice"].as_str().unwrap_or("?"), r["fastest"].as_str().unwrap_or("?"), r["regret"].as_f64().unwrap_or(f64::NAN) * 100.0));
        }
    }
    if doc["confidence"] == "low" {
        out.push_str("confidence: low (measured on a busy or throttled machine; theta tune on a quiet one measures again)\n");
    }
    if let Some(sp) = doc["speeds"].as_object() {
        for (k, v) in sp {
            out.push_str(&format!("speed {k}: {:.3}\n", v.as_f64().unwrap_or(0.0)));
        }
    }
    out
}

pub(super) fn show_text(shown: &Value) -> String {
    let mut out = format!("tuning file: {} ({})\n", shown["file"].as_str().unwrap_or("none"), shown["state"].as_str().unwrap_or("?"));
    if !shown["tuned_at"].is_null() {
        out.push_str(&format!("tuned at {} (Unix time), profile {}, {} s\n", shown["tuned_at"], shown["profile"], shown["seconds"]));
    }
    let fp = &shown["fingerprint"];
    out.push_str(&format!(
        "machine: {}, {} cores ({} performance), {} GB, {} {}, GPU {}; theta {}\n",
        fp["cpu"].as_str().unwrap_or("?"),
        fp["cores"],
        fp["performance_cores"],
        fp["memory_gb"],
        fp["os"].as_str().unwrap_or("?"),
        fp["arch"].as_str().unwrap_or("?"),
        fp["gpu"].as_str().unwrap_or("-"),
        fp["theta_version"].as_str().unwrap_or("?")
    ));
    for (name, k) in shown["knobs"].as_object().into_iter().flatten() {
        let v = match &k["value"] {
            Value::Object(m) => m.iter().map(|(c, d)| format!("{c}={}", d.as_str().map_or_else(|| d.to_string(), str::to_string))).collect::<Vec<_>>().join(" "),
            other => label(other),
        };
        let speed = k["tuned"]["speedup"].as_f64().map_or(String::new(), |x| format!(", x{x} vs default"));
        out.push_str(&format!("{name:<18} {v} ({}{speed})\n", k["source"].as_str().unwrap_or("?")));
    }
    let busy: Vec<&str> = shown["knobs"]["device"]["tuned"]["classes"].as_object().into_iter().flatten().filter(|(_, c)| c["low_confidence"] == true).map(|(k, _)| k.as_str()).collect();
    if !busy.is_empty() {
        out.push_str(&format!("device classes measured on a busy or throttled machine ({}; used, but less sure: run theta tune again when it is quiet): {}\n", busy.len(), busy.join(" ")));
    }
    if let Some(sp) = shown["speeds"].as_object() {
        for (k, v) in sp {
            out.push_str(&format!("speed {k}: {:.3}\n", v.as_f64().unwrap_or(0.0)));
        }
    }
    let l = &shown["limits"];
    if l.is_object() {
        let mb = |v: &Value| v.as_u64().map_or("-".to_string(), |x| format!("{x} MB"));
        out.push_str(&format!(
            "limits now: {} threads, memory limit {}, available {}, load {} on {} cores{}; a calibration uses at most {} threads\n",
            l["threads"],
            mb(&l["memory_limit_mb"]),
            mb(&l["available_memory_mb"]),
            l["load_1m"].as_f64().map_or("-".to_string(), |x| format!("{x:.2}")),
            l["cores"],
            if l["busy"] == true { " (busy: a calibration repeats less and keeps to its time)" } else { "" },
            l["tune_threads"]
        ));
    }
    let g = &shown["gpu"];
    if g.is_object() {
        let line = match (g["usable"] == true, g["why_unused"].as_str()) {
            (true, _) => format!("in use: {}", g["adapter"].as_str().unwrap_or("?")),
            (false, Some(why)) => why.to_string(),
            (false, None) => "none found".to_string(),
        };
        // "machine:" marks the line as a machine reading (the CLI goldens mask it).
        out.push_str(&format!("gpu (machine: {line})\n"));
    }
    let classes = &shown["device_classes"];
    let missing: Vec<&str> = classes["not_measured"].as_array().into_iter().flatten().filter_map(|c| c["class"].as_str()).collect();
    if !missing.is_empty() {
        out.push_str(&format!("device classes not measured on this machine ({}; each such solve says so in run.device_note): {}\n", missing.len(), missing.join(" ")));
    }
    out.push_str(&format!("device classes no profile measures, with the reasons: {} (--json, docs/DEVICES.md)\n", classes["never"].as_array().map_or(0, Vec::len)));
    out.push_str("not tuned (they change answers): ");
    out.push_str(&tuning::EXCLUDED.iter().map(|(n, _)| *n).collect::<Vec<_>>().join("; "));
    out
}
