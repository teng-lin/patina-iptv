//! Independent sensitivity check for the historical token scanner.
//! Only path calls are counted. This does not infer receiver types or expand macros.
mod inspect;

fn main() -> std::io::Result<()> {
    let src = std::env::args_os().nth(1).expect("expected iptv-app/src");
    for ((caller, target, module, path), count) in inspect::scan(src.as_ref())? {
        println!("{caller}\t{target}\t{module}\t{path}\t{count}");
    }
    Ok(())
}
