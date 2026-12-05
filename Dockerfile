FROM rust:1-bookworm AS build
WORKDIR /app
COPY . .
RUN cargo build --release -p api -p seeder

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=build /app/target/release/api /app/target/release/seeder /usr/local/bin/
COPY seed ./seed
ENV APP_HOST=0.0.0.0 APP_PORT=8080 APP_ENV=production ENABLE_DOCS=false
EXPOSE 8080
CMD ["api"]
