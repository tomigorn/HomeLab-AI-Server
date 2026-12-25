#!/usr/bin/env bash
# Smaller copies of Dory2.0 next to the original, on the processor only (the program just wants the driver there). On ai-server: quantise.sh Q8_0 Q4_K_M
# The parts that steer the loops are small and run in every round: they stay as they are.
set -euo pipefail
dir=/srv/models/dory2.0-4b
for q in "$@"; do
  f="dory2-${q,,}.gguf"; [ -e "$dir/$f" ] && continue
  sudo docker run --rm --network none --gpus all -e CUDA_VISIBLE_DEVICES= --cap-drop ALL --security-opt no-new-privileges --user "$(id -u):$(id -g)" --cpus 16 -v "$dir:/m" --entrypoint /opt/llama/llama-quantize llama-dory:c7a2009 \
    --tensor-type "loop_=bf16" --tensor-type "state_=bf16" /m/dory2-bf16.gguf "/m/$f.part" "$q" 16 > "$dir/$f.log" 2>&1
  mv "$dir/$f.part" "$dir/$f"; ls -l "$dir/$f"
done
