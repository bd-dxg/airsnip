# 53. exe 代码签名改由 SignPath 在 CI 内完成（Authenticode）

- 状态：已采纳（v1.1.3-beta.1；测试证书阶段，正式证书待 SignPath 导入）
- 影响范围：`.github/workflows/release.yml`（新增上传 / 签名 / 覆盖三步）、
  `.github/signpath/artifact-config.xml`（新增）
- 相关：ADR 0018（自动更新与清单签名）、ADR 0021（`+crt-static`，同样关于「用户机器上能不能直接跑」）、
  `scripts/package.ps1`、`scripts/gen-latest-json.ps1`

## 背景

发布的 `airsnip.exe` 一直是**未签名**的：Windows 下载 SmartScreen 提示「未知发布者」，
企业策略里「只允许签名程序」的机器直接拦掉。用户拿到的包没有可验证的发布者身份，
也没有「程序被改动过」的加密证据。

自建签名有两个现实障碍：证书要按年付费；私钥一旦放进 CI（哪怕只是 secret），
就等于把「谁能让这个发布者签名」的权力交给了仓库的任何有写权限的人。
SignPath Foundation 给 OSS 项目免费签名，私钥留在 SignPath 的 HSM 里、CI 只提交请求，
正好避开这两点。

## 决策

### 1. 签名在 CI 内完成，位置在打包与清单生成之前

顺序是这条决策里唯一不能弄错的地方：

```
cargo build → 上传未签名 exe → SignPath 签名 → 覆盖 target/release/airsnip.exe
            → package.ps1 -SkipBuild → gen-latest-json.ps1 → 上传 Release
```

签名会改变 exe 的字节。`gen-latest-json.ps1` 里的 `sha256` 是客户端自动更新时**逐字节**校验的对象，
`package.ps1` 打的 zip 里装的也是这个 exe。先算哈希再签名，结果是「清单哈希对不上」
和「zip 里装的是未签名 exe」，两个错误都不会在 CI 里报出来，只会在用户更新时炸。

### 2. 只签一次，复制两份

`package.ps1` 产出的 zip 与自动更新用的裸 exe 内容相同，签名只对上传的那一个 exe 做，
签名后覆盖回 `target/release/airsnip.exe`，后续打包照旧。**不**分别签两次
（两次签名的时间戳不同，两份文件字节会不同，反而增加「两个产物哈希不一致」的歧义）。

`package.ps1` 的三项守门（体积 / 图标 / PE 导入表）继续对**签名后**的文件跑，一项不减：
Authenticode 签名留在 PE 的证书表里（约 +5 KB，1.91 MB → 不会被 5 MB 红线影响），
不改导入表、不改图标资源，所以这三项断言仍然成立。

### 3. artifact 配置：单个 PE 文件，不套 ZIP

GitHub 的 `upload-artifact` 默认把文件打成 zip，SignPath 文档的示例因此以 `zip-file` 为根。
这里改用 `archive: false` + `skip-decompress: true`，根元素是 `pe-file`：
少一层「解压 → 签名 → 重压」，也少一处「zip 内路径写错」的失败面。
两处必须配对（改一个不改另一个，SignPath 会报找不到 `airsnip.exe`）。

XML 存一份在 `.github/signpath/artifact-config.xml` 留档，**生效的是 SignPath 后台那份**，
改的时候两边同步。

### 4. 策略 slug：先 `test-signing`，正式证书到位后换 `release-signing`

现在只有自签名测试证书签出来的包在 Windows 上仍显示「未知发布者」——这是**对的**，
它的用途是先把链路（连接器 / origin 校验 / 提交时序）跑通，让 SignPath 复核配置。
正式证书导入后只改 `env.SIGNPATH_SIGNING_POLICY_SLUG` 一处。

## 后果与已知边界

- **发版必须走 CI**：手工 `package.ps1` + `gh release upload` 产出的包没有签名。
  本地流程保留，但只用于出测试包 / 验证，不再作为发布入口。
- **每次构建的签名字节都不同**（时间戳随签名时间变），所以任何「和上次哈希对比」的
  做法都不成立；清单哈希只能由同一次 CI 运行算出。
- **origin 校验按分支名**：我们是推 tag 触发，`refs/tags/v1.2.0` 与 allowed branch
  `main` 不是一回事。若报 origin 校验失败，先看这里，再决定是放宽策略还是把 tag 场景单独配一条策略。
- **SmartScreen 信誉需要积累**：换新证书的初期仍可能提示，属平台行为，不在本决策能解决的范围。
- 签名不覆盖文档与第三方声明，它们仍是纯文本；也不给 zip 本身签（zip 无 Authenticode 语义）。

## 待办

- 后台：建 project / artifact configuration / 三条策略，装 SignPath GitHub App，
  CI 用户设为 Submitter 并生成 `SIGNPATH_API_TOKEN`。
- 代码：`env.SIGNPATH_ORGANIZATION_ID` 仍是占位符，跑通前必须填上。