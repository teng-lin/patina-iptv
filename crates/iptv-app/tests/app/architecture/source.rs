use super::*;

pub(super) fn code(path: &Path) -> String {
    without_line_comments(&std::fs::read_to_string(path).unwrap())
}

pub(super) fn app_sources() -> (PathBuf, Vec<PathBuf>) {
    app_sources_at(Path::new(env!("CARGO_MANIFEST_DIR")))
}

/// The `[start, end)` token span of each argument of the call whose `(` is
/// at `open`. Ignore commas within a closure's `|screen, state|` parameters.
pub(super) fn call_arguments(tokens: &[&str], open: usize) -> Vec<(usize, usize)> {
    let mut args = Vec::new();
    let mut depth = 0usize;
    let mut start = open + 1;
    let mut in_params = false;
    for (j, &token) in tokens.iter().enumerate().skip(open) {
        match token {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => {
                depth -= 1;
                if depth == 0 {
                    if start < j {
                        args.push((start, j));
                    }
                    return args;
                }
            }
            "|" if depth == 1 && in_params => in_params = false,
            "|" if depth == 1 && (j == start || tokens[start..j] == ["move"]) => {
                in_params = true;
            }
            "," if depth == 1 && !in_params => {
                args.push((start, j));
                start = j + 1;
            }
            _ => {}
        }
    }
    args
}

/// The index of the token that closes the group opened at `open`.
pub(super) fn group_end(tokens: &[&str], open: usize) -> usize {
    let mut depth = 0usize;
    for (j, &token) in tokens.iter().enumerate().skip(open) {
        match token {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => {
                depth -= 1;
                if depth == 0 {
                    return j;
                }
            }
            _ => {}
        }
    }
    tokens.len()
}

/// A `fn` item in a test source.
pub(super) struct FnItem<'a> {
    pub(super) name: &'a str,
    /// Its parameters' names (`self` for a receiver).
    pub(super) params: Vec<&'a str>,
    /// Its body's token span, braces excluded.
    pub(super) body: (usize, usize),
}

pub(super) fn fn_items<'a>(tokens: &[&'a str]) -> Vec<FnItem<'a>> {
    let mut items = Vec::new();
    for i in 0..tokens.len().saturating_sub(2) {
        if tokens[i] != "fn" || !tokens[i + 1].chars().next().is_some_and(is_word) {
            continue;
        }
        let mut j = i + 2;
        if tokens.get(j) == Some(&"<") {
            // Generics; `->` inside (`F: Fn(&Screen) -> bool`) closes none.
            let mut depth = 0usize;
            while j < tokens.len() {
                match tokens[j] {
                    "<" => depth += 1,
                    ">" if tokens[j - 1] != "-" => {
                        depth -= 1;
                        if depth == 0 {
                            j += 1;
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
        }
        if tokens.get(j) != Some(&"(") {
            continue;
        }
        let params = call_arguments(tokens, j)
            .into_iter()
            .map(|(start, end)| {
                tokens[start..end]
                    .iter()
                    .copied()
                    .take_while(|&tok| tok != ":")
                    .find(|&tok| {
                        tok != "mut" && tok != "ref" && tok.chars().next().is_some_and(is_word)
                    })
                    .unwrap_or("_")
            })
            .collect();
        let mut k = group_end(tokens, j) + 1;
        while k < tokens.len() && tokens[k] != "{" && tokens[k] != ";" {
            k += 1;
        }
        if tokens.get(k) != Some(&"{") {
            continue;
        }
        items.push(FnItem {
            name: tokens[i + 1],
            params,
            body: (k + 1, group_end(tokens, k)),
        });
    }
    items
}
