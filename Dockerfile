# syntax=docker/dockerfile:1.7
FROM rust:1.98.0-bookworm AS build
RUN apt-get update && apt-get install -y --no-install-recommends build-essential ca-certificates && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY postbox.conf.example ./
COPY src ./src
RUN --mount=type=secret,id=build-ca,target=/usr/local/share/ca-certificates/build-ca.crt,required=false update-ca-certificates && cargo build --locked --release

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/* && mkdir -p /data && chown 10001:10001 /data
COPY --from=build /src/target/release/postbox /usr/local/bin/postbox
USER 10001:10001
WORKDIR /data
VOLUME ["/data"]
EXPOSE 25 465 995 8787
ENTRYPOINT ["/usr/local/bin/postbox"]
