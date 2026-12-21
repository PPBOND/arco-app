# Arco Mobile

在手机上继续电脑里的 [Arco](https://github.com/PPBOND/arco) 会话。你可以查看实时回复、补充指令、审批工具调用、停止当前回合，也可以切换模型和推理强度。智能体在电脑上运行，项目文件也留在电脑上。

[下载 Android 测试版](https://github.com/PPBOND/arco-app/releases/tag/v0.1.1) · [所有版本](https://github.com/PPBOND/arco-app/releases) · [Android 构建指南](android/README.md) · [iOS 构建指南](ios/README.md)

## 安装与连接

| 平台 | 要求 | 安装方式 |
| --- | --- | --- |
| Android | Android 11 及以上，ARM64（`arm64-v8a`） | 从发布页的 **Assets** 下载以 `.apk` 结尾的文件，可用 `SHA256SUMS.txt` 校验 |
| iOS | iOS 17.5 及以上，iPhone 竖屏 | 在 macOS 上用 Xcode 构建，先在模拟器验证 |

> **升级提醒**　GitHub 上的 Android 测试版 v0.1.0 和 v0.1.1 使用不同的签名，无法直接覆盖安装。卸载会清除本机草稿和配对信息。请先保存未发送的内容，并确认能在电脑上重新配对。

当前 `main` 分支已支持深色外观，并延长了消息列表快速滑动后的滑行距离。上方的 v0.1.1 安装包尚未包含这两项更新。

### 通过中继连接（推荐）

**电脑端和中继服务都需要支持 V3。** 手机使用 `/v3/connect` 连接，无法接入 V2 中继。

1. 在电脑上打开 Arco，进入「设置 → 远程访问 → 添加设备」。
2. 在手机上点「添加电脑」，扫描二维码，或粘贴以 `ARCO1.` 开头的临时邀请。也可以粘贴包含邀请的完整链接。
3. 核对手机显示的中继地址。确认两端显示的 **5 组校验码** 一致，再在电脑上批准配对。
4. 点电脑名称查看会话，或在首页直接打开最近的会话。下次启动时，手机会尝试重连上次使用的电脑。

多台电脑可以共用一个中继。手机通过电脑公钥区分它们，中继只转发加密数据。

### 直接连接电脑

如果电脑已通过局域网、Tailscale Serve 或反向代理提供配对服务，可以扫描直连二维码或粘贴配对链接。检查目标地址、配对码和设备名称后再确认。

优先使用 HTTPS。只有私有或回环 IPv4 地址可以使用 HTTP，且每个地址都需要单独确认「我信任这个网络」。HTTP 传输的会话内容未加密。真机上请填写手机能访问的电脑地址，`127.0.0.1` 指向手机自身。

### 连接遇到问题时

| 现象 | 处理方法 |
| --- | --- |
| 电脑显示中继在线，手机仍连不上 | 检查手机、电脑和中继服务的协议版本。V3 要求电脑支持 `relayActionsV1`，握手不兼容时连接会停止 |
| 已在电脑上同意，手机仍显示等待 | 先重试连接。电脑已批准但回复丢失时，下次连接可以完成配对 |
| 电脑拒绝设备密钥 | 手机会停止自动重连并保留密钥。先手动重试，确认设备已被撤销后再移除电脑并重新配对 |
| 消息发出后断线，状态不确定 | 等重连后查看发送结果。手机会查询回执，只有手动选择「作为新消息发送」才会再次提交 |
| 某台电脑的输入框暂时不可用 | 检查是否有草稿或图片读取错误。为保护原有内容，客户端会暂停该电脑的编辑、发送和撤回，直到成功读回数据 |

## 在手机上使用

首页显示已配对的电脑和最多 3 条最近会话。进入电脑后，底部有四个入口。

| 入口 | 常用操作 |
| --- | --- |
| **会话** | 查看等你处理、运行中和最近的会话。点顶部搜索按钮查找标题或消息 |
| **项目** | 按最近活动或名称排序。展开项目查看会话，长按项目查看文件、Git 历史、工作流进度或已归档会话 |
| **归档** | 按时间从新到旧浏览已归档会话，也可在项目内单独查看和恢复 |
| **用量** | 查看各智能体的套餐、登录状态、已用额度和重置时间。会话菜单里的「用量」显示当前会话的详细数据 |

顶部可以切换电脑、打开设置或新建会话。返回时先回到会话列表，再回到电脑列表。设置里可以切换「跟随系统」「简体中文」和「English」，选择立即生效并保存在 `prefs.json`。智能体的回复、选项名称和文件名保留原文。

### 切换外观

进入电脑后，在「设置 → 外观」选择「跟随系统」「浅色」或「深色」。手机默认跟随系统，也可以单独指定应用的外观。切换立即生效，重启后保留选择。

深色模式采用与 Kettu 相同的近黑背景、深灰卡片和浅色正文。聊天、代码、输入栏和设置会一起切换，图片保留原色。

### 发送、补充和停止

| 当前状态 | 操作 |
| --- | --- |
| 空闲 | 输入消息，点箭头发送 |
| 正在运行，输入框为空 | 点黑色圆形按钮中的白色方块，停止当前回合 |
| 正在运行，已输入内容 | 闪电表示立即补充到当前回合，队列图标表示下一回合再发。旁边仍可单独停止 |
| 希望自己选发送方式 | 在手机上长按发送按钮，选择立即发送或排队 |
| 有消息在排队 | 点输入框上方的队列条，可逐条立即送入、撤回或取回编辑 |

电脑会根据智能体能力和当前状态决定能否立即接收补充。等待审批时，消息可能进入队列。若立即送入被拒绝，原消息会保留在队列。停止普通会话通常会清空队列，因此有排队消息时会先询问。回合或队列变化后需要重新确认。

### 模型、推理强度与权限

- 点输入框下方的模型名称，切换模型和推理强度。面板先列出最多 4 个模型，始终保留当前选择，其他模型可从「更多模型」进入。修改推理强度后面板保持打开。
- 点盾牌查看访问模式。较窄的屏幕会收起权限文字。放宽权限的选项用红色标记，选择后需要确认。
- 可用选项由智能体提供。更改等待确认时保留原值，运行中修改可能从下一回合生效。新建会话时，额度使用达到 90% 或耗尽的智能体会有提示。
- 输入栏下方显示电脑、项目、中继往返延迟、额度使用和上下文占用。弹出软键盘后，这一行会收起。

### 阅读和管理消息

- **翻阅历史**　会话先加载最新 100 项，向上翻阅时按页补齐。长消息分段排版，加载更早的历史时尽量保持当前阅读位置。滑动中再次按住可停止，点向下箭头回到最新消息。
- **查看执行过程**　连续的思考和工具调用折叠成一行摘要，展开后可逐步查看输出。代码和工具输出使用等宽字体。Markdown 表格按行转成列表，三级及更低标题按二级标题显示，任务框用 ✓ 和 ○ 表示。
- **长按消息**　可复制内容。回合结束后，支持相应操作的智能体还可以从该处创建分支、从这里编辑或回退文件。编辑会移除该条消息及其后的回合，确认前请仔细核对。文件回退支持预览时会先列出受影响的文件，关闭弹窗不会中止正在执行的回退。
- **点会话标题**　可以搜索尚未加载的历史、使用当前上下文单独提问、创建整段会话的分支，或打开父会话和子会话。单独提问不会打断当前回合。
- **引用文件和命令**　输入 `@` 查找智能体提供的条目和项目文件。点「＋」选择斜杠命令会把 `/name` 填入草稿开头，已有命令会被替换。检查后再发送。

### 图片与附件

支持图片输入的智能体可以从系统相册选择图片。每条消息最多 4 张，图片长边缩放到不超过 1568 像素，以 JPEG 随消息发送。发送前图片保留在草稿中。

会话可在正文中显示消息附图、工具返回的图片、Markdown 内嵌图片和电脑允许读取的项目图片。点缩略图可全屏查看。后台解码支持 JPEG、静态 PNG、GIF 和 WebP，动图只显示首帧。手机不会自动下载外部网址指向的图片。

附加电脑上的项目文件时，输入框会插入 `@路径` 引用，智能体在电脑端读取文件。移除附件只清理自动插入的引用，保留手动输入的内容。

### 项目、搜索和工作流

- **项目列表**　根据跨项目最近 100 条会话生成。展开一个项目可看最多 5 条，优先显示需要处理和运行中的会话。进入项目可按置顶、今天、昨天、本周和月份查看。日期按手机当前时区划分，周一为一周的开始。
- **新建会话**　可从最近的会话继续，或选择项目、文件夹和智能体。项目卡片显示目录、Git 分支和未提交文件数。智能体列表优先显示前 4 个和当前选择，其余可从「全部」进入。草稿按所选目录保存。
- **文件夹**　可浏览项目子目录、工作树和其他已知项目。项目以外的工作树需要先在电脑上添加为项目。电脑负责检查所选目录是否允许访问。
- **工作流**　长按项目，打开「工作流进度」。点开运行记录查看各步骤的状态。步骤关联了会话时，可以进入会话查看消息和工具执行记录。
- **搜索**　停止输入约 250 毫秒后，电脑会搜索标题和正文，结果包含匹配的上下文。新查询取代旧查询，离开时取消搜索。从项目内搜索会先筛选本项目，也可以扩大范围。
- **管理会话**　长按会话可置顶、重命名、标记失败已读、归档、恢复或确认删除。变更由电脑确认后显示，同一会话的操作依次执行。只有未查看的失败才会显示失败标记。删除使用 `threads.setDeleted`，不会调用 `purge`。
- **管理项目**　长按项目可改名、置顶、隐藏或批量归档空闲会话。隐藏的项目可以在设置中恢复。
- **Git 历史**　通过项目菜单或文件页查看 HEAD、各分支与标签的提交记录、提交详情和单文件差异。文本预览可查看前 2,000 行各自最后一次修改的提交。Git 视图只读，快照变化时会重新分页。

### 额度和用量

用量页按智能体显示额度窗口，使用达到 70% 时标为橙色，达到 90% 时标为红色，同时显示重置时间、数据来源和读取时间。数据可以来自智能体、网关中的本地账户或电脑的外部数据源。离线时保留上次读数。点刷新会让电脑重新检测智能体。

在会话标题菜单中打开「用量」，还可查看上下文占用、累计和上一回合的词元数、输出速度及当前智能体的额度。

## 当前限制

- 手机端暂不支持单独设置字号。相机用于扫码，消息图片需要从相册选择。
- 为控制安装包大小，手机字体覆盖常用中文、假名、标点、符号和约 330 个常用表情。部分生僻字和表情可能缺字。桌面开发版使用相同的中文子集和完整的表情字体。
- 等待电脑批准的中继配对需要在电脑上撤销。已配对的手机只能查看和撤销自己的配对，无法修改电脑的远程访问设置。
- 支持单独提问，暂不支持桌面专用的侧边聊天。从分支或子会话返回时会回到列表。
- 添加或移除项目、创建工作树和提交代码需要在电脑上操作。手机可查看额度，但无法获取桌面专用的费用账本、历史花费和会话预算。
- 桌面开发版只使用默认发送方式，在手机上才能长按选择立即发送或排队。

## 架构与协议

Android 和 iOS 共用 Rust 代码。[`core`](core) 管理协议和会话状态，[`app`](app) 用 Makepad 绘制界面并调用平台功能。电脑端的 [Arco Core](https://github.com/PPBOND/arco) 管理智能体、文件、历史和审批。手机只调用[配对设备可用的接口](https://github.com/PPBOND/arco/blob/6ee872a5d510bbfa28164c77229ca8034b8f4389/docs/API.md)。

```mermaid
flowchart LR
    subgraph Phone["手机（Android / iOS）"]
        UI["Makepad 界面与聊天组件"]
        Session["core::session<br/>会话状态机"]
        Net["core::net<br/>网络线程"]
        Store["app::secrets<br/>Keystore / Keychain"]
        UI <--> Session
        Session <--> Net
        UI --> Store
    end
    subgraph Host["电脑"]
        Core["arco-core<br/>配对、RPC 和会话历史"]
        Agents["已安装的智能体"]
        Core <--> Agents
    end
    Net <-->|"Noise 加密 · WSS /v3/connect"| Relay["V3 中继"]
    Relay <--> Core
    Net <-->|"直连 · /api/auth/pair 和 /api/ws"| Core
```

### 配对和凭据

| 连接方式 | 配对和重连 |
| --- | --- |
| 中继 | [arco-relay-client](https://github.com/PPBOND/arco/tree/6ee872a5d510bbfa28164c77229ca8034b8f4389/crates/arco-relay-client) 处理邀请、Noise 握手和设备认证。控制、认证和 RPC 都使用二进制帧。详见[原生客户端中继设计](https://github.com/PPBOND/arco/blob/6ee872a5d510bbfa28164c77229ca8034b8f4389/docs/design/relay/native_clients.md) |
| 直连 | 调用 `POST /api/auth/pair` 配对，随后携带会话凭据连接 `/api/ws`，使用 JSON。每次连接都会检查 `app.hello` 返回的客户端类型和协议版本 |

中继邀请可以直接粘贴，也可以从链接的片段中提取。手机不会打开该链接或保存临时邀请。发送配对消息前，先生成新的设备密钥并连同路由写入安全存储。完全无法到达中继时，会移除尚未送达的等待记录。重连时校验已保存的电脑公钥，并用 `app.hello` 和 `app.ping` 的往返时间计算延迟。

直连配对码只发往界面显示的地址。地址、配对码和设备名均未变化时，重试会复用同一份会话提议。扫描不含配对码的新链接会清空旧码。每个来源地址保留一份配对。离开配对页面后才完成的配对会保存，但不会切换当前电脑。直连握手被拒且 `/api/auth/session` 返回 `401` 时，手机会删除失效凭据。

每台电脑的凭据分别保存。Android 用 Keystore 中的 AES-GCM 密钥加密，iOS 使用不跨设备同步的钥匙串条目（`AfterFirstUnlockThisDeviceOnly`），Windows 开发版使用 DPAPI。`hosts.json` 只保存电脑信息和中继电脑的公钥。已连接时移除电脑会先请求撤销配对。

### 历史、发送与恢复

- **历史一致性**　向前分页沿用打开会话时的 `snapshotSeq`。事件按 `seq` 顺序应用，流式文本在原消息上追加。未加载的旧消息发生变更时，等对应页面到达后处理。遇到序号缺口、`app.resync`、`history_changed` 或积压超过 2,048 条会话事件时，重新读取快照。
- **草稿**　输入最多每 250 毫秒合并写入一次。应用进入后台、断开连接或提交时立即保存。新会话启动成功后，只有用户仍在创建页面时才会自动打开。若撤回等操作改变了草稿，客户端会先展示更新后的内容。
- **发送回执**　每次发送生成独立的 `clientMessageId`，先保存编号、目标和内容。写入失败时保留文本并取消发送。回复丢失后用 `recoverOnly: true` 查询原请求，不自动重发。手动重新发送仍沿用原会话或项目、智能体和选项。
- **回合与队列**　`threads.send` 根据 `midTurnInput` 选择 `steer` 或 `queue`，仅首次提交携带模式。`threads.steerQueued`、`threads.cancelQueued` 和 `threads.editQueued` 分别对应立即送入、撤回和取回编辑。操作成功后等待最新队列到达，防止重复操作。
- **编辑恢复**　编辑历史和取回排队消息前，先将待取回内容写入草稿文件的 `returning` 字段，保存失败时取消操作。回复丢失或应用重启后，文字只恢复一次，放在原草稿之前，并提示核对会话。草稿或附图无法读取时不覆盖或清理原文件。无效 JSON 会和相关图片一同另存。
- **审批与停止**　中继握手不携带直连会话凭据。电脑通过 `threads.relayActions` 更新审批和停止操作的标识。回答绑定 `incarnation` 和 `actionId`，停止绑定 `turnId`，以免误操作新回合。只能回答当前会话中仍待处理的问题，重载时暂停提交。电脑没有列出的请求需在电脑处理。

### 会话操作与接口

| 操作 | 接口与约束 |
| --- | --- |
| 创建分支、编辑历史、回退文件 | `threads.fork`、`threads.rollback`、`threads.rewindFiles`。编辑携带 `lastSeenUserMessageId`，若确认期间出现新消息则拒绝。文件回退支持 `dryRun` 时先预览，完成前暂停发送 |
| 查找、单独提问、子会话 | `threads.find`、`threads.sideQuestion`、带 `parentId` 的 `threads.list`。跳转到旧消息前会加载所需历史页 |
| 引用与命令 | `agents.mentions`、`fs.find` 和智能体的 `commands`。文件引用随 `file` 块发送，相册图片以 `image` 块发送 |
| 失败已读 | 仅当前台聊天页实际显示失败时调用 `threads.acknowledgeFailure`，被其他页面或图片遮挡时不确认 |
| 模型和权限 | 按 `model`、`thought_level`、`mode` 分类。电脑推送的新值优先于较早请求的回复 |
| 项目和会话管理 | `projects.update`、`projects.archiveThreads`、`threads.update`、`search.threads`。归档列表使用带 `includeArchived` 的 `threads.list` |
| 文件、工作树、工作流 | `fs.list`、`workspace.worktrees`、`workflows.list`。电脑检查项目范围，工作流支持分页和查看步骤 |
| Git | `workspace.gitStatus`、`workspace.gitLog`、`workspace.gitBranches`、`workspace.gitCommit`、`workspace.gitCommitDiff`、`workspace.gitBlame`。其中 `gitCommit` 只读取提交 |
| 设备与用量 | `remote.status`、`agents.list`、`agents.refresh`。配对设备不能调用 `settings.update`、`remote.set` 或 `conversations.usage` |

## 源码导航

| 目录或文件 | 职责 |
| --- | --- |
| [core/src](core/src) | 两个平台共用的协议客户端和状态机 |
| `pairing.rs`、`relay.rs`、`hosts.rs` | 直连与中继配对、设备密钥、已配对电脑和凭据存储接口 |
| `net.rs`、`rpc.rs` | TLS、WebSocket、心跳、重连退避、帧编解码和类型化响应 |
| `session.rs`、`timeline.rs`、`drafts.rs` | 会话状态、事件顺序、流式更新、分页、草稿和回执 |
| `thread_ops.rs`、`options.rs`、`media.rs` | 会话操作、模型选项、图片提取和项目路径检查 |
| `workbench.rs`、`session_work.rs`、`i18n.rs` | 搜索、项目、工作流、设备信息和中英文翻译 |
| [app/src](app/src) | `app.rs` 管理导航、配对和生命周期，`workbench.rs` 处理页面请求，`style.rs` 定义颜色、字号和共享控件 |
| [app/src/screens](app/src/screens) | 电脑、配对、会话、项目、归档、用量、文件、Git 和设置等页面 |
| [app/src/kit](app/src/kit) | 聊天组件和输入框。`messages.rs` 处理消息列表和可见行，`motion.rs` 处理松手后的惯性滚动 |
| `app/src/render.rs`、`app/src/images.rs` | 消息分组、工具摘要、Markdown 转换、图片解码和缩略图 |
| `app/src/platform.rs`、`app/src/secrets.rs`、`app/src/scan.rs` | 相册、扫码、返回键、安全区域、生命周期和凭据存储 |
| [android](android) 和 [ios](ios) | Android 清单、打包补丁，以及 iOS 配置、图标和打包文件 |
| [fonts.py](fonts.py)、[notices.py](notices.py) | 裁剪手机字体，根据 Cargo 元数据生成第三方许可清单 |

### 上游版本和许可

| 组件 | 固定版本 |
| --- | --- |
| Arco 协议与中继客户端 | [`6ee872a`](https://github.com/PPBOND/arco/commit/6ee872a5d510bbfa28164c77229ca8034b8f4389)，由 [Cargo.toml](Cargo.toml) 统一指定 |
| Makepad 和 cargo-makepad | [`1aa1939`](https://github.com/wyeworks/makepad/commit/1aa19396cc42763865deecbe8b5de2b5ddabc67a)，与 Moly v0.2.4 的移动版本一致 |
| Moly Kit | [`moly-ai/moly-ai`](https://github.com/moly-ai/moly-ai) v0.2.4，提交 `33b09e82` |

聊天、消息列表、输入框和 Markdown 组件改编自 Moly Kit，直接维护在 `app/src/kit`，不引入其模型客户端、AITK、MCP 和实时通信模块。工作区使用本地的 [makepad-draw](third_party/makepad-draw) 和 [makepad-code-editor](third_party/makepad-code-editor)，分别调整字形栅格化和中日韩文字、表情的双格宽度。

Arco 自有代码采用 [MIT 许可证](LICENSE)，改编自 Moly Kit 的组件沿用 Apache-2.0。第三方声明见 [NOTICE](NOTICE) 和 [LICENSES](LICENSES)。

## 开发与验证

需要 Rust 1.100 或更高版本。以下命令默认从本仓库根目录运行。Windows 推荐 PowerShell 7。首次构建会从 GitHub 拉取固定版本的依赖。

### 运行测试

```sh
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
```

只检查一个模块时可以指定包名。最后一条命令只运行消息列表的惯性滚动测试。

```sh
cargo test --locked -p arco-mobile-core
cargo test --locked -p arco-mobile
cargo test --locked -p arco-mobile --lib kit::motion::tests
```

### 连接真实 Core 做集成测试

[集成测试](core/tests/real_core.rs) 使用真实的 HTTP 和 WebSocket 服务，智能体由测试程序模拟，不调用智能体命令行，也不消耗模型额度。常规测试默认跳过这一组。

先在与 `Cargo.toml` 所指定提交一致的 **Arco 仓库**中准备 CPUI SDK，并编译 `websocket` 测试程序。记下输出的可执行文件路径。

```sh
node apps/windows-cpui/prepare-sdk.mjs
cargo test --locked -p arco-core --test websocket --no-run
```

回到 **arco-app 仓库**。将下面的示例路径换成刚才的可执行文件路径。

**PowerShell 7**

```powershell
$env:ARCO_CORE_FIXTURE = "D:\path\to\websocket.exe"
cargo test --locked -p arco-mobile-core --test real_core -- --ignored --test-threads=1
```

**Linux / macOS**

```sh
ARCO_CORE_FIXTURE=/path/to/websocket cargo test --locked -p arco-mobile-core --test real_core -- --ignored --test-threads=1
```

测试覆盖局域网 HTTP 配对、HTTPS 证书校验、历史分页、流式回复、审批、模型切换、队列、打断和停止、回执恢复、搜索、项目管理、Git 历史、文件访问范围、项目图片往返、配对撤销和桌面专用接口的权限限制。

### 桌面调试

```sh
cargo run --locked -p arco-mobile
```

桌面程序仅用于开发。可通过 `ARCO_MOBILE_HOME` 指定独立数据目录，Windows 默认使用 `%APPDATA%\ArcoMobileDev`。可设置 `ARCO_MOBILE_LANG=en` 检查英文界面。

要直接连接本地测试 Core，先用 `websocket` 测试程序启动临时服务，再在另一个终端运行 [dev_seed](app/examples/dev_seed.rs)。请使用独立的空目录，不要指向日常使用的 Arco 数据目录，也不要分享临时令牌。

```sh
# 终端一
/path/to/websocket --workspace-review-fixture /path/to/empty-core-dir

# 终端二，使用测试服务输出的地址和临时令牌
cargo run --locked -p arco-mobile --example dev_seed -- 'http://127.0.0.1:<port>/#token=<token>' /path/to/mobile-dev
ARCO_MOBILE_HOME=/path/to/mobile-dev cargo run --locked -p arco-mobile
```

### 手机打包

- [Android 构建和验证](android/README.md) 涵盖隔离构建、权限、资源、许可清单、测试签名、API 30 依赖和模拟器检查。
- [iOS 构建和验证](ios/README.md) 涵盖 Xcode、模拟器、应用资源、许可清单和待验证的运行场景。

两个平台共用 `core` 和界面组件。平台差异集中在 `platform.rs`、`secrets.rs` 及各自的打包目录。桌面测试只能验证共享逻辑，键盘、手势、相机和安全存储还需在对应平台验证。
