# BatteryHub 界面语言

<p align="center"><strong>简体中文</strong> · <a href="README.en.md">English</a>　|　<a href="https://bigtiger12688.github.io/BatteryHub/languages.html">🌐 在线文档</a></p>

在「设置 → 常规」切换语言，在「设置 → 主题」调整配色和动效。两项可独立选择。文档图示统一使用默认主题「初雪」，页面内的设备示例与自定义别名可以保留原文。

![语言和启动](../../docs/general.png)

内置英语、简体中文和 24 种其他语言。语言代码、名称和部分译文取自原项目的 [lang 目录](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/2c90c5c0b35dce82df7c3b0258453d1f63767e13/lang)，遵循 GPL-3.0-or-later。

内置菜单、设置、设备接入和托盘用语从 [labels.tsv](labels.tsv) 读取，繁体中文的补充词条由 [zh-TW.tsv](zh-TW.tsv) 提供。尚未翻译的内容回退到英文。离线帮助正文提供简体中文、繁体中文和英文，其他语言可通过本地语言包逐段补充。复制给外部 AI 客户端的提示词跟随简体或繁体中文界面，其他语言统一使用英文。

## 全部 26 种界面语言

简体中文 · English · 繁體中文 · 日本語 · Deutsch · Français · Español · 한국어 · Português (Brasil) · Русский · Italiano · العربية · Čeština · فارسی · עברית · Magyar · Bahasa Indonesia · Nederlands · Polski · Română · Svenska · ไทย · Türkçe · Українська · O'zbekcha · Tiếng Việt

## 添加本地语言包

1. 在资源管理器地址栏输入 `%LOCALAPPDATA%\BatteryHub-Rust`，新建 `lang` 文件夹。
2. 在该文件夹内创建 UTF-8 编码的 `.txt` 文件，例如 `en-GB.txt`，填入以下内容。

   ```text
   # 每行一项。等号左侧是 labels.tsv 第一列的英文原文。
   @code = en-GB
   @name = British English
   Settings = Preferences
   Dashboard = Overview
   ```

3. 重启 BatteryHub，在设置的语言列表中选择新语言。若使用系统语言，优先匹配完整地区代码，再匹配基础语言。

同一语言代码只加载一份本地文件。代码与内置语言相同时，本地条目优先，未覆盖的条目保留内置译文。新语言未提供的条目显示英语。键名区分大小写，省略号和空格也需与 [labels.tsv](labels.tsv) 首列一致。读取语言包不会执行脚本、写入配置或下载文件。

程序最多检查 128 个普通文本文件，载入 74 份本地语言包。每份文件最大 256 KiB，语言名称限 64 个字符，单条译文限 1024 个 UTF-8 字节。留空的译文、控制字符、含花括号的动态占位符会被忽略。语言包仅替换文案，界面布局方向保持不变。
