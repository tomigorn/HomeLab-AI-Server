#!/usr/bin/env bash
# On ai-server (rsync'd with the repo incl. secrets/), as the owner: sudo bash scripts/ai-ops/install.sh ["<public key line of fastpi ~/.ssh/id_ed25519_ai_ops.pub>"]
# Installs the wrapper and the private lists secrets/sudoers + secrets/ai-ops.conf (format: *.example); the key line only on first install or a key change.
set -euo pipefail
cd "$(dirname "$0")"
key=${1:-}
[[ -z $key || $key == ssh-ed25519\ * ]] || { echo "not an ed25519 public key" >&2; exit 1; }
[[ -r secrets/sudoers && -r secrets/ai-ops.conf ]] || { echo "private lists missing: secrets/sudoers, secrets/ai-ops.conf" >&2; exit 1; }
visudo -cf secrets/sudoers
bash -n secrets/ai-ops.conf
id ai-ops >/dev/null 2>&1 || useradd --create-home --shell /bin/bash --comment "restricted operations" ai-ops
passwd -l ai-ops >/dev/null
for g in sudo docker adm lxd systemd-journal; do gpasswd -d ai-ops "$g" >/dev/null 2>&1 || true; done
chmod 750 /home/ai-ops
install -o root -g root -m 600 secrets/ai-ops.conf /etc/ai-ops.conf
install -o root -g root -m 755 ai-ops.sh /usr/local/sbin/ai-ops
install -o root -g root -m 440 secrets/sudoers /etc/sudoers.d/ai-ops
visudo -c >/dev/null || { rm -f /etc/sudoers.d/ai-ops; echo "full sudoers check failed, drop-in removed" >&2; exit 1; }
if [[ -n $key ]]; then
    install -d -o ai-ops -g ai-ops -m 700 /home/ai-ops/.ssh
    echo "from=\"192.168.1.2\",restrict,pty $key" > /home/ai-ops/.ssh/authorized_keys
    chown ai-ops:ai-ops /home/ai-ops/.ssh/authorized_keys
    chmod 600 /home/ai-ops/.ssh/authorized_keys
fi
echo "installed. Next (fastpi): ssh ai-server-ops 'sudo -l; sudo ai-ops health'"
