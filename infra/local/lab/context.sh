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

# A node can renew its lease once and then restart on a changed Docker IP.
# Match two notifications from the same running container start, per node.
wait_for_heartbeats() {
    kubectl get leases -n kube-node-lease --watch-only --output-watch-events \
        --request-timeout=180s -o 'jsonpath={.type} {.object.metadata.name}{"\n"}' |
    (
        seen='|'
        pending=':server-0:agent-0:agent-1:agent-2:'
        while [ "$pending" != : ]; do
            read -r event node || exit 1
            [ "$event" = MODIFIED ] || continue
            case "$node" in
                k3d-chrono-app-lab-server-0|k3d-chrono-app-lab-agent-[012]) ;;
                *) continue ;;
            esac
            id=${node#k3d-chrono-app-lab-}
            case "$pending" in *":$id:"*) ;; *) continue ;; esac
            boot=$(docker inspect -f '{{.State.Status}} {{.State.StartedAt}}' "$node") || exit 1
            case "$boot" in 'running '?*) ;; *) continue ;; esac
            case "$seen" in
                *"|$id-$boot|"*) pending=${pending%%":$id:"*}:${pending#*":$id:"} ;;
                *) seen="$seen$id-$boot|" ;;
            esac
        done
    )
}
