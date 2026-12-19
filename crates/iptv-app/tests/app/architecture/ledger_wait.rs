use super::*;

/// Every scenario module waits for the work its steps started
/// (`iptv-test-headless/ledger-wait-modules.tsv` lists the exclusions). Each
/// exclusion is a real test module, or a real test of one, with a reason, and
/// the list only shrinks: `architecture-data/ledger-wait-exclusions.tsv` holds
/// the names, and blessing removes rows, never adds one.
#[test]
fn the_ledger_wait_exclusions_name_real_tests_and_only_shrink() {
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
        assert!(seen.insert(name.to_owned()), "`{name}` is listed twice");
        let (module, scenario) = match name.split_once("::") {
            Some((module, scenario)) => (module, Some(scenario)),
            None => (name, None),
        };
        let files: Vec<_> = [
            tests.join(format!("{module}.rs")),
            tests.join(module).join("mod.rs"),
        ]
        .into_iter()
        .filter(|file| file.exists())
        .collect();
        assert!(
            !files.is_empty(),
            "`{name}`: tests/app has no module `{module}`"
        );
        if let Some(scenario) = scenario {
            let test = scenario.rsplit("::").next().unwrap();
            // A nested module can live in any file (`#[path]`), so look at all of them.
            let found = source_files(&tests).iter().any(|file| {
                std::fs::read_to_string(file)
                    .unwrap()
                    .contains(&format!("fn {test}("))
            });
            assert!(found, "`{name}`: module `{module}` has no test `{test}`");
        }
    }
    let expected: BTreeSet<String> = LEDGER_WAIT_EXCLUSIONS
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    if bless_rows("ledger-wait-exclusions", &expected, &seen, |name| {
        name.clone()
    }) {
        return;
    }
    let added: Vec<_> = seen.difference(&expected).collect();
    assert!(
        added.is_empty(),
        "New ledger wait exclusions (the list only shrinks; make the scenario wait, or park \
         its hold): {added:?}"
    );
    let stale: Vec<_> = expected.difference(&seen).collect();
    assert!(
        stale.is_empty(),
        "Shrink ledger-wait-exclusions.tsv with IPTV_ARCHITECTURE_BLESS=1: {stale:?}"
    );
}

fn source_files(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                found.extend(source_files(&path));
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                found.push(path);
            }
        }
    }
    found
}
