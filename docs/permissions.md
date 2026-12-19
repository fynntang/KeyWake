# 插件授权

新建插件默认不申请权限。为一个功能申请权限时，先在插件的 `plugin.json` 顶层加入声明，再在调用功能前检查轻唤返回的决定。允许标注的用户仍可拒绝同一插件的其他功能。

## 运行无敏感数据的示例

在仓库根目录运行 `cargo build -p hello --example permission`。先到设置 → 插件市场 → 开发者模式确认启用。在测试版轻唤旁新建空目录 `dev-plugins/local/tutorial/permission/`。若目录已有内容，换一个仓库名，避免覆盖已有插件。复制以下文件。

| 源文件 | 放入新目录后的名称 |
| --- | --- |
| `target/debug/examples/permission.exe` | `permission.exe` |
| `examples/hello/permission.json` | `plugin.json` |
| `examples/hello/permission-locales/zh.json` | `locales/zh.json` |
| `examples/hello/permission-locales/en.json` | `locales/en.json` |

在非 Windows 平台去掉程序的 `.exe` 后缀。若配置了自定义 Cargo 输出目录，从对应的 `debug/examples/` 取程序。按 F5 扫描，搜索「权限示例」并打开。此时点击计数已可用。点击「申请标注权限」后选择允许，计数旁会出现「本地标注」。在轻唤设置中找到该插件并撤销，标注随即消失，点击计数仍保留。拒绝后可在同一处更改决定。直接双击示例程序无法取得宿主授权。

示例源码在 [permission.rs](../examples/hello/examples/permission.rs)。普通 Hello 和 `KeyWake.exe plugin new` 生成的工程均不包含此声明。集成测试专用的 `permission_probe` 无需安装。

## 在清单中声明

```json
{
  "permissions": [
    {
      "id": "demo.annotate",
      "scope": "local",
      "trigger": "use",
      "purpose": {
        "zh": "在本地计数器旁显示示例标注，不读取任何个人内容。",
        "en": "Show a note beside the local counter. No personal content is read."
      }
    }
  ]
}
```

- `id` 表示具体能力，`scope` 表示适用范围。两者各用 1 至 64 个 ASCII 字符，以小写字母开头，可含小写字母、数字、点、下划线和连字符，不能含连续点或以点结尾。每个插件最多 16 项，相同组合只能声明一次。
- `trigger` 取 `start` 时，轻唤在插件实际启动时检查权限。声明本身不会让插件自启。`use` 适合可选功能，在用户主动使用该功能时调用 `request`，避免在渲染、定时器或后台轮询中申请。
- `purpose` 应说明读取什么、如何使用和保存、是否会对外发送。至少提供中文或英文，建议两者都写，每种语言最多 240 字符，不含换行等控制字符。
- 轻唤按发布者、仓库、插件 ID、能力和范围保存决定。升级扩大访问范围时必须使用新的能力或范围标识，不能只改用途文案并沿用旧授权。插件不自行写授权记录。

## 在 SDK 中查询与监听

```rust
use keywake_sdk::permissions::{self, PermissionState};

fn can_annotate() -> bool {
    permissions::state("demo.annotate", "local") == PermissionState::Allowed
}

fn on_user_click() {
    if !can_annotate() {
        permissions::request("demo.annotate", "local");
    }
}
```

`state` 读取当前会话缓存，首次查询会异步向轻唤核对，不弹窗。`request` 只发起申请，不等待决定。仅 `Allowed` 可以执行受保护操作。`Unknown` 表示暂未取得决定，`Denied` 表示拒绝，`Unavailable` 表示未声明、连接不可用或核对失败。这三种状态都应停用对应功能。不要将暂停开关、旧插件配置或对另一项功能的授权当作允许。

在插件创建后启动异步监听任务，任务生命周期应覆盖窗口分离和后台运行。

```rust
use keywake_sdk::permissions::{self, PermissionState};

async fn watch(mut set_active: impl FnMut(bool)) {
    let changes = permissions::subscribe("demo.annotate", "local");
    while let Some(state) = changes.recv().await {
        set_active(state == PermissionState::Allowed);
    }
    set_active(false);
}
```

首次接收返回当前快照，后续更新可能合并为最新状态。撤销、断开或任务结束时立即停掉受保护操作，实际访问前再核对 `state`。销毁订阅即可停止监听。不要在主线程同步等待结果。

## 授权存储与查看保护

宿主以发布者、仓库、插件标识、权限 id 和 scope 区分决定。每项都需单独同意。授权记录在受管插件目录，使用数据根中单独的本机密钥做消息认证，随卸载清理，非加密或系统级访问控制。迁移数据根时不要只复制授权记录。扩展功能或资源范围时必须声明新 id 或 scope。宿主不会用请求消息中的插件名或用途决定身份，拒绝后由用户在设置中修改。后台申请暂存到下次前台查看，未处理不会放行。

剪贴板自带权限 `clipboard.history / local.encrypted` 是特定官方能力。第三方清单无法借它获得后台采集许可。官方插件的快照、查看和记录使用不同控制。暂停保留授权，撤销后仅在下一次主动打开时重新询问。Windows Hello 由系统验证，不保存 PIN。历史文件由当前账户 DPAPI 保护，后台进程仍可解密。SDK 的 `open_plugin_settings()` 可让独立插件直达本插件详情，`take_hidden()` 让插件在后台暂存时清掉敏感视图。

## 通信与边界

沿用版本 1 的逐行 JSON。插件只发送能力、范围和是否申请，宿主根据实际进程会话确定身份。以下两行分别是查询示例和宿主回复示例，申请时将 `request` 改为 `true`。

```jsonl
{"version":1,"message":{"permission":{"permission":"demo.annotate","scope":"local","request":false}}}
{"version":1,"message":{"permission":{"permission":"demo.annotate","scope":"local","state":"unknown"}}}
```

未使用授权能力的旧插件可以继续使用原协议。使用新消息的插件需搭配支持授权的轻唤版本，老宿主可能无法识别新消息。授权不授予操作系统权限，也不会赋予普通插件官方自启资格。原生进程仍以当前用户身份运行，SDK 无法阻止不遵守约定的程序直接调用系统接口。请仅安装可信的原生插件。
