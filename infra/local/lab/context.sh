#!/bin/sh
# The entrypoint pins the clients and owns the only permitted Docker socket.
fail() {
    printf 'Local lab: %s\n' "$*" >&2
    exit 2
}

check_context() {
    [ "$(kubectl config current-context)" = k3d-chrono-app-lab ] || fail 'unexpected context'
    [ "$(kubectl config view --minify -o jsonpath='{.clusters[0].cluster.server}')" = https://127.0.0.1:26443 ] ||
        fail 'expected a local Kubernetes API'
}

check_namespace() {
    uid=$(cat "$LAB_STATE/uid")
    current=$(kubectl get ns chrono-app-lab -o jsonpath='{.metadata.uid}:{.metadata.labels.lab}') || fail 'cannot verify namespace'
    [ -n "$uid" ] && [ "$current" = "$uid:chrono-app" ] ||
        fail 'namespace changed'
}

require_cluster() {
    [ "$DOCKER_HOST" = "unix://$HOME/.colima/chrono-app-lab/docker.sock" ] || fail 'foreign Docker host'
    [ "$KUBECONFIG" = "$LAB_STATE/kubeconfig" ] || fail 'foreign kubeconfig'
    [ "$(cat "$LAB_STATE/owner")" = "${common:?missing checkout identity}" ] || fail 'foreign lab'
    clients || fail 'unverified clients'
    check_context
    check_namespace
    [ "$(kubectl config view --minify -o jsonpath='{.contexts[0].context.namespace}')" = chrono-app-lab ] || fail 'wrong namespace'
}

# A persisted Ready condition can predate the VM boot. A k3s agent can
# also register and then exit before its first lease renewal.
wait_for_heartbeats() {
    kubectl get leases -n kube-node-lease --watch-only --output-watch-events \
        --request-timeout=180s -o 'jsonpath={.type} {.object.metadata.name}{"\n"}' |
    (
        for round in 1 2; do
            pending=':server-0:agent-0:agent-1:agent-2:'
            while [ "$pending" != : ]; do
                read -r event node || exit 1
                [ "$event" = MODIFIED ] || continue
                case "$node" in
                    k3d-chrono-app-lab-server-0|k3d-chrono-app-lab-agent-[012])
                        id=${node#k3d-chrono-app-lab-}
                        case "$pending" in
                            *":$id:"*) pending=${pending%%":$id:"*}:${pending#*":$id:"} ;;
                        esac ;;
                esac
            done
        done
    )
}
