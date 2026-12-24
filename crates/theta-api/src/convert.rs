//! `convert`: a saved hand from HRC's `.hrcz` (or viewer `.hrcv`) to theta's `.theta` and back
//! (theta_save::native). The output's extension decides the format: `.theta` (or none) is
//! theta's, anything else HRC's.

use crate::Output;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConvertArgs {
    input: String,
    output: String,
    /// `f32` (default): every number as the .hrcz has it; `strategy16`: each bucket's average
    /// strategy in 16 bits, for viewing.
    #[serde(default)]
    precision: Option<String>,
    /// zstd level of the chunks (1 to 22, default 3).
    #[serde(default)]
    level: Option<i32>,
    #[serde(default)]
    threads: Option<u64>,
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "input": {"type": "string", "description": "A saved hand: .hrcz, .hrcv or .theta (told apart by content)."},
            "output": {"type": "string", "description": "The file to write: .theta (or no extension) for theta's format, .hrcz for HRC's."},
            "precision": {"type": "string", "enum": ["f32", "strategy16"], "description": "For .theta: f32 (default) keeps every number of the .hrcz, lossless and solvable further; strategy16 keeps each bucket's average strategy in 16 bits, for viewing (several times smaller; cannot be converted back to .hrcz)."},
            "level": {"type": "integer", "minimum": 1, "maximum": 22, "description": "For .theta: zstd level of the node chunks (default 3; higher is smaller and slower to write, as fast to read)."},
            "threads": {"type": "integer", "minimum": 0, "description": "Threads for compressing and decompressing chunks; 0 = THETA_THREADS or every core."}
        },
        "required": ["input", "output"],
        "additionalProperties": false
    })
}

pub fn run(a: ConvertArgs) -> Result<Output, String> {
    let mut options = theta_save::native::Options::default();
    if let Some(p) = &a.precision {
        options.precision = theta_save::native::Precision::parse(p)?;
    }
    if let Some(level) = a.level {
        options.level = level.clamp(1, 22);
    }
    // The chunks are compressed and read side by side (rayon): on `threads` of them (0: THETA_THREADS or every core).
    let threads = theta_preflop::resources::resolve_threads(a.threads.unwrap_or(0) as usize);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().map_err(|e| e.to_string())?;
    let value = pool.install(|| theta_hrc::files::convert(&a.input, &a.output, options))?;
    let mb = |k: &str| value[k].as_u64().unwrap_or(0) as f64 / 1e6;
    let text = format!(
        "{} ({:.1} MB) -> {} ({:.1} MB, {} {}): {} nodes; read {} ms, wrote {} ms",
        a.input,
        mb("input_bytes"),
        a.output,
        mb("output_bytes"),
        value["format"].as_str().unwrap_or(""),
        value["precision"].as_str().unwrap_or(""),
        value["nodes"],
        value["read_ms"],
        value["write_ms"]
    );
    Ok(Output { json: value, text })
}
