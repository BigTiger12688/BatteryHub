# BatteryHub 界面语言

内置英语、简体中文和 24 种其他语言。语言代码、名称和部分译文取自原项目的 [lang 目录](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/2c90c5c0b35dce82df7c3b0258453d1f63767e13/lang)，遵循 GPL-3.0-or-later。Rust 版本根据控件含义匹配原版同义条目，并为新的菜单和设置补充译文。

## 添加本地语言包

1. 在资源管理器地址栏输入 `%LOCALAPPDATA%\BatteryHub-Rust`，新建 `lang` 文件夹。
2. 在该文件夹内创建 UTF-8 编码的 `.txt` 文件，例如 `en-GB.txt`，填入以下内容。

   ```text
   # 每行一项。等号左侧是 labels.tsv 第一列的英文原文。
   @code = en-GB
   @name = British English
   Device color = Device colour
   Brand colors = Brand colours
   ```

3. 重启 BatteryHub，在设置的语言列表中选择新语言。若使用系统语言，优先匹配完整地区代码，再匹配基础语言。

同一语言代码只加载一份本地文件。代码与内置语言相同时，本地条目优先，未覆盖的条目保留内置译文。新语言未提供的条目显示英语。键名区分大小写，省略号和空格也需与 [labels.tsv](labels.tsv) 首列一致。可直接导入上游格式的纯文本文件，但只有与 Rust 界面同名的键会生效。读取语言包不会执行脚本、写入配置或下载文件。

程序最多检查 128 个普通文本文件，载入 74 份本地语言包。每份文件最大 256 KiB，语言名称限 64 个字符，单条译文限 1024 个 UTF-8 字节。留空的译文、控制字符、含花括号的动态占位符会被忽略。语言包仅替换文案，界面布局方向保持不变。
