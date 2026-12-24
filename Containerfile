# SPDX-License-Identifier: GPL-3.0-or-later

FROM docker.io/library/ubuntu:24.04@sha256:496754492fb28b4d3049432f2ca787449331e23fb14f0dd3fffea86bf5a93eb4

RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        build-essential cmake ninja-build git ca-certificates make python3 python3-venv \
        ghdl-mcode iverilog \
        libboost-dev libboost-filesystem-dev libboost-program-options-dev \
        libboost-thread-dev libboost-iostreams-dev libeigen3-dev \
    && rm -rf /var/lib/apt/lists/*

# Yosys 0.71 as YoWASP's WebAssembly build: the release, prebuilt (Ubuntu's 0.33 is too old, and
# building it takes long). Compiled to machine code here once, not on every run.
ENV YOWASP_CACHE_DIR=/opt/yowasp/cache
RUN python3 -m venv /opt/yowasp \
    && /opt/yowasp/bin/pip install --no-cache-dir yowasp-yosys==0.71.0.0.post1285 \
    && ln -s /opt/yowasp/bin/yowasp-yosys /usr/local/bin/yosys \
    && yosys -V && chmod -R a+rwX /opt/yowasp/cache

COPY nextpnr /src/nextpnr
COPY db/slg47910 /src/forgefpga/slg47910
RUN cmake -S /src/nextpnr -B /src/build -G Ninja -DARCH=himbaechel -DHIMBAECHEL_UARCH=slg47910 \
        -DHIMBAECHEL_SLG47910_DB=/src/forgefpga -DBUILD_PYTHON=OFF -DBUILD_GUI=OFF -DCMAKE_BUILD_TYPE=Release \
    && cmake --build /src/build \
    && cmake --install /src/build \
    && mv /usr/local/bin/nextpnr-himbaechel /usr/local/bin/nextpnr-forgefpga \
    && rm -rf /src

WORKDIR /work
