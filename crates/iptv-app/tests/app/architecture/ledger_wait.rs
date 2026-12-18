use super::*;

/// The modules whose steps wait for the work they started
/// (`iptv-test-headless/ledger-wait-modules.tsv`) are real test modules, and
/// each excluded scenario is a real test of one with a reason.
#[test]
fn the_ledger_wait_list_names_real_modules_and_scenarios() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let list =
        std::fs::read_to_string(manifest.join("../iptv-test-headless/ledger-wait-modules.tsv"))
            .unwrap();
    let tests = manifest.join("tests/app");
    let mut seen = BTreeSet::new();
    for line in list
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
    {
        let (name, why) = line
            .split_once('\t')
            .unwrap_or_else(|| panic!("`{line}`: a name, a tab, and why"));
        assert!(!why.trim().is_empty(), "`{name}` says why");
        assert!(seen.insert(name), "`{name}` is listed twice");
        let (module, scenario) = match name.split_once("::") {
            Some((module, scenario)) => (module, Some(scenario)),
            None => (name, None),
        };
        let file = [
            tests.join(format!("{module}.rs")),
            tests.join(module).join("mod.rs"),
        ]
        .into_iter()
        .find(|file| file.exists())
        .unwrap_or_else(|| panic!("`{name}`: tests/app has no module `{module}`"));
        if let Some(scenario) = scenario {
            assert!(
                seen.contains(module),
                "`{name}` excludes a scenario of `{module}`, which must be listed first"
            );
            let source = std::fs::read_to_string(&file).unwrap();
            assert!(
                source.contains(&format!("fn {scenario}(")),
                "`{name}`: {} has no test `{scenario}`",
                file.display()
            );
        }
    }
}
