# The Deskcheck relay. Build from the repository root:
#
#   docker build -f crates/relay/Dockerfile -t deskcheck-relay .
#   docker run -p 8080:8080 deskcheck-relay
#
# Put it behind HTTPS (see docs/RELAY.md). Run one instance: the relay keeps
# its state in memory, so several copies behind a load balancer won't find
# each other's hosts.

FROM rust:1-slim AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p deskcheck-relay --features server --bin deskcheck-relay

FROM debian:bookworm-slim
RUN useradd --system --no-create-home relay
COPY --from=build /src/target/release/deskcheck-relay /usr/local/bin/deskcheck-relay
USER relay
ENV PORT=8080
EXPOSE 8080
CMD ["deskcheck-relay"]
