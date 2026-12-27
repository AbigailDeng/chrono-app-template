#!/bin/sh
set -eu
. infra/local/lab/images.sh
actual=1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef
check_digest "sha256:$actual"
for invalid in "" "sha256:" "$actual" "sha256:${actual}0" "sha256:${actual%?}" "sha256:z${actual%?}"; do
    if check_digest "$invalid"; then exit 1; fi
done
git() {
    case "$*" in
        "diff --quiet old new -- .dockerignore api/Dockerfile api/Cargo.toml api/Cargo.lock api/src app.config.json locales.json web docs/architecture.md docs/architecture.zh.md docs/quickstart.md docs/quickstart.zh.md docs/identity.md docs/identity.zh.md docs/deployment.md docs/deployment.zh.md")
            return "$status" ;;
        *) return 99 ;;
    esac
}
for status in 0 1 128; do
    code=0
    same_sources old new || code=$?
    [ "$code" = "$status" ]
done
printf 'Image input checks passed.\n'
. infra/local/lab/node.sh
DOCKER_HOST=unix://$HOME/.colima/chrono-app-lab/docker.sock
node=k3d-chrono-app-lab-agent-0
label=chrono-app-lab
restarted=no
kubectl() {
    case "$*" in
        "get node $node -o jsonpath={.metadata.labels.lab-role}") printf worker ;;
        "wait --for=condition=Ready node/$node --timeout=90s") return 0 ;;
        *) return 99 ;;
    esac
}
docker() {
    case "$*" in
        "inspect -f {{.Id}} {{.State.Running}} {{index .Config.Labels \"k3d.cluster\"}} {{index .Config.Labels \"k3d.role\"}} $node")
            printf '%s true %s agent' "$actual" "$label" ;;
        "inspect -f {{.State.StartedAt}} $actual") printf '%s' "$restarted" ;;
        "restart --timeout 10 $actual") restarted=yes; return "$status" ;;
        *) return 99 ;;
    esac
}
if restart_worker k3d-chrono-app-lab-server-0; then exit 1; fi
label=other
if restart_worker "$node"; then exit 1; fi
[ "$restarted" = no ]
label=chrono-app-lab
status=124
code=0
restart_worker "$node" >/dev/null || code=$?
[ "$code" = 124 ]
restarted=no
status=0
restart_worker "$node" >/dev/null
[ "$restarted" = yes ]
printf 'Worker ownership checks passed.\n'

# Never contact a real cluster. Exercise the same preflight as the lab.
. infra/local/lab/context.sh
common=/mock/git
LAB_STATE=$common/chrono-app/reliability
KUBECONFIG=$LAB_STATE/kubeconfig
cat() {
    case "$1" in
        "$LAB_STATE/owner") printf '%s' "$owner" ;;
        "$LAB_STATE/uid") printf '%s' "$expected_uid" ;;
        *) exit 99 ;;
    esac
}
kubectl() {
    case "$*" in
        'config current-context') printf '%s' "$context" ;;
        'config view --minify -o jsonpath={.clusters[0].cluster.server}') printf '%s' "$endpoint" ;;
        'config view --minify -o jsonpath={.contexts[0].context.namespace}') printf '%s' "$namespace" ;;
        'get ns chrono-app-lab -o jsonpath={.metadata.uid}:{.metadata.labels.lab}') printf '%s' "$observed" ;;
        *) exit 99 ;;
    esac
}
clients() { return "$client_rc"; }
owner=$common
expected_uid=isolated
observed=isolated:chrono-app
context=k3d-chrono-app-lab
namespace=chrono-app-lab
endpoint=https://127.0.0.1:26443
client_rc=0
require_cluster
for problem in owner socket kubeconfig digest context endpoint label uid empty namespace; do
    rc=0
    (
        case "$problem" in
            owner) owner=/other ;;
            socket) DOCKER_HOST=unix:///other ;;
            kubeconfig) KUBECONFIG=/other ;;
            digest) client_rc=1 ;;
            context) context=other ;;
            endpoint) endpoint=https://example.invalid ;;
            label) observed=isolated:other ;;
            uid) observed=replaced:chrono-app ;;
            empty) expected_uid=; observed=:chrono-app ;;
            namespace) namespace=default ;;
        esac
        require_cluster
    ) 2>/dev/null || rc=$?
    [ "$rc" = 2 ] || { echo "Preflight missed $problem" >&2; exit 1; }
done
printf 'Lab target checks passed.\n'

# The API can keep Ready=True across a VM stop. Require two new heartbeats
# per node. Unrelated events, stale lease deletion and EOF cannot satisfy it.
kubectl() {
    [ "$*" = 'get leases -n kube-node-lease --watch-only --output-watch-events --request-timeout=180s -o jsonpath={.type} {.object.metadata.name}{"\n"}' ] || return 99
    for round in 1 2; do
        for id in server-0 agent-0 agent-1 agent-2; do
            if [ "$id" = agent-2 ] && [ "$round" = 2 ] && [ "$scenario" = stale ]; then
                printf 'DELETED k3d-chrono-app-lab-agent-2\nMODIFIED other\n'
            else
                printf 'MODIFIED k3d-chrono-app-lab-%s\n' "$id"
            fi
        done
    done
}
docker() {
    case "$*" in
        "inspect -f {{.State.Status}} {{.State.StartedAt}} k3d-chrono-app-lab-"*)
            if [ "$scenario" = restart ] && [ "$4" = k3d-chrono-app-lab-agent-2 ]; then
                printf 'restarting old'
            else
                printf 'running boot'
            fi ;;
        *) return 99 ;;
    esac
}
for scenario in stale restart; do
    if wait_for_heartbeats; then echo "Accepted $scenario" >&2; exit 1; fi
done
scenario=live
wait_for_heartbeats
printf 'Fresh node heartbeat checks passed.\n'
