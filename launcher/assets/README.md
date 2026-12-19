# 轻唤主程序图标

编辑 keywake.svg 的按键轮廓、渐变与 mark 路径，保留 mark 标识。16 像素版在 scripts/brand/src/main.rs 中单独校正箭头和竖画。图标用透明背景，边缘在预乘 alpha 空间超采样并缩小。

在仓库根目录执行 `cargo run --release --manifest-path scripts/brand/Cargo.toml`，输出同目录的 keywake.png、keywake.ico 和 target/KeyWake-Brand-preview.png。预览为浅、深底的 256 像素与 16 到 64 像素原尺寸对照。日常打包直接使用已有成品，无需重新渲染。

launcher/keywake.rc 将图标组 101 嵌入 KeyWake.exe。Windows 宿主窗口与通知区域使用该资源，附着时临时替换成插件清单的 PNG。scripts/verify-icon.ps1 按数据文件打开 EXE，检查资源组及所有图像，不运行启动器。
