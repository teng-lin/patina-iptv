# Shared setup after changing to the repository root.
cli="${NSH_CLI:-../nsh-patina/target/release/nsh}"
if [ "$(uname)" = Linux ]; then
    lib="${PATINA_MPV_LIB:-$PWD/target/mpv-runtime-linux/lib}"
    test -f "$lib/libmpv.so.2"
    export LD_LIBRARY_PATH="$lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
fi
app_binary() {
    python3 -c 'import json,sys;print(next(x["executable"] for x in map(json.loads,sys.stdin) if x.get("executable") and x["target"]["name"]=="app" and "test" in x["target"]["kind"]))' <target/mixed/build.jsonl
}
