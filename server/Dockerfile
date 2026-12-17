# Build from the repo root: docker build -f server/Dockerfile .
FROM node:22-bookworm-slim AS web
WORKDIR /src/app
COPY app/package.json app/package-lock.json ./
RUN npm ci
COPY app/ ./
RUN npm run build

FROM rust:1-bookworm AS server
RUN apt-get update && apt-get install -y --no-install-recommends cmake clang libclang-dev && rm -rf /var/lib/apt/lists/*
ARG SHERPA=sherpa-onnx-v1.12.9-linux-x64-shared
RUN curl -sSL https://github.com/k2-fsa/sherpa-onnx/releases/download/v1.12.9/$SHERPA.tar.bz2 | tar xj -C /opt
WORKDIR /src
COPY app/src-tauri/src app/src-tauri/src
COPY app/src-tauri/migrations app/src-tauri/migrations
COPY server/Cargo.toml server/Cargo.lock server/
COPY server/src server/src
# Cache mounts keep downloaded crates and compiled deps between builds: only changed code recompiles.
# sherpa-rs-sys copies its prebuilt libraries into target/ and fails doing so in Docker;
# it skips files already there, so put them there first (inside the mount, or the mount hides them).
# Its build script also links from ~/.cache/sherpa-rs, so that must outlive the build too.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/root/.cache/sherpa-rs \
    --mount=type=cache,id=katip-target-v2,target=/src/server/target \
    mkdir -p server/target/release/deps \
 && cp -n /opt/$SHERPA/lib/*.so server/target/release/ && cp -n /opt/$SHERPA/lib/*.so server/target/release/deps/ \
 && cd server && touch src/main.rs `# a cached COPY layer can carry older mtimes than target/: force the rebuild` \
 && cargo build --release --features voice \
 && mkdir /out && cp target/release/katip-server /out/ \
 && find target/release -maxdepth 1 -name "*.so*" -exec cp {} /out/ \;

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ffmpeg ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=server /out/ /usr/local/lib/katip/
RUN mv /usr/local/lib/katip/katip-server /usr/local/bin/ && echo /usr/local/lib/katip > /etc/ld.so.conf.d/katip.conf && ldconfig
# Speaker embedding model (WeSpeaker ResNet34, VoxCeleb) for voice fingerprints.
ADD https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/wespeaker_en_voxceleb_resnet34_LM.onnx /srv/models/voice.onnx
COPY --from=web /src/app/dist /srv/web
# TZ: the meetings' local date ("yarın", "cuma" deadlines, "today" in chat). Override per server.
ENV KATIP_DATA=/data KATIP_WEB=/srv/web KATIP_ADDR=0.0.0.0:8080 KATIP_VOICE_MODEL=/srv/models/voice.onnx TZ=Europe/Istanbul
VOLUME /data
EXPOSE 8080
CMD ["katip-server"]
