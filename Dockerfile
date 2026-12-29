FROM node:24-bookworm-slim@sha256:57701ab7c5e907b8a28c043c4ae5dad66156fc2016bc05602f07d688cf2c0202 AS ui
WORKDIR /ui
COPY ui/package*.json ./
RUN npm ci
COPY ui/ ./
RUN npm run build

FROM rust:1.100.1-trixie@sha256:d8efef4176c256ac3b3a94cb964ce570e37906df5a818b4e8a0993a886b5932f AS builder
WORKDIR /src
COPY rust-toolchain.toml ./
RUN rustc --version
COPY Cargo.toml Cargo.lock build.rs ./
COPY migrations/ migrations/
COPY src/ src/
COPY docs/AI-THEME-GUIDE.md docs/AI-IMAGE-GUIDE.md docs/
COPY docs/img/ docs/img/
COPY --from=ui /ui/dist ui/dist
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked && install -s target/release/tkid /usr/local/bin/tkid && \
    mkdir /runtime && cp -L /usr/lib/*-linux-gnu/libssl.so.3 /usr/lib/*-linux-gnu/libcrypto.so.3 /runtime/

FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979
COPY --from=builder /runtime/ /usr/local/lib/
COPY --from=builder /usr/local/bin/tkid /usr/local/bin/tkid
RUN ldconfig && install -d -m 0700 -o 10001 -g 10001 /var/lib/tkid
ENV TKID_LISTEN=0.0.0.0:3000 TKID_DATA_DIR=/var/lib/tkid/data TKID_ROOT_KEY_FILE=/run/secrets/tkid-root
USER 10001:10001
EXPOSE 3000
HEALTHCHECK --interval=30s --timeout=5s --start-period=5s CMD ["tkid","healthcheck"]
ENTRYPOINT ["tkid"]
CMD ["serve"]
