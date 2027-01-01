//! A test that changes what the whole program has in common.

/// Whether this is the program of the test `name` alone. If not, runs the test in one, with what `more` adds: a setting, the rules (HRC's or Theta's own) and the cache
/// are the whole program's, and the other tests of the file run beside it.
pub fn alone(name: &str, more: impl FnOnce(&mut std::process::Command)) -> bool {
    const NAME: &str = "THETA_TEST_ALONE";
    if std::env::var_os(NAME).is_some_and(|n| n == name) {
        return true;
    }
    let mut c = std::process::Command::new(std::env::current_exe().unwrap());
    more(c.args(["--exact", name, "--nocapture"]).env(NAME, name));
    let out = c.output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && said.contains("1 passed"),
        "{said}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    false
}
