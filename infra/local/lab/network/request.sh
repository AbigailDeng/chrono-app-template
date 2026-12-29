#!/bin/sh
# Executed only inside the temporary client container.
set -eu
[ "${LAB_PROBE-}" = chrono-app-lab ] || exit 2
phase=$1
timeout=5
case "$phase" in
    local-baseline|local-recovered|unavailable|deadline)
        port=8080
        if [ "$phase" = deadline ]; then timeout=1; fi ;;
    baseline|recovered|delay|reset|pressure|combined) port=8888 ;;
    *) exit 2 ;;
esac
url="http://127.0.0.1:$port/api/v1/threads?space=public"
throttles() {
    while read -r name value; do
        if [ "$name" = nr_throttled ]; then printf '%s\n' "$value"; return; fi
    done </sys/fs/cgroup/cpu.stat
    exit 2
}

burner=
# shellcheck disable=SC2329
stop_burner() {
    if [ -n "$burner" ]; then
        kill "$burner" || :
        wait "$burner" || :
        burner=
    fi
}
trap stop_burner EXIT
trap 'exit 130' HUP INT TERM
before=$(throttles)
case "$phase" in
    pressure|combined)
        yes >/dev/null &
        burner=$! ;;
esac
for sample in 1 2 3; do
    status=0
    reply=$(curl -q --noproxy '*' -sS --max-time "$timeout" --connect-timeout 2 \
        -w '\n%{http_code} %{time_total}' "$url") || status=$?
    metrics=${reply##*'
'}
    body=${reply%'
'*}
    if [ -z "$body" ]; then body=null; fi
    printf '{"type":"http","sample":%s,"curl":%s,"status":"%s","seconds":%s,"body":%s}\n' \
        "$sample" "$status" "${metrics%% *}" "${metrics#* }" "$body"
done
if [ -n "$burner" ]; then kill -0 "$burner"; fi
stop_burner
after=$(throttles)
printf '{"type":"cpu","before":%s,"after":%s}\n' "$before" "$after"
