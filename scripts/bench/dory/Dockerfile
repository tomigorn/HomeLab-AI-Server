# llama-server with Dory2.0 (llama.cpp PR 32766, not merged on 2026-12-25): the commit and options of NVIDIA's model card, only for benchmarks. compute capability 8.6 = RTX 3060
FROM nvidia/cuda:12.8.1-devel-ubuntu24.04 AS build
RUN apt-get update && apt-get install -y --no-install-recommends git cmake ninja-build ca-certificates libssl-dev
RUN git clone --filter=blob:none --branch nemotron-academia https://github.com/shan18/llama.cpp.git /src && cd /src && git checkout --detach c7a2009584dce855eb7dece379010e89f1ceb521
# libcuda belongs to the driver and is only there when it runs, hence allow-shlib-undefined
RUN --mount=type=cache,target=/build cd /src && cmake -S . -B /build -G Ninja -DCMAKE_EXE_LINKER_FLAGS=-Wl,--allow-shlib-undefined -DCMAKE_BUILD_TYPE=Release -DGGML_CUDA=ON -DGGML_CUDA_GRAPHS=ON -DGGML_NATIVE=OFF -DGGML_AVX2=ON -DGGML_FMA=ON -DGGML_F16C=ON -DCMAKE_CUDA_ARCHITECTURES=86 \
    -DLLAMA_BUILD_SERVER=ON -DLLAMA_BUILD_TESTS=OFF -DLLAMA_BUILD_EXAMPLES=OFF -DLLAMA_BUILD_APP=OFF -DLLAMA_BUILD_UI=OFF -DLLAMA_USE_PREBUILT_UI=OFF \
 && nice cmake --build /build --target llama-server llama-quantize --parallel 24 && cp -r /build/bin /out

FROM nvidia/cuda:12.8.1-runtime-ubuntu24.04
RUN apt-get update && apt-get install -y --no-install-recommends curl libgomp1 libssl3t64 && rm -rf /var/lib/apt/lists/*
COPY --from=build /out /opt/llama
ENV LD_LIBRARY_PATH=/opt/llama
USER 1000:1000
ENTRYPOINT ["/opt/llama/llama-server"]
