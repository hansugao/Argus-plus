# 编写语言插件

语言插件是后缀为 `.argusplugin` 的 UTF-8 JSON 文件。Argus 只读取其中的译文。翻译者可以在应用中导出模板，也可以用仓库中的命令行工具生成和检查文件。

## 制作与预览

在**设置 → 语言与外观 → 语言插件**中点按**导出模板**。用语言标签作为文件名，例如 `nl-NL.argusplugin`。模板包含原文和对应的键。填写名称、标识、作者和许可证，选择内置的回退语言。没有译文的条目留空。

点按**实时预览**并选择文件。编辑器保存文件后，应用会重新检查和显示译文。停止预览后，点按**添加**，在试用期间选择**保留**。15 秒内未确认会恢复先前的语言。

## 检查与更新

在仓库根目录执行命令。生成文件时请选择尚不存在的文件名。

```sh
cargo run --locked -p argus-plugin-cli -- new nl-NL.argusplugin
cargo run --locked -p argus-plugin-cli -- check nl-NL.argusplugin
cargo run --locked -p argus-plugin-cli -- stats nl-NL.argusplugin
```

跟进新版本时，先备份正在编辑的文件。运行 `cargo run --locked -p argus-plugin-cli -- sync nl-NL.argusplugin` 更新键表。逐条核对原文有改动的译文，确认后再使用 `sync --accept`。

## 文件与校验规则

文件不超过 1 MiB，最多含 8,192 项译文。顶层字段 `argusPlugin` 为数字 `1`，`kind` 为 `language`。保留模板中的版本和原文标记。`language.tag` 指定译文使用的语言，`language.fallback` 指定内置的回退语言。

译文中的占位符、标记和技术标识要与内置英文对应。复数消息按目标语言的复数类别提供译文。检查失败的单条译文使用内置文案，插件卡片可复制检查结果。

授权、删除、数字签名和插件确认等文字始终由应用提供。规则见[多语言](i18n.md#语言插件可以替换的文案)。Mac 版安装的翻译保存在应用数据目录的 `plugins/language` 下。迁移设置时不会复制插件。
