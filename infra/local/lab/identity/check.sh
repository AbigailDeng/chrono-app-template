#!/bin/sh
set +x
set -eu
umask 077
export APP_DEV_STATE="${LAB_STATE:?}/identity"
. infra/local/lab/identity/https.sh
lab_identity_scope
case ${1:-check} in
    session) exec sh infra/local/login.sh session ;;
    check) ;;
    *) exit 2 ;;
esac
work=$(mktemp -d "$APP_DEV_STATE/check.XXXXXX")
trap 'rm -rf "$work"' EXIT
trap 'exit 130' HUP INT TERM

openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes \
    -subj "/CN=Unrelated test CA" -days 1 -keyout "$work/other.key" -out "$work/other.crt" \
    -addext 'basicConstraints=critical,CA:TRUE,pathlen:0'
for host in app.test nyxid.test; do
    if lab_curl --max-time 10 -s --cacert "$work/other.crt" -o /dev/null "https://$host:28443/"; then
        echo 'Unexpected trust in unrelated CA' >&2
        exit 1
    else
        status=$?
        [ "$status" -eq 60 ] || { echo "$host: expected TLS rejection, got curl $status" >&2; exit 1; }
    fi
    openssl s_client -connect 127.0.0.1:28443 -servername "$host" -verify_hostname "$host" \
        -verify_return_error -CAfile "$LAB_STATE/ca.crt" </dev/null >"$work/peer"
    openssl x509 -in "$work/peer" -out "$work/peer.crt"
    cmp "$APP_DEV_STATE/tls.crt" "$work/peer.crt"
done
# Test the hostname independently with the correct trust root and leaf.
if openssl verify -CAfile "$LAB_STATE/ca.crt" -verify_hostname unrelated.test \
    "$APP_DEV_STATE/tls.crt" >"$work/hostname" 2>&1; then
    echo 'Unexpectedly accepted the wrong hostname' >&2
    exit 1
fi
grep -qi 'hostname mismatch' "$work/hostname" || exit 1
openssl x509 -in "$APP_DEV_STATE/tls.crt" -noout -serial -dates
lab_curl --max-time 10 -fsS "$site/zh/" -o "$work/home"
grep -qi '<!doctype html' "$work/home"
lab_curl --max-time 10 -fsS "$site/api/v1/threads?space=public" -o "$work/discussions"
jq -e '(.threads | type == "array") and all(.threads[]; .visibility == "public")' "$work/discussions" >/dev/null
lab_curl --max-time 10 -fsS "$site/api/app" -o "$work/app"
jq -e --slurpfile config app.config.json 'contains($config[0])' "$work/app"
sh infra/local/login.sh lab
