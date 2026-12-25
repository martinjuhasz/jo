# Ein Image, ein Prozess: die Oberfläche wird gebaut und in das Server-Binary eingebettet.
FROM node:24-alpine AS web
WORKDIR /web
RUN npm install -g pnpm@12.9.1
COPY web/package.json web/pnpm-lock.yaml ./
RUN pnpm install --frozen-lockfile
COPY web/ ./
RUN pnpm build

FROM rust:1.89-slim-trixie AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY --from=web /web/dist ./web/dist
RUN cargo build --release --locked

FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/jo /usr/local/bin/jo
ENV JO_DATA_DIR=/data JO_LISTEN=0.0.0.0:8080
VOLUME /data
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=5s CMD ["jo", "healthcheck"]
CMD ["jo", "serve"]
