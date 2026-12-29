# Build from the repository root: docker build -f infrastructure/docker/api.Dockerfile .
FROM rust:1.101-slim-trixie AS build
WORKDIR /src
# aws-lc (TLS) needs a C toolchain.
RUN apt-get update && apt-get install -y --no-install-recommends build-essential cmake
COPY Cargo.toml Cargo.lock ./
COPY backend backend
COPY integrations integrations
COPY database database
RUN cargo build --release --locked -p commerce-api

FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
RUN useradd --system --uid 10001 commerce
COPY --from=build /src/target/release/commerce-api /usr/local/bin/commerce-api
RUN mkdir -p /var/lib/commerce/assets && chown commerce /var/lib/commerce/assets
USER commerce
# Mount a volume here; DATA_ENCRYPTION_KEY comes from the secret manager.
ENV ASSET_DIR=/var/lib/commerce/assets
# The dev identity provider is deliberately not part of this image.
ENV ADMIN_BIND=0.0.0.0:8080
EXPOSE 8080
ENTRYPOINT ["commerce-api"]
CMD ["serve"]
