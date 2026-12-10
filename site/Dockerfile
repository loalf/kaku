# The website as a container: built by build.py, served by nginx.
#
#     docker build -f site/Dockerfile -t kaku-site .
#     docker run --rm -p 8080:80 kaku-site

FROM python:3.14-slim AS build
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl git \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY . .
ARG SITE_URL=https://trykaku.xyz/
# - "Last changed" on each docs page comes from git log, and Coolify removes
#   .git before it builds, so fetch the history (without file contents).
# - kaku is the latest release, downloaded in the same step as the build: any
#   change to the repository gets it again. After a release with no change,
#   build with --no-cache (release.yml does).
# - The fonts the gallery's drawings use stay in a cache between builds.
RUN --mount=type=cache,target=/root/.cache/kaku \
    set -eu; \
    if [ ! -d .git ]; then \
        git clone --quiet --no-checkout --filter=blob:none https://github.com/loalf/kaku.git /tmp/history; \
        mv /tmp/history/.git .git; \
    fi; \
    target="$(uname -m)-unknown-linux-musl"; \
    curl -fsSL "https://github.com/loalf/kaku/releases/latest/download/kaku-$target.tar.gz" -o /tmp/kaku.tar.gz; \
    tar xzf /tmp/kaku.tar.gz -C /tmp; \
    python3 site/build.py --url "$SITE_URL" --kaku "/tmp/kaku-$target/kaku" --out /dist

FROM nginx:1-alpine
COPY site/nginx.conf /etc/nginx/conf.d/default.conf
COPY --from=build /dist /usr/share/nginx/html
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s CMD wget -qO /dev/null http://127.0.0.1/ || exit 1
