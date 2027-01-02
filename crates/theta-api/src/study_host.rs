//! theta-api as theta-study's host (`theta_study::host`): the study services build on other operations (through the
//! solve cache) and read the lines of the API's saved and live Monte Carlo hands.

use serde_json::Value;
use theta_runtime::error::{Context, Error};

struct Api;

impl theta_study::host::Host for Api {
    fn call(&self, operation: &str, args: &Value) -> Result<theta_study::Output, String> {
        crate::call(operation, args).map(Into::into)
    }

    fn check(&self, operation: &str, args: &Value) -> Result<(), Error> {
        let args = &crate::cache::without_the_callers_words(&*crate::door::enter(operation, args)?);
        match operation {
            "postflop_solve" => theta_study::spots::check(args),
            "postflop_report" => {
                let spot = theta_study::postflop::first_spot(args)?;
                self.check("postflop_solve", &spot).context("spot")
            }
            "nash" => crate::nash::check(args),
            other => Err(theta_runtime::err!("{other} cannot be put off")),
        }
    }

    fn preflop_line(&self, file: &str, node: &str, action: Option<usize>) -> Result<theta_study::host::PreflopLine, String> {
        crate::bunching::line_steps(file, node, action)
    }

    fn cached(&self, operation: &str, args: &Value) -> bool {
        crate::cache::Cache::from_env().is_some_and(|c| c.has(operation, args))
    }

    fn pin(&self, operation: &str, args: &Value, pack: &str) -> Result<(), String> {
        crate::cache::Cache::from_env().ok_or("the solve cache is off (THETA_CACHE)")?.pin(operation, args, pack)
    }

    fn unpin(&self, pack: &str) -> usize {
        crate::cache::Cache::from_env().map_or(0, |c| c.unpin(pack))
    }

    fn pinned(&self) -> Value {
        crate::cache::Cache::from_env().map_or(Value::Array(Vec::new()), |c| c.pinned().into())
    }
}

/// Installs theta-api as theta-study's host (once; every call does it first).
pub(crate) fn install() {
    static API: Api = Api;
    theta_study::host::install(&API);
    // The tuning file's fingerprint also names this build's GPU features and the GPU adapter and driver.
    theta_preflop::tuning::set_fingerprint_extra(crate::tune::fingerprint_extra);
    // A postflop solve's auto asks for a background measurement of a class the tuning file lacks.
    theta_preflop::tuning::set_background_starter(crate::tune::start_background_fill);
}
