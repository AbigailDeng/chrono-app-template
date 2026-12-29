#!/bin/sh
set -eu
umask 077
case ${1:-up} in
    lab-selftest)
        sh infra/local/lab/test.sh
        sh infra/local/lab/identity/test.sh
        sh infra/local/lab/network/test.sh
        exec sh infra/local/lab/storage/test.sh ;;
esac
common=$(git rev-parse --path-format=absolute --git-common-dir)
case ${1:-up} in
    lab-*)
        mkdir -p "$common/chrono-app/reliability"
        exec lockf -t 0 "$common/chrono-app/reliability/run.lock" sh infra/local/lab/lab.sh "${1#lab-}" ;;
esac
export APP_DEV_STATE="$common/chrono-app/dev-cluster"
project=$(printf '%s' "$common" | git hash-object --stdin | cut -c1-12)
export COMPOSE_FILE="$PWD/infra/local/compose.yaml" COMPOSE_PROJECT_NAME="chrono-app-$project"
mkdir -p "$APP_DEV_STATE/keys"
if [ -f "$APP_DEV_STATE/context" ]; then
    DOCKER_CONTEXT=$(cat "$APP_DEV_STATE/context")
    export DOCKER_CONTEXT
fi
compose() {
    if command -v docker-compose >/dev/null 2>&1; then
        docker-compose "$@"
    else
        docker compose "$@"
    fi
}

case ${1:-up} in
    down) compose down; exit ;;
    up|check) ;;
    *) echo 'Expected up, check or down' >&2; exit 2 ;;
esac

# The read-only web bind needs a mount point for the container-owned modules.
mkdir -p web/node_modules
if [ ! -s "$APP_DEV_STATE/nyxid.env" ]; then
    key=$(openssl rand -hex 32)
    printf 'ENCRYPTION_KEY=%s\n' "$key" >"$APP_DEV_STATE/nyxid.env"
fi
[ -f "$APP_DEV_STATE/api.env" ] || touch "$APP_DEV_STATE/api.env"
if command -v docker-buildx >/dev/null 2>&1; then
    docker-buildx build --load -f infra/local/api.Dockerfile -t "${COMPOSE_PROJECT_NAME}-api:dev" .
else
    docker buildx build --load -f infra/local/api.Dockerfile -t "${COMPOSE_PROJECT_NAME}-api:dev" .
fi
compose up -d --wait --wait-timeout 150 nyxid-web redis
if [ ! -s "$APP_DEV_STATE/api.env" ]; then
    sh infra/local/setup.sh
fi
compose up -d --wait --wait-timeout 180 web
echo "Chrono App http://localhost:5173/zh/   NyxID http://localhost:3000"
if [ "${1:-up}" = check ]; then
    sh infra/local/login.sh
    sh infra/local/accept.sh
fi
