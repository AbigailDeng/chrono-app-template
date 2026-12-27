#!/bin/sh
# Only the isolated replica's loopback MongoDB path is changed.
storage_delay() {
    case "$1" in 300|3000) ;; *) return 2 ;; esac
    control_proxy proxies/storage/toxics \
        '{"name":"stall","type":"latency","stream":"downstream","attributes":{"latency":'"$1"',"jitter":0}}'
}

verify_batch() {
    rows=$(jq -ser '
        select(length==17 and .[0].type=="health" and .[0].body.status=="ok" and .[0].status=="200") |
        .[1:] | select((map(.file)|unique|length)==16) |
        .[] | select(.type=="read" and .body.threads[0].title=="Lab thread 10000" and
                      .body.threads[0].visibility=="public") |
        [.status,.body.threads[0].id,(.seconds*1000|floor)] | @tsv' "$1") || return
    reads=0
    queued=0
    while read -r http item ms; do
        verify_response delay 0 "$http" "$item" "$ms" || return
        reads=$((reads + 1))
        if [ "$ms" -ge 600 ]; then queued=$((queued + 1)); fi
    done <<EOF
$rows
EOF
    [ "$reads" -eq 16 ] && [ "$queued" -gt 0 ] || return 1
    printf 'reads=%s delayed_by_two_intervals=%s\n' "$reads" "$queued"
}

overload() {
    : "${run:?}"
    . infra/local/lab/storage/common.sh
    primary=$(mongo_primary)
    kubectl create --dry-run=client -f infra/local/lab/network/probe.yaml -o json >"$run/template"
    # Reuse the lab build and its public CA only. No OAuth secrets, service
    # selectors or cluster-wide connection settings are copied.
    jq -e --slurpfile deployments "$run/deployments" --arg primary "$primary" '
        ($deployments[0].items[] | select(.metadata.name=="api").spec.template.spec.containers[0]) as $api |
        .spec as $probe |
        .metadata.labels["app.kubernetes.io/name"]="lab-overload" |
        .spec.securityContext.fsGroup=10001 |
        .spec.volumes=[{name:"samples",emptyDir:{sizeLimit:"8Mi"}},
            {name:"trust",configMap:{name:"lab-root",items:[{key:"ca.crt",path:"ca.crt"}]}}] |
        .spec.initContainers=[
            ($probe.containers[0] + {restartPolicy:"Always"}),
            ($probe.containers[1] | del(.readinessProbe) | .name="wire" |
                .command=["curl","-q","--noproxy","*","-fsS","--retry-connrefused","--retry","2","--max-time","5","-H","Content-Type: application/json",
                    "-d",({name:"storage",listen:"127.0.0.1:27018",upstream:$primary,enabled:true}|tojson),
                    "http://127.0.0.1:8474/proxies"])
        ] |
        .spec.containers=[
            ($probe.containers[1] | .volumeMounts=[{name:"samples",mountPath:"/samples"}]),
            ($api | del(.lifecycle,.envFrom) | .securityContext.runAsUser=65532 |
                .volumeMounts=[{name:"trust",mountPath:"/trust",readOnly:true}] |
                .env=[{name:"MONGODB_URI",value:"mongodb://127.0.0.1:27018/chrono_app?directConnection=true&heartbeatFrequencyMS=500&connectTimeoutMS=5000"}])
        ]' "$run/template" >"$run/isolated"
    start_probe "$run/isolated"
    jq -e --slurpfile images "$run/images.json" '
        any(.status.containerStatuses[]; .name=="api" and .imageID==$images[0].api.config and .ready)' "$run/ready"
    sample local-baseline baseline

    storage_delay 300 >"$run/busy.inject"
    verify_injection busy "$run/busy.inject"
    date -u +%FT%TZ >"$run/busy.start"
    kubectl exec -i "${pod:?missing overload probe}" -c client -- sh -s -- busy <infra/local/lab/network/burst.sh >"$run/busy.jsonl" 2>"$run/busy.stderr"
    verify_batch "$run/busy.jsonl" >"$run/busy.summary"
    reset_proxy storage >"$run/busy.reset"
    sample local-recovered busy-recovered

    # The template has no per-route 429/504 policy. Observe the client deadline
    # separately from an explicit database_unavailable response by the API.
    storage_delay 3000 >"$run/deadline.inject"
    verify_injection deadline "$run/deadline.inject"
    sample deadline deadline
    control_proxy proxies/storage '{"enabled":false}' >"$run/unavailable.inject"
    jq -e '.enabled==false' "$run/unavailable.inject"
    sample unavailable unavailable
    reset_proxy storage >"$run/unavailable.reset"
    sample local-recovered recovered
}
