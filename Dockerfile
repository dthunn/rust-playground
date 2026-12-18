# syntax=docker/dockerfile:1

# ---- Build stage ----------------------------------------------------------
# Edition 2024 needs Rust 1.85+; `rust:1` tracks the latest stable.
FROM rust:1-slim-bookworm AS builder
WORKDIR /app

# Build dependencies on their own first, so editing src/ doesn't
# recompile every crate. Stub sources stand in for the real ones.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src \
    && echo "fn main() {}" > src/main.rs \
    && touch src/lib.rs \
    && cargo build --release --locked \
    && rm -rf src

# Now build the real app. Touch the sources so cargo sees them as newer
# than the stub build artifacts.
COPY src ./src
RUN touch src/main.rs src/lib.rs \
    && cargo build --release --locked

# ---- Runtime stage --------------------------------------------------------
# Distroless: glibc + libgcc only, no shell, runs as a non-root user.
FROM gcr.io/distroless/cc-debian12:nonroot

COPY --from=builder /app/target/release/rust_playground /usr/local/bin/rust_playground

ENV APP_PORT=3000
EXPOSE 3000

USER nonroot:nonroot
ENTRYPOINT ["/usr/local/bin/rust_playground"]
