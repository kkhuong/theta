//! theta-api as theta-study's host (`theta_study::host`): the study services solve on the API's postflop
//! sessions (open spots under the resource manager) and build on other operations.

use crate::Output;
use serde_json::Value;

struct Api;

impl theta_study::host::Host for Api {
    fn call(&self, operation: &str, args: &Value) -> Result<theta_study::Output, String> {
        crate::call(operation, args).map(Into::into)
    }

    fn postflop(&self, operation: &str, args: &Value) -> Result<theta_study::Output, String> {
        let out: Output = match operation {
            "postflop_solve" => crate::postflop::solve(args)?,
            "postflop_node" => crate::postflop::node(args)?,
            "postflop_close" => crate::postflop::close(args)?,
            "villain_model" => {
                let handle = args["handle"].as_str().ok_or("villain_model: handle")?;
                let json = crate::postflop::as_model::for_report(
                    handle,
                    &args["villain_model"],
                    args["accuracy"].as_f64().unwrap_or(0.5),
                    args["max_iterations"].as_u64().unwrap_or(0),
                )?;
                Output { json, text: String::new() }
            }
            other => return Err(format!("theta-study asked theta-api for an unknown postflop operation \"{other}\"")),
        };
        Ok(out.into())
    }

    fn preflop_line(&self, file: &str, node: &str, action: Option<usize>) -> Result<theta_study::host::PreflopLine, String> {
        crate::bunching::line_steps(file, node, action)
    }
}

/// Installs theta-api as theta-study's host (once; every call does it first).
pub(crate) fn install() {
    static API: Api = Api;
    theta_study::host::install(&API);
}
