#!/bin/sh
set -eu
. infra/local/lab/storage/common.sh
# Seed only this lab's synthetic public records. Never replace unrelated threads.
query='{"count":"discussionThreads","query":{"labFixture":"threads-v1","visibility":"public"}}'
count_threads() {
    rows=$(mongo_command "$mongo_uri" chrono_app "$query")
    printf '%s\n' "$rows" | jq -er 'select(.ok == 1) | .n'
}
case $(count_threads) in
    10000) echo "10,000 public threads already seeded"; exit 0 ;;
    0) ;;
    *) echo "Unexpected partial seed, preserve for diagnosis" >&2; exit 2 ;;
esac
sample=$(mktemp "$LAB_STATE/threads.XXXXXX")
trap 'rm -f "$sample"' EXIT
# Use a deterministic 24-digit ID, including 0x2710 for the last row.
jq -nc 'def hex: if . < 16 then . as $v | "0123456789abcdef"[$v:$v+1] else
    ((. / 16 | floor | hex) + (. % 16 | hex)) end;
    range(1;10001) as $n |
    {"$date":{"$numberLong":((1765000000000+$n)|tostring)}} as $at |
    {_id:{"$oid":(("0"*24)+($n|hex))[-24:]},labFixture:"threads-v1",
    ownerType:"personal",ownerId:"fixture",author:{subject:"fixture",name:"Local fixture"},
    title:("Lab thread "+($n|tostring)),visibility:"public",body:"Public test thread",
    comments:[],commentCount:0,createdAt:$at,updatedAt:$at}' >"$sample"
kubectl exec -i mongo-0 -- mongoimport --uri "mongodb://$members/chrono_app?replicaSet=lab" \
    --collection discussionThreads --stopOnError --writeConcern '{"w":"majority","j":true}' <"$sample"
[ "$(count_threads)" = 10000 ]
