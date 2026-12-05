use serde::{Deserialize, Serialize};
use std::borrow::Cow;

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[default]
    #[serde(rename = "en")]
    English,
    #[serde(rename = "zh-CN")]
    Chinese,
}

impl Language {
    pub fn t(self, en: &'static str, zh: &'static str) -> &'static str {
        match self {
            Self::English => en,
            Self::Chinese => zh,
        }
    }

    // Application and renderer diagnostics retain OS details and numeric error codes.
    pub fn diagnostic(self, message: &str) -> Cow<'_, str> {
        if self == Self::English {
            return Cow::Borrowed(message);
        }
        for (en, zh) in DIAGNOSTICS {
            if let Some(detail) = message.strip_prefix(en) {
                let detail = detail.replace("). Reload this source.", "）。请重新加载此来源。");
                return Cow::Owned(format!("{zh}{detail}"));
            }
        }
        Cow::Borrowed(message)
    }
}

const DIAGNOSTICS: &[(&str, &str)] = &[
    (crate::project::CONFLICT, "磁盘上的工程已更改。请使用工程另存为保存副本，或确认替换原文件。"),
    ("The browser could not accept the new address. The source was left unchanged.", "浏览器无法打开新地址。来源设置未更改。"),
    ("Invalid address", "无效的网址"),
    ("Invalid sender name", "无效的发送端名称"),
    ("Invalid CSS", "无效的 CSS"),
    ("Missing settings directory", "找不到设置目录"),
    ("Use 1–8192 pixels, 1–60 fps and a device scale of 0.5–4.", "尺寸应为 1–8192 像素，帧率为 1–60，网页缩放为 0.5–4。"),
    ("The local file is missing or is a directory.", "找不到本地文件，或所选路径是文件夹。"),
    ("Invalid local path.", "本地文件路径无效。"),
    ("Enter a web address or a local file path.", "请输入网页地址或本地文件路径。"),
    ("This address type cannot be opened here. Enter a document address that the embedded browser can display.", "无法在此打开这类地址。请输入内置浏览器可以显示的页面地址。"),
    ("Use 1–200 English letters, numbers, spaces, periods, underscores or hyphens for the sender name.", "发送端名称须为 1–200 个字符，仅可使用英文字母、数字、空格、点、下划线或连字符。"),
    ("The native window is unavailable for tray restore.", "无法从托盘恢复主窗口。"),
    ("Could not load settings. Saving is disabled for this session.", "无法读取设置，本次运行已暂停保存。"),
    ("Could not save settings: ", "无法保存设置："),
    ("Unsupported settings version ", "不支持的设置版本："),
    ("Duplicate source IDs in settings.", "设置中存在重复的来源 ID。"),
    ("Browser cache cleared.", "已清除浏览器缓存。"),
    ("Could not clear browser cache.", "无法清除浏览器缓存。"),
    ("Page returned HTTP ", "网页返回 HTTP "),
    ("Page load failed (", "网页加载失败 ("),
    ("Chromium renderer exited (", "Chromium 渲染进程已退出（"),
    ("Accelerated paint unavailable", "硬件加速绘制不可用"),
    ("Chromium rejected offscreen browser creation", "Chromium 无法创建离屏浏览器"),
    ("CEF UI thread unavailable", "CEF 界面线程不可用"),
    ("Create copy fence", "创建复制同步对象失败"),
    ("Query D3D11.1", "查询 D3D11.1 失败"),
    ("Enumerate display adapters", "枚举显示适配器失败"),
    ("Open Chromium texture on available D3D11 adapters", "无法在可用的 D3D11 适配器上打开 Chromium 纹理"),
    ("Complete Chromium texture copy", "复制 Chromium 纹理失败"),
    ("WebView2 process exited. Stop and restart this source.", "WebView2 进程已退出。请停止并重新启动此来源。"),
    ("Reconnecting graphics device", "正在重新连接图形设备"),
    ("Graphics device unavailable. Stop and restart this source.", "图形设备不可用。请停止并重新启动此来源。"),
    ("Source already active", "来源已启动"),
    ("Unable to initialize Spout sender", "无法初始化 Spout 发送端"),
    ("Spout could not register or resize the sender", "Spout 无法注册发送端或调整尺寸"),
    ("Create D3D11 device", "创建 D3D11 设备失败"),
    ("Allocate frame texture", "分配帧纹理失败"),
    ("Compile resize vertex shader", "编译缩放顶点着色器失败"),
    ("Compile resize pixel shader", "编译缩放像素着色器失败"),
    ("Create vertex shader", "创建顶点着色器失败"),
    ("Create pixel shader", "创建像素着色器失败"),
    ("Create resize sampler", "创建缩放采样器失败"),
    ("Create frame view", "创建帧视图失败"),
    ("Create output view", "创建输出视图失败"),
    ("Publish on sender adapter", "发送端显卡发布帧失败"),
    ("Read preview", "读取预览失败"),
];
