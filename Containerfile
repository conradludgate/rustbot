FROM lukemathwalker/cargo-chef:latest-rust-1.99-slim-bookworm@sha256:b4b459d305bee99c8f8200212c46276108af90b0501386e1339336c2e03c81a2 AS chef
WORKDIR /app

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /app/recipe.json recipe.json
RUN cargo chef cook --release --recipe-path recipe.json
COPY . .
ARG FERRISBOT_GIT_TAG
ARG FERRISBOT_GIT_SHA
ENV FERRISBOT_GIT_TAG=${FERRISBOT_GIT_TAG}
ENV FERRISBOT_GIT_SHA=${FERRISBOT_GIT_SHA}
RUN SQLX_OFFLINE=true cargo build --release --bin main --locked

FROM debian:bookworm-slim@sha256:8fc23199a66929a35c183c2592c022cd5a99f07fd512fc0e1b9cee4b7329fe2c
ARG APP=/usr/src/app
WORKDIR ${APP}

ENV TZ=Etc/UTC

COPY assets ./assets
COPY migrations ./migrations
COPY --from=builder /app/target/release/main ./ferrisbot

ENTRYPOINT ["./ferrisbot"]
