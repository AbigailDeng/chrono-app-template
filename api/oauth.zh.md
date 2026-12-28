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

API 将 `nyxid-client` 0.5.0 和 `nyxid-api` 0.1.0 固定到 NyxID 修订 `582d5aec792025e3f37bca31e5263017058014c0`，共用同一个 client 包并选择 AWS-LC 签名后端。两者复用应用的 HTTP 客户端，包括 TLS 配置、拒绝重定向和八秒时限。管理接口响应另有 20 MiB 上限。

OIDC 发现仍提供各端点。`start_sign_in` 生成授权请求、state、nonce 和 PKCE 材料，原有加密 flow 元组保存这些内容。模板先选出唯一匹配的公钥，再用 `verify_id_token` 验证支持的 ID token。缺少 key ID 或使用旧式非 JWT type 标头的令牌沿用原验证器；库拒绝签名或声明后绝不会回退。

模板保留授权码交换、授权方与主体检查、会话期限、加密 Cookie、授权存储和退出行为。库的 `finish_sign_in` 不暴露这些策略所需的全部原始声明。既有会话、授权记录和待完成登录的 flow 元组格式不变，不新增刷新令牌流程。

个人连接清单、目录查询和托管目录链接创建使用类型化管理接口，每个已验证调用者单独创建客户端。仅含元数据的清单或畸形所有权证据不会获得授权。链接只创建一次，响应丢失也不重发。组织授权、委托、userinfo 和 introspection 保留既有调用者凭据与检查。
