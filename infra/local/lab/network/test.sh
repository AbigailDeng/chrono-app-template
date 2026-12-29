#!/bin/sh
set -eu
. infra/local/lab/network/controls.sh
. infra/local/lab/network/overload.sh

kubectl() {
    case "$*" in
        'get pod lab-net-a -o jsonpath={.metadata.uid}:{.metadata.namespace}:{.metadata.labels.lab}') printf '%s' "$mock_uid:$mock_ns:chrono-app" ;;
        'delete pod lab-net-a --wait --timeout=30s') deleted=1 ;;
        'exec lab-net-a -c client -- curl -q --noproxy * -fsS --max-time 4 -H Content-Type: application/json -X POST -d {} http://127.0.0.1:8474/reset')
            return "$rc" ;;
        'exec lab-net-a -c client -- curl -q --noproxy * -fsS --max-time 4 http://127.0.0.1:8474/proxies/threads/toxics')
            printf '%s' "$remaining" ;;
        'exec lab-net-a -c client -- curl -q --noproxy * -fsS --max-time 4 -H Content-Type: application/json -X POST -d '*)
            if [ "${19}" = 'http://127.0.0.1:8474/proxies/storage/toxics' ]; then
                case "${18}" in
                    *'"name":"stall"'*'"latency":300,'*) effect=busy ;;
                    *'"name":"stall"'*'"latency":3000,'*) effect=deadline ;;
                    *) return 93 ;;
                esac
                return 0
            fi
            [ "${19}" = 'http://127.0.0.1:8474/proxies/threads/toxics' ] || return 91
            case "${18}" in
                *'"type":"latency"'*'"latency":300'*) effect=delay ;;
                *'"type":"reset_peer"'*'"timeout":0'*) effect=reset ;;
                *) return 92 ;;
            esac ;;
        'exec -i lab-net-a -c client -- sh -s -- pressure')
            read -r first
            [ "$first" = '#!/bin/sh' ] || return 90
            printf 'mocked\n' ;;
        *) printf 'Unexpected kubectl invocation %s\n' "$*" >&2; return 99 ;;
    esac
}

pod=lab-net-a
uid=expected
mock_uid=changed
mock_ns=chrono-app-lab
deleted=0
if dispose_probe; then exit 1; fi
[ "$deleted" = 0 ]
mock_uid=expected
mock_ns=other
if dispose_probe; then exit 1; fi
[ "$deleted" = 0 ]
mock_ns=chrono-app-lab
dispose_probe >/dev/null
[ "$deleted" = 1 ]
for phase in delay combined; do
    inject "$phase"
    [ "$effect" = delay ]
done
inject reset
[ "$effect" = reset ]
if inject unknown; then exit 1; fi
[ "$(probe pressure)" = mocked ]
rc=0
remaining='[]'
reset_proxy threads >/dev/null
remaining='[{"name":"delay"}]'
if reset_proxy threads >/dev/null; then exit 1; fi
rc=28
code=0
reset_proxy threads || code=$?
[ "$code" = 28 ]
id=000000000000000000002710
verify_response baseline 0 200 "$id" 10
verify_response combined 0 200 "$id" 300
verify_response reset 56 000 empty 5
if verify_response delay 0 200 "$id" 299; then exit 1; fi
if verify_response recovered 0 200 "$id" 1000; then exit 1; fi
if verify_response reset 28 000 empty 5000; then exit 1; fi
if verify_response baseline 0 200 unknown 10; then exit 1; fi
storage_delay 300
[ "$effect" = busy ]
storage_delay 3000
[ "$effect" = deadline ]
if storage_delay 100; then exit 1; fi
verify_response deadline 28 000 empty 1000
verify_response unavailable 0 503 database_unavailable 3500
if verify_response deadline 0 504 empty 1000; then exit 1; fi
if verify_response unavailable 0 503 wrong 3500; then exit 1; fi
if verify_response local-recovered 0 200 "$id" 1000; then exit 1; fi

# Exercise the shell decisions using the exact TSV contract of the JSON reader.
jq() {
    if [ "$1" = -e ]; then
        case "$2" in
            --argjson) [ "$3" = latency ] && [ "$4" = "$mock_delay" ] && [ "$6" = injected ] ;;
            *'reset_peer'*) [ "$3" = injected ] ;;
            *) return 96 ;;
        esac
        return
    fi
    [ "$1" = -ser ] && [ "$3" = evidence ] || return 97
    case "$2" in
        *'Lab thread 10000'*'visibility=="public"'*) ;;
        *) return 98 ;;
    esac
    case "$2" in
        *'.sample'*)
            for i in 1 2 "$last"; do printf '%s 0 200 %s 305 5 %s\n' "$i" "$id" "$throttled"; done ;;
        *'.status'*)
            [ "$health" = ok ] || return 4
            n=$count
            while [ "$n" -gt 0 ]; do
                printf '200 %s %s\n' "$id" "$elapsed"
                n=$((n - 1))
            done ;;
        *) return 98 ;;
    esac
}
mock_delay=300
verify_injection busy injected
if verify_injection deadline injected; then exit 1; fi
mock_delay=3000
verify_injection deadline injected
verify_injection reset injected
last=3
throttled=6
verify_probe combined evidence
throttled=5
if verify_probe combined evidence; then exit 1; fi
last=2
if verify_probe recovered evidence; then exit 1; fi
health=ok
elapsed=620
count=16
verify_batch evidence
count=15
if verify_batch evidence; then exit 1; fi
count=16
elapsed=350
if verify_batch evidence; then exit 1; fi
elapsed=600
health=failed
code=0
verify_batch evidence || code=$?
[ "$code" = 4 ]
printf 'Network and overload mock checks passed.\n'
