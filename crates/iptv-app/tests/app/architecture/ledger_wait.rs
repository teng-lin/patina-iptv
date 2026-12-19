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
        if let Err(why) = row_names_a_test(&tests, name) {
            panic!("`{name}`: {why}");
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

/// Whether the row `name` (a module, or `module::path::test`) names a real
/// module of `tests` and, for a test, a `fn` in that module's own files: the
/// module file, its directory, and the files it includes with `#[path]`.
fn row_names_a_test(tests: &Path, name: &str) -> Result<(), String> {
    let (module, scenario) = match name.split_once("::") {
        Some((module, scenario)) => (module, Some(scenario)),
        None => (name, None),
    };
    let files = module_files(tests, module);
    if files.is_empty() {
        return Err(format!("tests/app has no module `{module}`"));
    }
    if let Some(scenario) = scenario {
        let test = scenario.rsplit("::").next().unwrap();
        let found = files.iter().any(|file| {
            std::fs::read_to_string(file)
                .unwrap()
                .contains(&format!("fn {test}("))
        });
        if !found {
            return Err(format!("module `{module}` has no test `{test}`"));
        }
    }
    Ok(())
}

/// The module's file (`module.rs` or `module/mod.rs`), every file under its
/// directory, and the files those include through `#[path = "..."]`
/// (relative to the including file's directory), transitively.
fn module_files(tests: &Path, module: &str) -> Vec<std::path::PathBuf> {
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    for file in [
        tests.join(format!("{module}.rs")),
        tests.join(module).join("mod.rs"),
    ] {
        if file.exists() {
            files.push(file);
        }
    }
    if files.is_empty() {
        return files;
    }
    files.extend(source_files(&tests.join(module)));
    files.sort();
    files.dedup();
    let mut at = 0;
    while at < files.len() {
        let file = files[at].clone();
        at += 1;
        let text = std::fs::read_to_string(&file).unwrap();
        for line in text.lines() {
            let Some(rest) = line.trim().strip_prefix("#[path = \"") else {
                continue;
            };
            let Some((relative, _)) = rest.split_once('"') else {
                continue;
            };
            let included = file.parent().unwrap().join(relative);
            if included.exists() && !files.contains(&included) {
                files.push(included);
            }
        }
    }
    files
}

#[test]
fn a_row_names_a_test_of_its_own_module_only() {
    let dir = tempfile::tempdir().unwrap();
    let tests = dir.path();
    std::fs::write(
        tests.join("alpha.rs"),
        "#[path = \"alpha_extra.rs\"]\nmod extra;\nfn in_alpha() {}\n",
    )
    .unwrap();
    std::fs::write(tests.join("alpha_extra.rs"), "fn in_alpha_extra() {}\n").unwrap();
    std::fs::write(tests.join("beta.rs"), "fn in_beta() {}\n").unwrap();
    assert_eq!(row_names_a_test(tests, "alpha"), Ok(()));
    assert_eq!(row_names_a_test(tests, "alpha::in_alpha"), Ok(()));
    // A `#[path]` file belongs to the module that includes it.
    assert_eq!(
        row_names_a_test(tests, "alpha::extra::in_alpha_extra"),
        Ok(())
    );
    // A test that exists only in another module is not this module's.
    assert!(row_names_a_test(tests, "alpha::in_beta").is_err());
    assert!(row_names_a_test(tests, "gamma").is_err());
}
