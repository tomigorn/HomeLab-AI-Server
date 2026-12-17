# ComfyUI customizations (Docker/CUSTOMIZATIONS.md "ComfyUI").
if want comfyui; then
  check comfyui.no-egress '^true$' "$(docker network inspect comfy -f '{{.Internal}}' 2>&1)"
  check comfyui.no-host-port '^none$' "$(p=$(docker port comfyui); echo "${p:-none}")"
  check comfyui.gpu-power-limit '^150\.00 W$' "$(nvidia-smi --query-gpu=power.limit --format=csv,noheader 2>&1)"
  check comfyui.image-pin '^same ' "$(pinned_image comfyui)"
fi
