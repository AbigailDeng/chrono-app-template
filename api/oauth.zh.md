# 让访客使用 NyxID 登录

[English](oauth.md) · **简体中文**

示例站的 **Account → Sign in with NyxID** 使用 OpenID Connect 授权码流程。登录成功后，页面显示 NyxID 确认的用户身份。部署自己的应用时，使用自己的 OAuth 客户端；Agent 经代理调用 API 的连接另按[服务注册指南](README.zh.md)登记。

## 注册 OAuth 客户端

将 `APP_URL` 设为 chrono-cd 返回的 HTTPS 站点根地址，末尾去掉斜杠。组织应用在下面的注册命令加入 `--org <自己的组织 UUID>`。已登录 NyxID 的终端可以使用以下命令。请在同一个 Bash 会话中执行本页命令，以便临时目录及变量继续有效。

```bash
set +x
umask 077
oauth_dir=$(mktemp -d)
nyxid developer-app create --name 'My Nyx app' --client-type confidential \
  --redirect-uri "$APP_URL/api/auth/nyxid/callback" --allowed-scopes 'openid profile' \
  --delegation-scopes '' --broker-capability false --terminal --output json > "$oauth_dir/client.json"
```

`id` 是公开的客户端 ID，`client_secret` 只交给 API。官方 NyxID 提供 S256 PKCE、RS256 签名和 `client_secret_post`。自托管 NyxID 可通过 API 环境变量 `NYXID_OAUTH_DISCOVERY_URL` 指向其 HTTPS OIDC 发现文档。

## 配置 chrono-cd

设好自己的 `CD_PROJECT`、`CD_APP`、`API_SERVICE`（创建工件中路由为 `/api` 的服务名），组织应用再设置 `CD_ORG`。在 API 服务存入两项密钥，然后将公开配置和密钥名称加入规格。下例读取当前 generation 和完整密钥名称，保留已有配置。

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

将需要留存的密钥移入自己的密钥管理器，然后删除本次临时文件。更换 Cookie 密钥会使既有网页会话失效。若仓库已启用自动部署，按[更新部署 Key 权限](../infra/chrono-cd/credentials.zh.md)从新规格刷新受限权限。

打开 `/zh/account` 完成登录，账户页会显示已核验的账号。本地开发可以使用 `PUBLIC_BASE_URL=http://localhost:5173`，并在测试客户端登记完全相同的回调地址。

## 使用组织讨论区

打开**讨论区**并选择自己所属的组织。登录时 API 申请 `openid profile`。加密的 HttpOnly Cookie 保存已验证的主体、可用的显示名称和指向服务端授权记录的随机标识。浏览器会话最长一小时，ID token 提前到期时会话随之结束。

API 将 OAuth 访问令牌加密存入 MongoDB 的 `discussionOAuthGrants` 集合。授权绑定主体、客户端和当前部署，有效期取会话与访问令牌中较早到期者。MongoDB 通过 TTL 索引清理过期记录。API 在使用前检查到期时间，向 `/oauth/userinfo` 核对令牌主体，再向 NyxID 读取当前组织列表或角色。仅含个人资料的旧会话可重新登录以打开组织讨论区。NyxID 无法核验角色时，依赖该角色的操作暂停。[讨论区权限](README.zh.md#讨论空间)

你在账户页点击「添加到我的 NyxID」时，API 也使用这份授权核对个人连接，并按需申请托管确认链接。[服务目录登记](README.zh.md#为个人用户开放添加入口)

在账户页选择**退出登录**，会删除服务端授权记录并清除本站浏览器会话。若删除授权时 MongoDB 临时不可用，退出操作会返回 503，待数据库恢复后可重新退出。

## Rust 库接入

[API 清单](Cargo.toml)将 `nyxid-client` 和 `nyxid-api` 固定到同一个 NyxID 提交。升级时，把两个 `rev` 改为同一已发布提交的完整哈希。在仓库根目录运行 `cargo update --manifest-path api/Cargo.toml -p nyxid-client -p nyxid-api`，核对 [Cargo.lock](Cargo.lock) 中两个包的来源和版本，运行 `cargo test --locked --manifest-path api/Cargo.toml`，一起提交清单和锁文件。

`nyxid-client` 分别为浏览器登录和代理请求维护一个共享客户端，各用自己的签发方和密钥地址。应用从配置的发现文档读取并检查登录端点。登录时把 `start_sign_in` 返回的完整 `SignInMemory` 和语言加密存入十分钟有效的 Cookie。`finish_sign_in` 核对回调、交换授权码并验证 ID token。没有 `kid` 或带自定义类型的 ID token 会被拒绝。更新期间正在登录的用户可能需要重新开始。原有会话和已保存授权继续有效，期限不变。

读取已保存授权时，API 用 `access_token` 限定本站的客户端并核对会话主体。需要当前资料时，`profile` 向 UserInfo 核对主体。权限编辑器用 `confirm` 读取当前声明，客户端秘密只发送到与令牌端点同源的内省端点。`nyxid-api` 按调用者凭据读取账户、组织、成员、服务账号和个人连接，并按需创建目录确认链接。

两个库共用应用的 HTTP 客户端、TLS 设置和禁止重定向的策略。每个请求的八秒时限包含响应体。公钥或组织资料等只读 GET 等待响应头满四秒时，可在剩余时间内重试一次。`GET /api/v1/keys` 可能开通服务，因此只发送一次，可使用完整的八秒时限。POST 也只发送一次。管理接口响应上限为 20 MiB。
