# Llama-Cpp customizations (Docker/CUSTOMIZATIONS.md "Llama-Cpp"). The key is used inside the container, never printed.
if want llama-server; then
  check llama-cpp.internal-only '^none$' "$(p=$(docker port llama-server); echo "${p:-none}")"
  check llama-cpp.auth '^401$' "$(docker exec llama-server curl -s -o /dev/null -w '%{http_code}' -m 5 http://127.0.0.1:8080/v1/models)"
  check llama-cpp.router-presets '^same$' "$(want=$(grep -cE '^\[[^]*]+\]$' "$(dirname "${BASH_SOURCE[0]}")/../../Llama-Cpp/models.ini"); have=$(docker exec llama-server sh -c 'curl -s -m 5 -H "Authorization: Bearer $(head -1 /run/secrets/api-keys)" http://127.0.0.1:8080/v1/models' | python3 -c 'import json,sys; print(len(json.load(sys.stdin)["data"]))' 2>/dev/null); [[ -n $have && $have -ge $want ]] && echo same || echo "router lists ${have:-?} models, models.ini has $want sections")"
  check llama-cpp.image-pin '^same ' "$(pinned_image llama-server)"
fi
