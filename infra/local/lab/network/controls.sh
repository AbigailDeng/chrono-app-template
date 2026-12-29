#!/bin/sh
control_proxy() {
    kubectl exec "${pod:?missing network probe}" -c client -- curl -q --noproxy '*' -fsS --max-time 4 \
        -H 'Content-Type: application/json' -X POST -d "$2" "http://127.0.0.1:8474/$1"
}

reset_proxy() {
    case "$1" in threads|storage) ;; *) return 2 ;; esac
    control_proxy reset '{}' || return
    remaining=$(kubectl exec "$pod" -c client -- curl -q --noproxy '*' -fsS --max-time 4 \
        "http://127.0.0.1:8474/proxies/$1/toxics") || return
    printf '%s\n' "$remaining"
    [ "$remaining" = '[]' ]
}

inject() {
    case "$1" in
        delay|combined)
            control_proxy proxies/threads/toxics \
                '{"name":"delay","type":"latency","stream":"downstream","attributes":{"latency":300,"jitter":0}}' ;;
        reset)
            control_proxy proxies/threads/toxics \
                '{"name":"cut","type":"reset_peer","stream":"downstream","attributes":{"timeout":0}}' ;;
        *) return 2 ;;
    esac
}

verify_injection() {
    case "$1" in
        reset) jq -e '.type=="reset_peer" and .stream=="downstream" and .attributes.timeout==0' "$2" ;;
        delay|combined|busy|deadline)
            latency=300
            if [ "$1" = deadline ]; then latency=3000; fi
            jq -e --argjson latency "$latency" '
                .type=="latency" and .stream=="downstream" and .attributes.latency==$latency' "$2" ;;
        *) return 2 ;;
    esac
}

own_probe() {
    case "$pod" in lab-net-?*) ;; *) return 2 ;; esac
    actual=$(kubectl get pod "$pod" -o jsonpath='{.metadata.uid}:{.metadata.namespace}:{.metadata.labels.lab}') || return
    [ -n "$uid" ] && [ "$actual" = "$uid:chrono-app-lab:chrono-app" ]
}

dispose_probe() {
    own_probe || return
    printf 'Deleting %s with identity %s\n' "$pod" "$actual"
    kubectl delete pod "$pod" --wait --timeout=30s
}

probe() {
    kubectl exec -i "$pod" -c client -- sh -s -- "$1" <infra/local/lab/network/request.sh
}

verify_response() {
    case "$1" in
        reset) [ "$2" = 56 ] || [ "$2" = 52 ] || return 1
               [ "$3" = 000 ] && [ "$4" = empty ] ;;
        deadline) [ "$2" = 28 ] && [ "$3" = 000 ] && [ "$4" = empty ] && [ "$5" -ge 950 ] ;;
        unavailable) [ "$2" = 0 ] && [ "$3" = 503 ] && [ "$4" = database_unavailable ] ;;
        baseline|recovered|local-baseline|local-recovered|pressure|delay|combined)
            [ "$2" = 0 ] && [ "$3" = 200 ] && [ "$4" = 000000000000000000002710 ] || return 1
            case "$1" in
                delay|combined) [ "$5" -ge 300 ] ;;
                pressure) [ "$5" -lt 5000 ] ;;
                *) [ "$5" -lt 1000 ] ;;
            esac ;;
        *) return 2 ;;
    esac
}

verify_probe() {
    records=$(jq -ser '
        select(length == 4 and (.[0:3]|map(.type) == ["http","http","http"]) and .[3].type=="cpu") |
        .[3] as $cpu | .[0:3][] | [.sample,.curl,.status,
            (if .body==null then "empty"
             elif .body.error then .body.error
             elif .body.threads[0].title=="Lab thread 10000" and .body.threads[0].visibility=="public"
             then .body.threads[0].id else "wrong" end),
            (.seconds*1000|floor),$cpu.before,$cpu.after] | @tsv' "$2") || return
    expected=1
    while read -r sample code http item ms before after; do
        [ "$sample" = "$expected" ] || return 1
        case "$1" in
            pressure|combined) [ "$after" -gt "$before" ] || return 1 ;;
        esac
        verify_response "$1" "$code" "$http" "$item" "$ms" || return
        expected=$((expected + 1))
    done <<EOF
$records
EOF
    [ "$expected" = 4 ]
}
