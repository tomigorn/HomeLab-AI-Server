FROM python:3.12.16-slim-trixie@sha256:5b5fe805d367f8f5a359ded6ab2652b7f9a206453ee6ee789c0045ba6ec15016
ARG COMFY_VERSION=v0.49.2
ARG COMFY_COMMIT=7eab59be245c66aeed421b7999020c748e44399a
RUN apt-get update && apt-get install -y --no-install-recommends git ca-certificates \
 && git clone --depth 1 --branch ${COMFY_VERSION} https://github.com/comfyanonymous/ComfyUI /opt/comfyui \
 && test "$(git -C /opt/comfyui rev-parse HEAD)" = "${COMFY_COMMIT}" \
 && rm -rf /opt/comfyui/.git \
 && apt-get purge -y git && apt-get autoremove -y && rm -rf /var/lib/apt/lists/*
RUN pip install --no-cache-dir torch==2.14.1 torchvision==0.29.1 --index-url https://download.pytorch.org/whl/cu130 \
 && pip install --no-cache-dir -r /opt/comfyui/requirements.txt
# torch's own ops and comfy-kitchen JIT-compile Triton kernels at run time: they need a C compiler
RUN apt-get update && apt-get install -y --no-install-recommends gcc libc6-dev && rm -rf /var/lib/apt/lists/*
COPY --chmod=0755 start.sh /usr/local/bin/start.sh
RUN useradd --uid 10001 --no-create-home --shell /usr/sbin/nologin comfy
USER 10001
WORKDIR /opt/comfyui
ENV PYTHONDONTWRITEBYTECODE=1 HF_HUB_OFFLINE=1 TRANSFORMERS_OFFLINE=1 DO_NOT_TRACK=1 HOME=/work
ENTRYPOINT ["/usr/local/bin/start.sh"]
