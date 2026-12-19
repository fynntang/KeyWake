# 给插件的一项功能申请权限

[文档导航](README.md) · [第一个插件](first-plugin.md) · [SDK 参考](sdk.md)

新插件默认不申请权限。以下示例给计数器增加一个可选的“本地标注”。即使用户拒绝，计数器仍可正常使用。整个示例不读取私人数据。

## 先试一次允许、撤销和拒绝

这里需要 [KeyWake 源码](https://github.com/fynntang/KeyWake)和[开发工具](first-plugin.md)。打开仓库根目录，在 Windows PowerShell 或 macOS 终端运行同一条命令。

```sh
cargo build --locked -p hello --example permission --target-dir target
```

新建空文件夹 `target/run/permission`。按下表复制并改名，目标路径均相对于这个文件夹。

| 从仓库复制 | 放到 |
| --- | --- |
| Windows 的 `target/debug/examples/permission.exe` | `permission.exe` |
| macOS 的 `target/debug/examples/permission` | `permission`，若丢失执行位，在仓库根运行 `chmod +x target/run/permission/permission` |
| `examples/hello/permission.json` | `plugin.json` |
| `examples/hello/permission-locales` 整个文件夹 | `locales` |

1. 在“插件市场 → 开发者模式 → 加载未打包的插件”选 `target/run/permission`。搜索“权限示例”打开。直接双击程序无法取得宿主授权。
2. 先点击计数按钮，再点“申请标注权限”。允许后，数字旁出现“本地标注”。
3. 在“设置 → 已安装插件 → 权限示例”撤销权限，确认标注消失。拒绝时计数仍应生效。明确拒绝后请到设置修改决定，不要循环申请。

[完整代码](../examples/hello/examples/permission.rs) · [示例清单](../examples/hello/permission.json)

## 在自己的清单里写明用途

将下面的 `permissions` 字段加到 `plugin.json` 的根对象。

```json
{
  "permissions": [{
    "id": "demo.annotate",
    "scope": "local",
    "trigger": "use",
    "purpose": {
      "zh": "在本地计数器旁显示示例标注，不读取任何个人内容。",
      "en": "Show a note beside the local counter. No personal content is read."
    }
  }]
}
```

- **何时询问**　可选功能用 `use`，用户点击时再申请。启动就需要的功能用 `start`，轻唤在插件实际启动时检查。声明权限不会让插件自动启动。
- **申请什么**　`id` 标识能力，`scope` 标识范围。各为 1–64 个字符，以小写英文字母开头，可含小写字母、数字、点、下划线和短横线，不能连续用点或以点结尾。最多 16 项，组合不能重复。扩大范围必须换新 ID 或范围，不能只改说明。
- **怎么解释**　`purpose` 说明读取什么、如何使用、保存在哪里、是否外发。至少提供中文或英文，每种语言最多 240 字符，不含换行等控制字符。

## 只在允许后运行

```rust
use keywake_sdk::permissions::{self, PermissionState};

fn on_user_click() {
    match permissions::state("demo.annotate", "local") {
        PermissionState::Allowed => { /* 显示标注 */ }
        PermissionState::Unknown => permissions::request("demo.annotate", "local"),
        PermissionState::Denied => keywake_sdk::open_plugin_settings(),
        PermissionState::Unavailable => { /* 提示检查清单和轻唤连接 */ }
    }
}
```

`state` 读取当前会话快照，首次查询会异步核对，不弹窗。`request` 发出申请后立即返回。等待期间、拒绝或通信失败时都不要运行该功能。不要从绘制、定时器或后台轮询里申请。

窗口创建后启动异步监听，分离和后台运行时也要保持监听。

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

首次接收返回当前状态，连续变化可能合并。撤销或断开时立即停止受保护操作，每次实际访问前再核对状态。不要阻塞窗口线程。

## 授权能保护什么

轻唤根据进程会话核实插件身份，按发布者、仓库、插件 ID、能力和范围分别保存决定。宿主用数据根中的本机密钥验证授权记录，卸载正式插件时清除记录。不要手动复制授权记录。使用权限消息需要支持该功能的宿主，详见[协议定义](../crates/protocol/src/lib.rs)。

原生程序仍有当前用户的系统权限，SDK 无法拦截绕过约定的系统调用。只加载可信程序。声明官方剪贴板的 `clipboard.history / local.encrypted` 也不能获得其后台采集资格。记录许可、暂停偏好和查看解锁分别管理，详见[使用指南](usage.md)。
