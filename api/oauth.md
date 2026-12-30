# Sign visitors in with NyxID

**English** · [简体中文](oauth.zh.md)

**Account → Sign in with NyxID** uses OpenID Connect's authorization code flow. After sign-in the page shows the user identity NyxID confirmed. Each deployment registers its own OAuth client. Agents calling the API through NyxID use a separately registered connection. [API registration](README.md)

## Register an OAuth client

Set `APP_URL` to the HTTPS site origin returned by chrono-cd, without the trailing slash. For an organization app add `--org <your organization UUID>` to the registration command. Sign in to the NyxID CLI and use the same Bash session for the commands on this page so the variables and temporary directory stay available.

```bash
set +x
umask 077
oauth_dir=$(mktemp -d)
nyxid developer-app create --name 'My Nyx app' --client-type confidential \
  --redirect-uri "$APP_URL/api/auth/nyxid/callback" --allowed-scopes 'openid profile' \
  --delegation-scopes '' --broker-capability false --terminal --output json > "$oauth_dir/client.json"
```

`id` is the public client ID. Store the `client_secret` with the API. The official NyxID provider supports S256 PKCE, RS256 signatures and `client_secret_post`. For a self-hosted NyxID instance, set `NYXID_OAUTH_DISCOVERY_URL` on the API to its HTTPS discovery document.

## Configure chrono-cd

Set `CD_PROJECT`, `CD_APP` and `API_SERVICE` to your deployment values. The API service is the one with route `/api` in the create artifact. Set `CD_ORG` for an organization app. The following commands store two secrets, read the current generation and secret names, then merge the client's public configuration and declarations into the service spec.

```bash
(
  set -euo pipefail
  app_path="api/v1/projects/$CD_PROJECT/apps/$CD_APP"
  scope=""
  if [[ -n "${CD_ORG:-}" ]]; then scope="?org_id=$CD_ORG"; fi
  openssl rand -base64 32 > "$oauth_dir/cookie-key"
  jq --rawfile key "$oauth_dir/cookie-key" \
    '{NYXID_OAUTH_CLIENT_SECRET:.client_secret,NYXID_OAUTH_ENCRYPTION_KEY:($key|rtrimstr("\n"))}' \
    "$oauth_dir/client.json" |
    nyxid proxy request chrono-cd "$app_path/services/$API_SERVICE/secrets$scope" \
      --method PUT --data - --output json
  nyxid proxy request chrono-cd "$app_path$scope" --output json > "$oauth_dir/app.json"
  jq --arg svc "$API_SERVICE" --arg origin "$APP_URL" --slurpfile client "$oauth_dir/client.json" \
    '{services:{($svc):{env:{PUBLIC_BASE_URL:$origin,NYXID_OAUTH_CLIENT_ID:$client[0].id},
      secret_keys:(((.spec.services[$svc].secret_keys // []) +
        ["NYXID_OAUTH_CLIENT_SECRET","NYXID_OAUTH_ENCRYPTION_KEY"]) | unique)}}}' "$oauth_dir/app.json" |
    nyxid proxy request chrono-cd "$app_path$scope" --method PATCH \
      --header "If-Match:$(jq -r .generation "$oauth_dir/app.json")" --data - --output json
)
```

Move the secrets you need to keep to your secrets manager, then remove the temporary files. Rotating the cookie key invalidates existing browser sessions. If CI/CD is enabled, refresh the deployment credential's scope against the new spec. [Deployment credential scope](../infra/chrono-cd/credentials.md)

Open `/en/account` and sign in. The page shows the verified account. For local development, register the exact callback on a test client and set `PUBLIC_BASE_URL=http://localhost:5173`.

## Use organization discussions

Open **Discussions** and select one of your organizations. The API requests `openid profile` at sign-in. Its encrypted HttpOnly cookie holds the verified subject, optional display name and an opaque reference to a server-side grant. The browser session lasts at most one hour and expires sooner if the ID token expires.

The API encrypts the OAuth access token in MongoDB’s `discussionOAuthGrants` collection. The grant is bound to the subject, client and deployment, and expires by the earlier of the session and access-token expiries. MongoDB removes expired records through a TTL index. The API checks expiration before use, verifies the token’s subject at `/oauth/userinfo` and requests the current organization list or role from NyxID. If an earlier session has only a profile, sign in again to use organization spaces. If NyxID cannot verify a role, operations that require it are unavailable. [Discussion permissions](README.md#discussion-spaces)

Account also uses this grant when you click **Add to my NyxID**. The API reads your personal connections and requests a hosted confirmation link when needed. [Service registration](README.md#let-people-add-the-deployment-to-their-own-nyxid)

Choose **Sign out** in Account to delete the server-side grant and clear this site's browser session. If MongoDB is temporarily unavailable when deleting the grant, sign-out returns 503 and can be retried after recovery.

## Rust library integration

The [API manifest](Cargo.toml) pins `nyxid-client` and `nyxid-api` to the same NyxID commit. To upgrade, set both `rev` values to the same full published commit hash. From the repository root run `cargo update --manifest-path api/Cargo.toml -p nyxid-client -p nyxid-api`. Review both sources and versions in [Cargo.lock](Cargo.lock), run `cargo test --locked --manifest-path api/Cargo.toml` and commit both files together.

The API shares one `nyxid-client` instance for sign-in and one for the proxy. Each has its own issuer and key address. The API reads and validates the configured discovery document for sign-in. It seals the complete `SignInMemory` from `start_sign_in` and the language in a ten-minute flow cookie. `finish_sign_in` checks the callback, exchanges the code and verifies the ID token. ID tokens without a `kid` or with a custom type are refused. A sign-in in progress during an update may need to restart. Existing sessions and saved grants keep their formats and lifetimes.

When it opens a saved grant, the API calls `access_token` for this site's client and checks the session subject. For live profile checks, `profile` compares the subject with UserInfo. The permissions editor uses `confirm` for current claims. The API sends the client secret only to an introspection endpoint on the token endpoint’s origin. The shared `nyxid-api` client uses each caller’s credential for accounts, organizations, membership, service accounts, personal connections and catalog links.

Both libraries use the app's HTTP client and TLS settings with redirects disabled. Each request has eight seconds including the body. Read-only GETs for public keys or organization data may retry once if no headers arrive within four seconds. `GET /api/v1/keys` can provision services, so it uses the full eight-second budget for one attempt. POSTs are also sent once. Management responses are limited to 20 MiB.
