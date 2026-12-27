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
