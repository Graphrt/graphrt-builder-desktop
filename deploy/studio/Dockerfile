# syntax=docker/dockerfile:1.7
# Graphrt Studio image: the builder server (graphrt-studio), the web UI (dist/) and the
# pinned graphrt CLI that publishes agents to Lambda. Built natively per architecture
# (the hosted Studio runs on Fargate ARM64) by the studio-image job of
# .github/workflows/studio.yml, from the repository root:
#
#   docker build -f deploy/studio/Dockerfile -t graphrt-studio .
#
# Runtime contract (environment, ports, volumes): deploy/studio/README.md.

ARG NODE_IMAGE=node:22-bookworm-slim
ARG RUST_IMAGE=rust:1-bookworm
ARG RUNTIME_IMAGE=gcr.io/distroless/cc-debian12:nonroot

FROM ${NODE_IMAGE} AS web
WORKDIR /src
RUN corepack enable
COPY package.json pnpm-lock.yaml ./
RUN --mount=type=cache,id=pnpm,target=/root/.local/share/pnpm/store \
    pnpm install --frozen-lockfile
COPY . .
# The web host's build (worker D6 owns the exact command); writes dist/.
ARG WEB_BUILD="pnpm exec vite build --mode web"
RUN sh -c "$WEB_BUILD" && test -f dist/index.html

FROM ${RUST_IMAGE} AS server
WORKDIR /src
COPY . .
# tauri-build in build.rs reads dist/ even when the Tauri runtime is compiled out.
COPY --from=web /src/dist ./dist
RUN --mount=type=cache,id=cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=studio-target,target=/src/src-tauri/target \
    cargo build --release --locked --manifest-path src-tauri/Cargo.toml \
      --no-default-features --features studio --bin graphrt-studio \
 && install -D -m 0755 src-tauri/target/release/graphrt-studio /out/graphrt-studio

# The graphrt CLI release Desktop pins (scripts/graphrt-cli-version), checked against
# scripts/graphrt-cli-checksums.txt like the app checks it.
FROM ${RUST_IMAGE} AS cli
ARG TARGETARCH
WORKDIR /cli
COPY scripts/graphrt-cli-version scripts/graphrt-cli-checksums.txt ./
RUN set -eu; \
    version="$(cat graphrt-cli-version)"; \
    case "$TARGETARCH" in \
      arm64) asset=graphrt-aarch64-unknown-linux-musl.tar.gz ;; \
      amd64) asset=graphrt-x86_64-unknown-linux-musl.tar.gz ;; \
      *) echo "unsupported architecture $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    curl -fsSL -o "$asset" "https://github.com/Graphrt/graphrt/releases/download/v${version}/${asset}"; \
    expected="$(awk -v a="$asset" '$2 == a { print $1 }' graphrt-cli-checksums.txt)"; \
    test -n "$expected"; \
    echo "$expected  $asset" | sha256sum -c -; \
    tar -xzf "$asset"; \
    install -D -m 0755 "$(find . -type f -name graphrt | head -n1)" /out/graphrt; \
    /out/graphrt --version

FROM ${RUNTIME_IMAGE}
COPY --from=server /out/graphrt-studio /usr/local/bin/graphrt-studio
COPY --from=cli /out/graphrt /usr/local/bin/graphrt
COPY --from=web /src/dist /app/dist
ENV STUDIO_DIST_DIR=/app/dist \
    STUDIO_GRAPHRT_CLI=/usr/local/bin/graphrt \
    STUDIO_DATA_DIR=/data \
    STUDIO_LISTEN=0.0.0.0:8443 \
    HOME=/tmp
USER 65532:65532
EXPOSE 8443
ENTRYPOINT ["/usr/local/bin/graphrt-studio"]
