#!/bin/sh
# The OAuth clients consume these fixed local origins.
nyx=https://nyxid.test:28443
export site=https://app.test:28443
export consent_origin=$nyx
lab_identity_scope() {
    if [ "${KUBECONFIG:-}" != "${LAB_STATE:?}/kubeconfig" ] ||
        [ "${APP_DEV_STATE:-}" != "$LAB_STATE/identity" ] ||
        [ -L "$APP_DEV_STATE" ] || [ -L "$APP_DEV_STATE/keys" ]; then
        echo 'Run identity operations in the isolated lab only.' >&2
        return 2
    fi
}

lab_curl() {
    curl -q --noproxy '*' --globoff --proto '=https' \
        --resolve nyxid.test:28443:127.0.0.1 --resolve app.test:28443:127.0.0.1 \
        --cacert "${LAB_STATE:?}/ca.crt" "$@"
}

# Check the exact result. A transport failure is never a denial.
lab_response() {
    expected_status=$1
    shift
    actual_status=$(lab_curl --max-time 15 -sS -w '%{http_code}' "$@") || return
    if [ "$actual_status" != "$expected_status" ]; then
        printf 'Expected HTTP %s, received %s\n' "$expected_status" "$actual_status" >&2
        return 1
    fi
}
