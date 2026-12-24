# Build your own guide from nothing: instructions for a coding agent

You are helping someone who knows nothing about Patina, NSH or TypeScript.
Run the commands yourself, explain each step in one plain sentence, and stop at the first error
with the exact message. Linux (Ubuntu/Debian or Arch) or macOS. Windows is not covered here.

Rules: use made-up channel listings only. Never ask for, read or use the person's provider details
or their Patina profile. Do not push, publish or install anything into their real Patina.

## 0. Check tools
`git`, `curl`, `tar`, `python3` (3.10 or newer), `bash`.
If one is missing, tell the person how to install it and wait. macOS also needs Xcode Command Line Tools.
No Rust is needed. Allow about 2 GB of free disk.

## 1. Download
Until 0.3.0 is merged to the default branch, clone `develop/0.3.0`.

    mkdir -p ~/patina-guide/work && cd ~/patina-guide
    git clone -b develop/0.3.0 https://github.com/teng-lin/patina-iptv.git

## 2. Download NSH 0.9.0 (the framework's command line, from its official releases)
Use exactly 0.9.0: it is built from the commit in `nsh.rev`. A newer release does not work with this design tool.

    cd ~/patina-guide
    case "$(uname -s)-$(uname -m)" in
      Linux-x86_64) N=linux-x86_64 H=d6fd87bed647299bafbe81da9b1f5d65a035e4c8af420a237c285cbd632cd200;;
      Linux-aarch64) N=linux-arm64 H=5b9b3d87e7d710413bea63b3a50f16906da379d2f5180a9031a9e422ae5445a0;;
      Darwin-arm64) N=macos-arm64 H=eed54ce5bdcafee33fcc99d63203b5bfcae478cb805c72df35c8b65aa27a9913;;
      Darwin-x86_64) N=macos-x86_64 H=e27d99b9fc0570549ad4589099aa2162baebabd48396e5487ceb6a462c3ee061;;
    esac
    curl -fsSLO "https://github.com/longbridge/nsh/releases/download/v0.9.0/nsh-$N.tar.gz"
    if command -v sha256sum >/dev/null; then S=sha256sum; else S="shasum -a 256"; fi
    echo "$H  nsh-$N.tar.gz" | $S -c -
    tar -xzf "nsh-$N.tar.gz"
    ~/patina-guide/nsh/bin/nsh --version

The last line must print `nsh 0.9.0 (24aaed6)`. If the checksum or the version differs, stop.

## 3. Download the TypeScript compiler (version 7.0.2, from the npm registry)
    case "$(uname -s)-$(uname -m)" in
      Linux-x86_64) P=linux-x64;; Linux-aarch64) P=linux-arm64;;
      Darwin-arm64) P=darwin-arm64;; Darwin-x86_64) P=darwin-x64;;
    esac
    mkdir -p ~/patina-guide/typescript
    curl -fsSL "https://registry.npmjs.org/@typescript/typescript-$P/-/typescript-$P-7.0.2.tgz" | tar -xz -C ~/patina-guide/typescript

## 4. Settings (run in every new terminal)
    export KIT=~/patina-guide/patina-iptv/tools/screen-sdk/kit
    export NSH_CLI=~/patina-guide/nsh/bin/nsh
    export NSH_TSC=~/patina-guide/typescript/package/lib/tsc

## 5. Prove the setup works
    cd ~/patina-guide/work && python3 -B "$KIT/verify.py"
Do not continue unless it succeeds.

## 6. Design the guide
Read `$KIT/starter/AGENTS.md`, `$KIT/DESIGN.md` and `$KIT/README.md`. Interview the person one question at a time,
recommending an answer each time. Ask: what slowed them down last time they watched live TV; what they control
it with (remote, keyboard, mouse, touch); compare many channels, or read about one programme; normal or large text.
Then run this, replacing PRIORITY with `compare` or `read`, INPUT with `remote`, `keyboard`, `mouse` or `touch`,
DENSITY with `compact` or `large`, and ACCENT with `system`, `mint` or `amber`:

    python3 -B "$KIT/design.py" interview my-study --priority PRIORITY --input INPUT --density DENSITY --accent ACCENT
Show them `my-study/review.html` and the two preview commands it prints. Wait for THEIR choice.
Replace CHOICE with `schedule` or `details`:

    python3 -B "$KIT/design.py" build my-study --choose CHOICE --id local.my-guide --output my-guide

## 7. Change it
Edit `my-guide/project/Plugin.tsx`, one change at a time. After each change:
    python3 -B "$KIT/design.py" preview my-guide/project/Plugin.tsx --interactive
    python3 -B "$KIT/verify.py" my-guide/project local.my-guide view-2     # new folder name each time

## What this does not do
The released Patina app cannot load this guide. It runs in the preview with made-up channels.
Say what you could not test (real remote, touch, real playback).
