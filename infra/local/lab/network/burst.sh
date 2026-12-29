#!/bin/sh
# Only the throwaway API shares this container's loopback interface.
set -eu
[ "${LAB_PROBE-}" = chrono-app-lab ] && [ "$1" = busy ] || exit 2
base=http://127.0.0.1:8080/api
endpoint="$base/v1/threads?space=public"
# Twice the template's MongoDB pool size, one finite batch.
mkfifo /samples/replies
curl -q --noproxy '*' -sS --no-buffer --max-time 12 --parallel --parallel-immediate --parallel-max 16 \
    -o '/samples/r#1' -w '%{filename_effective} %{http_code} %{time_total}\n' \
    "$endpoint#[1-16]" >/samples/replies &
requests=$!
# shellcheck disable=SC2329
stop_batch() {
    if [ -n "$requests" ]; then
        kill "$requests" 2>/dev/null || :
        wait "$requests" || :
    fi
}
trap stop_batch EXIT
trap 'exit 130' HUP INT TERM
health=
while read -r file code seconds; do
    if [ -z "$health" ]; then
        # The batch must still be in flight when health returns.
        health=$(curl -q --noproxy '*' -sS --max-time 1 "$base/healthz" -o /samples/health -w '%{http_code}')
        kill -0 "$requests"
        printf '{"type":"health","status":"%s","body":' "$health"
        cat /samples/health
        printf '}\n'
    fi
    printf '{"type":"read","file":"%s","status":"%s","seconds":%s,"body":' "$file" "$code" "$seconds"
    cat "$file"
    printf '}\n'
done </samples/replies
wait "$requests"
requests=
rm /samples/replies
[ "$health" = 200 ]
