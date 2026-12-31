# RustDB Workbench（Rust 数据库工作台）

RustDB Workbench 是基于 **Rust + CPUI + Java JDBC** 的轻量级跨平台数据库工作台：连接管理、对象树、SQL 编辑器、数据网格、表结构与 DDL、查询历史、导入导出与写入保护。

## 架构与平台适配

| 层 | 实现 | 说明 |
| --- | --- | --- |
| UI | Rust + [CPUI 0.4.3](https://cpui.io/zh-cn) | 纯 CPU 软件渲染，无需 GPU / WebView / 浏览器内核；Windows 10+、Linux glibc 2.28+ |
| 数据库访问 | 独立 Java 进程（JDBC） | 通过 stdin/stdout 换行 JSON（NDJSON）与 Rust 通信，进程内用 `URLClassLoader` 动态加载用户配置的 JDBC 驱动 |
| 打包 | `rustdb-workbench(.exe)` + `jdbc-bridge.jar` | 不嵌入 JVM，不链接 `libjvm.so`，避免 JNI 与 glibc 版本冲突 |

该设计可同时覆盖：

- Windows 10/11 x64（release 不弹控制台）
- Linux x86_64（glibc 2.31 及以上）
- 信创电脑：银河麒麟 V10 SP1 ARM64（glibc 2.31）、统信 UOS 等
- 任意提供 Java 8+ 运行时与对应 JDBC 驱动的数据库（MySQL、PostgreSQL、Oracle、SQL Server、达梦、人大金仓、openGauss、GaussDB、神通、GBase 8s/8a/8c、TiDB、Apache Doris、ClickHouse、OceanBase、H2、SQLite 等）

## 功能

- **连接管理**：内置常见数据库与信创数据库 JDBC URL 模板；支持无限层级分组（新建/重命名/删除子分组）、颜色标记、备注、置顶、只读连接、生产环境标记、连接测试、TLS 开关（按方言自动附加 SSL JDBC 属性）、SOCKS5 / HTTP 代理与断线自动重连。对象树支持多选连接批量连接/断开与批量移动到分组。支持按某个 / 部分 / 全部连接**导出配置**与**导入配置**：可留空口令导出明文 JSON，也可填写口令用 Argon2id + AES-256-GCM 加密导出（导入时提示解密口令，口令错误可重试）；导入时 ID 相同覆盖、不同新增。此外还可通过「导入外部配置…」解析 **DBeaver `data-sources.json`、Navicat `*.ncx`/XML、`.env` 与 `docker-compose.yml`**，统一进入确认对话框审阅后再合并（无法解密的密码留空由用户补全）。
- **对象浏览器**：连接 → Catalog/Database → Schema → 表/视图/存储过程/函数/触发器，按需懒加载，支持关键字搜索与右键菜单。表与视图在树中是叶子节点，不展开列/索引；字段、索引、外键与 DDL 统一在「结构」标签页查看（右键「查看结构 / DDL」或数据页「结构」按钮打开）。存储过程 / 函数 / 触发器双击或右键「查看源码」可打开只读源码页，并支持「在 SQL 编辑器中编辑」与「另存 .sql」；源码 retrieval 按方言分别使用 `SHOW CREATE`（MySQL/MariaDB）、`pg_get_functiondef` / `pg_get_triggerdef`（PostgreSQL）、`ALL_SOURCE`（Oracle）、`OBJECT_DEFINITION`（SQL Server）与 `INFORMATION_SCHEMA`（H2 等）。库 / Schema 右键还可打开「浏览对象」与「ER 图」。
- **ER 图**：库 / Schema 右键「查看 ER 图…」或对象浏览器工具栏「ER 图」，基于 JDBC 元数据提取表、列、主键与外键关系，自动过滤系统 schema 并按限定名去重；CPUI canvas 绘制表卡片、PK 标记与外键连线，支持拖动表头、筛选、缩放、重新布局，以及从选中表直接打开数据与结构。
- **SQL 导出**：右键库 / Schema 或单张表选择「导出 SQL…」，可勾选要导出的表以及「表结构」「数据」。表结构统一输出 `CREATE TABLE IF NOT EXISTS`（Oracle / SQL Server / DB2 等不支持该语法的方言保留原生 `CREATE`），数据逐表生成 `INSERT`；VIEW 也可导出结构或数据。
- **SQL 编辑器**：卡片化布局（工具栏、SQL 编辑区、结果区分区展示，工具栏显示连接状态徽标，编辑区与结果区标题栏显示行数/耗时/状态）。在全局工具栏或编辑器内选中连接后**会自动建立连接**，无需先去对象树手动连接；database / schema 下拉框始终可见（未连接时显示「（连接后可选）」），连接后自动列出 Catalog 或 Schema，并提供刷新按钮重新拉取列表，切换后状态栏同步显示当前数据库，执行 SQL 与执行计划时会切换到该数据库；执行全部 / 运行选中语句、执行计划、SQL 关键字格式化、多结果集标签、结果排序与 CSV 导出、查询历史；执行中可点「停止」通过 `Statement.cancel()` 中断语句。编辑器带 SQL 语法高亮，以及基于关键字、函数、对象树表名（含 `schema.table` 限定名）、列信息（`别名.` 或 `schema.table.` 触发）与 SQL 片段的补全：输入两个字符或按 `Ctrl+Space` 自动弹出，`↑/↓` 选择、`Tab`/`Enter` 接受、`Esc` 关闭；数据页的 WHERE 输入框与「新建表」的 CREATE TABLE 语句同样有高亮。查询历史单独保存在 `history.json`，最多保留 200 条，不再写入 `config.json`。
  - **执行计划可视化**：点击「执行计划」后默认以图形树展示，解析 PostgreSQL 箭头树、MySQL 表格与 Oracle `PLAN_TABLE` 输出为节点树，显示 cost / rows / 过滤条件，支持节点筛选、缩放与「文本计划」切换查看原始结果。
  - **SQL 片段**：工具栏「片段」打开片段面板，内置常用模板并支持新建 / 编辑 / 删除；模板支持 `${1:列名}` 占位符，插入后光标定位到首个占位符，持久化为 `snippets.json`。片段也可通过补全面板按前缀或标题触发。
  - **静态检查**：工具栏「静态检查」列出未闭合引号 / 注释 / 括号、缺失 `WHERE` 的 `UPDATE`/`DELETE`、`SELECT *`、`WHERE 1 = 1`、`==` 及常见关键字拼写错误，按错误 / 警告分级。
  - **历史与结果对比**：查询历史页支持关键字搜索、按连接与时间筛选、单条复制/回到编辑器；编辑器可「固定本次结果」并打开「结果对比」标签页，逐行/逐列比较两次查询结果的差异。
  - **会话恢复与 SQL 文件库**：重启后自动恢复上次打开的标签页与连接选择；左侧「SQL 文件库」可浏览本地 `.sql` 脚本目录并直接打开到编辑器（目录在「设置 → 通用偏好」中配置）。
  - **主题色板**：除跟随系统 / 浅色 / 深色外，内置 8 套主题色板，可在菜单「视图」或「设置 → 通用偏好」即时切换。
  - **多语种界面**：内置简体中文（`zh-CN`，源语言）与英文（`en-US`），支持「跟随系统」或手动指定；在菜单「视图 → 语言」或「设置 → 通用偏好 → 界面语言」即时切换，同时切换 CPUI 框架文案与应用文案并持久化到 `config.json`。Fluent 目录由 `locales/zh-CN.ftl` 与 `locales/en-US.ftl` 管理，单元测试校验两语种 key 与变量一致；连接预设标识、颜色标记键、分组/片段用户自定义名称等持久化数据不随界面语言变化，旧配置完全兼容。
- **数据网格**：WHERE / ORDER BY / LIMIT 过滤、分页、排序、行选中、导出 CSV（带 UTF-8 BOM）。单元格编辑支持单击/双击进入，Enter / Shift+Enter 上下移动，Tab / Shift+Tab 左右移动，Esc 取消；右键菜单或工具栏可「查看完整内容」「恢复本格原值」「设为 NULL」「设为空字符串」；支持新增行、克隆行、TSV 批量粘贴、按 WHERE 批量更新与删除行。「列视图」提供列搜索、显隐、顺序调整、冻结置前、自动列宽、转置预览与隐藏全 NULL 列，布局按 `连接/表` 持久化；「本地筛选」提供全文搜索与逐列条件过滤、自动刷新；多选行显示计数/求和摘要，并支持 CSV / TSV / JSON / Markdown / INSERT / UPDATE 六种格式复制与导出；外键单元格可右键跳转到目标表并按值过滤。「查看完整内容」按主键从数据库重新读取该单元格全文（CLOB 不受 4096 字符预览限制、BLOB 不受 64 字节预览限制），可切换十六进制 / UTF-8 文本预览、JSON 格式化、PNG/JPEG/WebP 图像预览并另存为文件，同时展示字段类型与注释。保存时统一生成可审查的 `UPDATE` / `INSERT` / `DELETE`，不直接写库；刷新、翻页、修改筛选前若有未保存的修改会先确认，避免草稿错位到别的行。
- **表结构与对象编辑**：字段、索引、外键与 DDL 视图；结构页支持新建/删除索引与外键、列与表注释、MySQL 字符集及列级设计器。库 / Schema、视图、存储过程 / 函数 / 触发器的新建、编辑、编译、启停与删除入口均生成可审查 SQL 或送入 SQL 编辑器执行，不直接隐式改库。
- **显式事务控制**：工具栏可切换「自动提交 / 手动事务」，并提供「提交」「回滚」，状态栏显示当前连接事务状态；关闭自动提交后，SQL 编辑器、数据网格保存、CSV/Excel 导入与结构变更都处于同一事务中，直到提交或回滚（切回自动提交会隐式提交未提交事务）。
- **CSV / Excel 导入**：从对象树表右键「导入 CSV / Excel…」或菜单「工具 → 导入 CSV / Excel 数据…」打开向导。支持 `.csv/.tsv/.txt` 与 `.xlsx/.xls/.xlsb/.ods`，自动识别 UTF-8（含 BOM）/GB18030 编码、逗号/分号/制表符分隔与工作表；可预览、配置首行表头、空值处理、列映射、批次大小与遇错策略；按批流式提交到 JDBC，逐行定位错误，只读连接禁止导入。
- **大表流式导出与备份恢复**：「导出 SQL…」支持 SQL 备份脚本（多值批 `INSERT`、可选 Gzip 压缩）与 CSV 数据（UTF-8 BOM、每表一个文件、可选 Gzip）；均从 JDBC 结果集流式写出，不受分页大小限制；多值 `INSERT` 同时按行数与约 1 MB 语句长度切批，避免宽表生成超长语句。菜单「工具 → 执行 SQL 文件 / 恢复备份…」可从磁盘流式逐条执行 `.sql` / `.sql.gz` 脚本，遇错即停，只读连接禁止执行写入脚本。
- **SSH 隧道**：连接对话框「SSH 隧道」标签填写 SSH 主机即启用本地端口转发（纯 Rust 实现，密码或私钥认证，私钥失败会自动回退密码），连接时自动将 JDBC URL 改写为 `127.0.0.1:<本地端口>`，断开连接时关闭隧道；建连在后台线程进行，不阻塞界面。首次连接会**先中止握手并弹框要求确认主机密钥的 SHA256 指纹**（确认前不发送任何凭据），后续指纹变化将直接拒绝连接。带口令（passphrase）的私钥、跳板机链（jump host）与 ssh-agent 暂不支持，请使用无口令私钥或密码认证；SOCKS5 / HTTP 代理可在「设置 → 通用偏好」配置。
- **安全**：数据库密码与 SSH 密码默认以明文保存在本地 `config.json`（文件权限 600）；开启「设置 → 通用偏好 → 用本机密钥加密保存密码」后，磁盘上仅保存 `ENC1:` AES-256-GCM 密文（本机随机密钥文件 `.secret.key` 权限 600），也可直接关闭「记住密码」。配置导入导出支持可选口令加密；断线自动重连仅重放幂等读取请求，显式事务与写入类语句绝不自动重试。只读连接逐条校验脚本中的每条语句（含 `WITH ... DELETE`、`SELECT ... INTO`、`SELECT ... FOR UPDATE`、`EXPLAIN (ANALYZE ...)`、`SELECT 1; DROP ...` 等绕法），Rust 与 Java 共用同一套只读判定规范并由跨语言一致性测试守护；生产连接的写入/危险 SQL 二次确认。配置解析失败时会先把原文件备份为 `config.broken-<时间戳>.json` 再以空配置启动，不会静默覆盖。
- **可自定义快捷键**：常用功能都有默认快捷键，菜单栏与按钮提示会显示当前绑定；「设置 → 快捷键」可录制自定义组合键、禁用单项或恢复默认，修改立即生效并写入 `config.json`（详见下方「快捷键」章节）。
- **方言与信创适配**：Rust `src/dialect.rs` 与 Java `Session.dialectFor` 使用同一套方言归类（MySQL / PostgreSQL / Oracle / Dameng / SQL Server / DB2 / Informix 等），统一处理分页语法（LIMIT/OFFSET、OFFSET/FETCH、SQL Server `ORDER BY (SELECT NULL)`、GBase 8s `FIRST ... SKIP ...`）、`CREATE ... IF NOT EXISTS`、表结构改列语法（MySQL `MODIFY COLUMN` 与其他方言 `ALTER COLUMN`）、数据库/Schema 切换、系统 schema 过滤、表统计查询、例程/触发器源码、布尔字面量、BLOB 十六进制字面量与流式 `fetchSize`。连接建立前也会依据所选预设推导方言，因此 OceanBase / TiDB / Apache Doris / GBase 8a 等 MySQL 兼容库不会错用标准 SQL 的 `ALTER COLUMN`，达梦则走 Oracle 兼容路径。

## 设置（Java 路径与 JDBC 驱动管理）

点击工具栏「设置」或菜单「工具 → 设置 / JDBC 驱动」：

1. **Java 路径**：填写 `java` 可执行文件完整路径（如 `C:\Program Files\Java\jdk-8\bin\java.exe` 或 `/usr/lib/jvm/java-11-openjdk-aarch64/bin/java`），也可填写 JDK 主目录；留空则按 `JAVA_HOME` → `PATH` → 常见安装目录自动检测。点击「测试」可立即验证。
2. **JDBC 驱动管理**：先选择「数据库类型」（如 `openGauss`、`MySQL 8+`、`达梦 Dameng`），再为该类型添加对应的 `.jar` 文件或目录（可添加多个；目录会递归扫描，并读取 `META-INF/services/java.sql.Driver` 及内置驱动类清单识别驱动类）。每种数据库类型使用独立的类加载器，避免不同版本驱动冲突。
   **驱动类可自定义**：默认使用内置驱动类（输入框占位提示），留空即用默认值；如果厂商 JAR 里没有 `META-INF/services/java.sql.Driver` 或类名与内置不一致（常见于信创数据库），直接填写 JAR 中的完整类名（如 `com.vendor.OpenGaussDriver`）即可。该驱动类会被显式加载，并在连接该类型时作为默认驱动类使用；连接配置里单独填写的驱动类优先。
3. 点击「保存并重启 JDBC 桥接」后**立即生效**（无需重启工具）：程序会就地重启 Java 桥接进程并重新扫描 JAR，页面会列出每个类型下已加载的驱动类、JDBC 版本与来源 JAR。
4. 新建连接时选择数据库类型，会自动使用对应类型关联的 JAR；若该类型未配置 JAR，连接对话框会提示，测试连接会被拦截并引导前往驱动管理。

## 快捷键

`mod` 在 Windows / Linux 上为 `Ctrl`，在 macOS 上为 `⌘`。菜单项右侧与工具栏按钮提示会显示当前绑定，对话框打开时全局快捷键自动暂停。

| 功能 | 默认快捷键 | 功能 | 默认快捷键 |
| --- | --- | --- | --- |
| 新建连接 | `mod+Shift+N` | 新建 SQL 查询 | `mod+N` |
| 打开 SQL 文件 | `mod+O` | 保存当前 SQL 为 | `mod+S` |
| 执行 SQL | `mod+Enter` | 执行计划 | `mod+Shift+E` |
| 格式化 SQL | `mod+Shift+F` | SQL 代码补全 | `mod+Space` |
| SQL 静态检查 | `mod+Shift+L` | 停止执行 | `mod+.` |
| 切换自动提交 / 手动事务 | `mod+Shift+T` | 提交事务 | `mod+Shift+Enter` |
| 回滚事务 | `mod+Shift+R` | 刷新对象树 | `F5` |
| 查询历史 | `mod+H` | 设置 / JDBC 驱动 | `mod+Shift+,` |
| 导入 CSV / Excel 数据 | `mod+Shift+I` | 执行 SQL 文件 / 恢复备份 | `mod+Shift+O` |

在「设置 → 快捷键」中点击对应行的「修改…」，然后按下新的组合键（需包含 `Ctrl` / `Alt` / `Shift`，或 `F1`–`F12`；`Esc` 取消录制）。若新组合键已被其他功能占用，原功能的绑定会自动解除并提示。还可以点击「禁用」清空单项快捷键，或「恢复默认」/「全部恢复默认」还原；自定义结果保存在 `config.json` 的 `settings.keybindings`，未修改的功能继续使用内置默认值。

配置保存在：

- Windows：`%APPDATA%\RustDBWorkbench\config.json`（查询历史在 `history.json`，SQL 片段在 `snippets.json`，本机加密密钥在 `.secret.key`）
- Linux / 银河麒麟：`~/.config/RustDBWorkbench/config.json`（查询历史在 `history.json`，SQL 片段在 `snippets.json`，本机加密密钥在 `.secret.key`，权限 600）

> 本机密钥加密只防止配置文件被直接读出密码；它无法防范已登录本机的进程。涉密环境仍需配合操作系统凭据库与数据库账号最小权限。

首次启动会自动迁移旧版 `JdbcWorkbench\config.json`，已保存的连接与密码不会丢失；旧版 `config.json` 中的查询历史会一次性迁移到 `history.json`，之后不再写回配置文件。

## 构建

需要 Rust 1.89+（edition 2024）与 JDK 8+（用于编译 `jdbc-bridge.jar`）。发布打包脚本在找不到 `javac` 或 jar 未生成时会直接报错退出；仅本地调试可用 `scripts/dev.sh`（运行时只需要 JRE 11+ 的源码模式）。

### 调试运行（不执行 release 构建与打包）

直接启动界面，跳过 `jdbc-bridge.jar` 编译与 `dist/` 打包（Java 桥接在无 jar 时自动使用源码模式，需 Java 11+）：

```bash
./scripts/dev.sh          # 已有最新 debug 二进制时直接启动；源码变更则仅做增量 debug 编译
./scripts/dev.sh --build  # 强制增量编译后启动
./scripts/dev.sh --no-build # 只启动已有二进制，不编译
```

默认设置 `RUSTDBWORKBENCH_DEBUG=1`，将 Java 桥接 stderr 输出到终端；加 `--quiet` 可关闭（旧变量 `JDBCWORKBENCH_DEBUG` 仍兼容）。
Windows 对应脚本为 `scripts\dev.bat`（支持 `--build`、`--quiet`）。

### Windows x64 安装程序（.exe）

```bat
choco install nsis -y
scripts\build.bat
```

产物：`dist\RustDBWorkbench-<版本>-windows-x64-setup.exe`。这是完整的 NSIS 安装向导，默认安装到 `Program Files\RustDB Workbench`，创建开始菜单快捷方式，并注册「应用和功能」中的卸载项；不再用 zip 作为发布安装包。

### Linux x86_64 / ARM64 原生构建

```bash
chmod +x scripts/*.sh
./scripts/build.sh
```

在目标机器（如银河麒麟 V10 SP1 ARM）上原生构建即可获得兼容 glibc 2.31 的安装包。检测到 `dpkg-deb` 时生成 `.deb`，检测到 `rpmbuild` 时生成 `.rpm`；平台目录仍保留在 `dist/RustDBWorkbench-linux-*`，便于排查打包内容。

### 自动发布 GitHub Release

推送 `v*` 标签时，GitHub Actions 会自动构建并创建 / 更新对应的 Release，无需手动上传：

```bash
git tag v0.1.0          # 建议与 Cargo.toml 的 version 一致
git push origin v0.1.0
```

Release 只包含以下五个安装包，不再附加 zip 或 tar.gz：

- `RustDBWorkbench-<版本>-windows-x64-setup.exe`
- `rustdb-workbench_<版本>_amd64.deb`、`rustdb-workbench_<版本>_arm64.deb`
- `rustdb-workbench-<版本>-1.x86_64.rpm`、`rustdb-workbench-<版本>-1.aarch64.rpm`

标签名带 `-`（如 `v1.2.4-beta.1`）会自动标记为预发布。普通 `main` 分支推送仍只上传 Actions Artifacts，不会创建 Release。

### 打包 Debian / RPM 安装包

```bash
# 原生构建并自动打包；RPM 工具在 Debian / Ubuntu 上可通过 sudo apt install rpm 安装
./scripts/build.sh
# 交叉构建 x86_64 + ARM64（glibc 2.31），每种架构各生成一个 deb 和一个 rpm
./scripts/package-cross.sh
# 也可以对已有平台目录单独打包
./scripts/package-deb.sh dist/RustDBWorkbench-linux-arm64-glibc2.31
./scripts/package-rpm.sh dist/RustDBWorkbench-linux-arm64-glibc2.31
```

安装 / 卸载：

```bash
# Debian / Ubuntu / 统信 UOS / deb 版麒麟
sudo apt install ./dist/rustdb-workbench_1.2.4_amd64.deb
sudo apt remove rustdb-workbench

# Fedora / RHEL / openEuler / rpm 版麒麟
sudo dnf install ./dist/rustdb-workbench-1.2.4-1.x86_64.rpm   # 旧系统用 yum 亦可
sudo dnf remove rustdb-workbench
```

两种 Linux 包的安装布局一致：主程序与 `jdbc-bridge.jar` 位于 `/usr/lib/rustdb-workbench/`，`/usr/bin/rustdb-workbench` 为启动器，另含桌面菜单项与图标。deb 通过 `Depends` 安装 Java 运行时；RPM 依赖 `/usr/bin/java`，常见 OpenJDK 包均可满足。

> 注意：在 glibc 较新（如 Ubuntu 22.04/24.04，glibc 2.35/2.39）的宿主机上直接 `cargo build --release` 得到的二进制会依赖高版本 glibc 符号，无法在银河麒麟 V10 SP1（glibc 2.31）上运行。面向信创分发必须使用下面的 `package-cross.sh` 或直接在麒麟机上构建。

### 从 x86_64 交叉构建 glibc 2.31 的 x86_64 + ARM64 包

```bash
cargo install cargo-zigbuild
rustup target add x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu
./scripts/package-cross.sh
```

产物为两个 `.deb`、两个 `.rpm`，以及对应的 `dist/RustDBWorkbench-linux-*-glibc2.31/` 平台目录；ARM64 包适用于银河麒麟 V10 SP1 ARM（glibc 2.31）。

若机器只有 JRE 没有 JDK，`jdbc-bridge.jar` 未生成时程序会回退到 Java 11+ 单文件源码启动模式（`java JdbcBridge.java`），运行时无需 `javac`；但发布打包仍要求先生成 jar。

## 测试

```bash
# 单元测试
cargo test

# JDBC 桥接纯逻辑自检（分页方言、方言归类、只读守卫、语句拆分、CSV 转义），只需要 JRE 11+
bash scripts/test-java.sh

# 含真实 JDBC 驱动的 Rust ↔ Java ↔ JDBC 端到端测试（覆盖事务、导入、gzip 备份与恢复、ER 图、执行计划、例程/触发器源码、大字段读取、database/schema 切换，以及 Rust/Java 只读判定与方言归类一致性）
# 将 h2-*.jar 放入 resources/test-drivers/ 或设置环境变量：
RUSTDBWORKBENCH_TEST_DRIVER=/path/to/driver-dir cargo test
# CI 会先下载 H2 驱动并设置 RUSTDBWORKBENCH_REQUIRE_TEST_DRIVER=1，
# 让「找不到驱动」变成失败而不是静默跳过
```

运行日志与崩溃记录位于 `~/.local/state/RustDBWorkbench/`（`run.log` 记录启动、桥接请求与错误，`crash.log` 记录 panic 位置与堆栈），菜单「帮助 → 打开日志目录」可一键打开；`rustdb-workbench --version` / `--help` 可在无界面环境查看版本与日志位置。Java 桥接渲染异常时，可设置 `RUSTDBWORKBENCH_DEBUG=1` 将 Java stderr 输出到终端。

## 已知边界

- 自动提交模式下多语句按分号顺序逐条执行，不开启事务、不回滚：第 3 条失败时前 2 条已生效；需要原子性请先切换到「手动事务」并在确认后提交/回滚。数据网格一次保存生成的 `UPDATE` / `INSERT` / `DELETE` 以及「执行 SQL 文件 / 恢复备份」同样遵循当前会话的事务模式。
- 多语句拆分按引号、注释、PostgreSQL `$tag$ … $tag$` 函数体与 MySQL `DELIMITER` 指令处理；其余客户端指令（如 psql 的 `\g`）与 `BEGIN ... END` 之外的完整语法不解析，复杂脚本请单条执行。
- 数据网格分页按方言生成：MySQL/PostgreSQL/SQLite/H2 等用 `LIMIT/OFFSET`，Oracle 12c+/达梦 DM8/SQL Server 2012+/DB2 用 `OFFSET ... FETCH`，GBase 8s/Informix 用 `FIRST ... SKIP ...`，Oracle 11g 用 `ROWNUM` 包装（带偏移时会多出一列 `RN_LIMIT`）。信创驱动报告的 `DatabaseProductName` 若与标准名称不一致会被归为通用方言，必要时可在连接高级属性中调整。
- 执行计划：MySQL/PostgreSQL/Oracle 支持一键查看及图形树展示（Oracle 需 `PLAN_TABLE` 查询权限），SQL Server 请使用 `SET SHOWPLAN_ALL ON` 批处理；图形解析基于常见输出格式，特殊方言或非标准缩进可能退回文本计划。
- `DDL` 优先尝试 `SHOW CREATE TABLE`，不支持时依据 JDBC 元数据生成简易 `CREATE TABLE`；存储过程 / 函数 / 触发器源码依赖目标数据库元数据是否保存文本（如 H2 的 Java ALIAS 只能展示实现信息）。
- 完整单元格读取按主键定位行；无主键表会退化为用该行短字段拼装定位条件，若存在重复行可能定位到多行中的第一条。静态检查为本地轻量规则，不替代数据库语法解析。
- 结果集受「每页行数」限制，超大表请使用 WHERE 条件分批查询。
- 取消语句依赖驱动的 `Statement.cancel()` 实现；元数据类请求（对象树、字段列表）无法中断。
- 数据导入：Excel / ODS 由 `calamine` 整本载入（行数据按批转换，不再额外复制一份），CSV 为流式读取，超大工作簿请先拆分；CSV 按 UTF-8/GB18030 自动识别（以预览为准，不提供手动覆盖），空字段默认按 `NULL` 写入；解析或读取出错会中止并给出第几行，但未闭合的引号会被解析器当成跨行字段，导入前请先核对预览。
- 数据导出：CSV 为完整内容（BLOB 转 `0x…`、CLOB 全文、NULL 与空串都输出为空），SQL 格式导出为可回放的 `INSERT` 语句；两者都不带行数上限，导出超大表请配合 WHERE 逐步进行。CSV 中以 `=`、`+`、`@` 或非数字的 `-` 开头的单元格会加单引号前缀，避免在 Excel / LibreOffice 中被当作公式执行（代价是这些单元格在表格里显示为文本）。
- SQL 补全的列补全依赖表元数据：打开过数据页/结构页的表直接可用；未打开的表在输入 `别名.` 后会在后台请求一次 `columns`，返回后再次触发补全即可看到列名。
- SQL 编辑器的 database / schema 切换依赖 JDBC `setCatalog` / `setSchema` 或方言语句（`USE`、`SET search_path`、`ALTER SESSION SET CURRENT_SCHEMA`）；若驱动不支持目标切换，会提示错误并回滚下拉框选择。
