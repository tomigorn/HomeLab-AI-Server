# Llama-Task customizations (Docker/CUSTOMIZATIONS.md "Llama-Task").
if want llama-task; then
  check llama-task.cpu-only '^0$' "$(docker inspect -f '{{json .Args}}' llama-task | python3 -c 'import json,sys; a=json.load(sys.stdin); print(a[a.index("--n-gpu-layers")+1])' 2>&1)"
  check llama-task.auth '^401$' "$(curl -s -o /dev/null -w '%{http_code}' -m 5 http://172.30.10.14:8080/v1/models)"
  check llama-task.image-pin '^same ' "$(pinned_image llama-task)"
fi
