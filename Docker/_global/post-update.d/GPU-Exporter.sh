# GPU-Exporter customizations (Docker/CUSTOMIZATIONS.md "GPU-Exporter").
if want dcgm-exporter; then
  check gpu-exporter.counters '^7$' "$(p=$(sed -n 's/^EXPORTER_PORT=//p' "$(dirname "${BASH_SOURCE[0]}")/../../GPU-Exporter/.env"); curl -s -m 10 "http://$p/metrics" | grep -v '^#' | cut -d'{' -f1 | sort -u | grep -cE '^DCGM_FI_DEV_(GPU_UTIL|MEM_COPY_UTIL|FB_USED|FB_FREE|POWER_USAGE|GPU_TEMP|SM_CLOCK)$')"
  check gpu-exporter.loopback-only '^9400/tcp -> 127\.0\.0\.1:[0-9]+$' "$(docker port dcgm-exporter | xargs)"
  check gpu-exporter.image-pin '^same ' "$(pinned_image dcgm-exporter)"
fi
