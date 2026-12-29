#!/bin/sh
set -eu
umask 077
: "${LAB_STATE:?use the lab entrypoint}" "${KUBECONFIG:?missing lab context}"
. infra/local/lab/network/controls.sh
case "${1-}" in network|overload) ;; *) exit 2 ;; esac
[ "$KUBECONFIG" = "$LAB_STATE/kubeconfig" ]
[ "$(kubectl config current-context)" = k3d-chrono-app-lab ]
[ "$(kubectl config view --minify -o jsonpath='{.clusters[0].cluster.server}')" = https://127.0.0.1:26443 ]
[ "$(kubectl config view --minify -o jsonpath='{.contexts[0].context.namespace}')" = chrono-app-lab ]
expected_uid=$(cat "$LAB_STATE/uid")
[ -n "$expected_uid" ] && [ "$(kubectl get ns chrono-app-lab -o jsonpath='{.metadata.uid}:{.metadata.labels.lab}')" = "$expected_uid:chrono-app" ] || exit 2

mkdir -p "$LAB_STATE/results"
run=$(mktemp -d "$LAB_STATE/results/$1.XXXXXX")
printf 'Network evidence %s\n' "$run"
. infra/local/lab/images.sh
record_images "$run"
pod=
uid=
# shellcheck disable=SC2329
finish() {
    status=$?
    trap - EXIT HUP INT TERM
    if [ -n "$pod" ]; then
        if [ "$status" -ne 0 ] && own_probe; then
            kubectl get pod "$pod" -o json >"$run/failure" || :
            kubectl logs "$pod" --all-containers --tail=30 >"$run/failure.log" || :
        fi
        dispose_probe >"$run/cleanup" 2>&1 || status=2
    fi
    printf '%s\n' "$status" >"$run/exit"
    exit "$status"
}
trap finish EXIT
trap 'exit 130' HUP INT TERM

start_probe() {
    kubectl create -f "$1" -o json >"$run/pod.json"
    uid=$(jq -er '.metadata.uid|select(type=="string" and length>0)' "$run/pod.json")
    pod=$(jq -er '.metadata.name|select(startswith("lab-net-"))' "$run/pod.json")
    kubectl wait --for=condition=Ready "pod/$pod" --timeout=120s
    own_probe
    kubectl get pod "$pod" -o json >"$run/ready"
}

sample() {
    date -u +%FT%TZ >"$run/$2.start"
    probe "$1" >"$run/$2.jsonl" 2>"$run/$2.stderr"
    verify_probe "$1" "$run/$2.jsonl"
}

if [ "$1" = overload ]; then
    . infra/local/lab/network/overload.sh
    overload
    exit 0
fi
start_probe infra/local/lab/network/probe.yaml
control_proxy proxies '{"name":"threads","listen":"127.0.0.1:8888","upstream":"api:8080","enabled":true}' >"$run/threads"
sample baseline baseline
for fault in delay reset pressure combined; do
    if [ "$fault" != pressure ]; then
        inject "$fault" >"$run/$fault.inject"
        verify_injection "$fault" "$run/$fault.inject"
    fi
    sample "$fault" "$fault"
    if [ "$fault" != pressure ]; then
        reset_proxy threads >"$run/$fault.reset"
    fi
    sample recovered "$fault-recovered"
done
