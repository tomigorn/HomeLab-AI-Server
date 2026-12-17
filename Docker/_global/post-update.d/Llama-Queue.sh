# Llama-Queue customizations (Docker/CUSTOMIZATIONS.md "Llama-Queue").
if want llama-queue; then
  check llama-queue.loopback-only '^8080/tcp -> 127\.0\.0\.1:8080$' "$(docker port llama-queue | xargs)"
  check llama-queue.auth '^401$' "$(curl -s -o /dev/null -w '%{http_code}' -m 5 http://127.0.0.1:8080/v1/models)"
  check llama-queue.imageblock-rules '^root:ai 640$' "$(sudo -n stat -c '%U:%G %a' /etc/llama-queue/imageblock.toml 2>&1 || stat -c '%U:%G %a' /etc/llama-queue/imageblock.toml 2>&1)"
  check llama-queue.image-pin '^same ' "$(pinned_image llama-queue)"
fi
