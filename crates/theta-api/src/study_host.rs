//! theta-api as theta-study's host (`theta_study::host`): the study services build on other operations (through the
//! solve cache) and read the lines of the API's saved and live Monte Carlo hands.

use serde_json::Value;

struct Api;

impl theta_study::host::Host for Api {
    fn call(&self, operation: &str, args: &Value) -> Result<theta_study::Output, String> {
        crate::call(operation, args).map(Into::into)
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
