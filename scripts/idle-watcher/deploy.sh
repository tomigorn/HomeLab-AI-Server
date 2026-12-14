#!/usr/bin/env bash
# fastpi, ~/HomeLab-AI-Server: bash scripts/idle-watcher/deploy.sh   (unit tests, x86_64 static build, copy, install on ai-server)
set -euo pipefail
cd "$(dirname "$0")"
cargo=${CARGO:-$HOME/.cargo/bin/cargo}
"$cargo" test --offline
CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld "$cargo" build --offline --release --target x86_64-unknown-linux-musl
cp target/x86_64-unknown-linux-musl/release/ai-idle ai-idle
ssh ai-server-direct 'mkdir -p ~/HomeLab-AI-Server/scripts/idle-watcher'
rsync -a ai-idle ai-idle.conf ai-idle.service ai-idle.timer install.sh ai-server-direct:HomeLab-AI-Server/scripts/idle-watcher/
rm -f ai-idle
ssh ai-server-direct 'sudo bash ~/HomeLab-AI-Server/scripts/idle-watcher/install.sh'
