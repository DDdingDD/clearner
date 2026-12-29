# 内容主题来源与原创边界

## 本次参考来源

首版内容扩充于 2026-12-28 核查了以下公开资源：

1. learn-c.org C 教程目录：https://www.learn-c.org/
2. 使用条款：https://www.learn-c.org/tos
3. 上游源仓库：https://github.com/ronreiter/interactive-tutorials
4. C 教程英文源文件：https://github.com/ronreiter/interactive-tutorials/tree/master/tutorials/learn-c.org/en
5. 上游许可证：https://github.com/ronreiter/interactive-tutorials/blob/master/LICENSE

网站使用条款和仓库 `LICENSE` 均标明 Apache License 2.0；核查时仓库根目录没有 `NOTICE` 文件。该许可证允许在遵守条款时使用和改编内容，包括提供许可证、保留相关声明并标明修改。

## 本项目采用的方式

本项目只参考网站的知识顺序、入门切入点和练习形式，教程正文、示例代码、题面、测试用例、提示、参考解答、解析及测验均以中文重新编写，没有逐段翻译或复制上游正文、代码和答案。

因此，`content/` 不加入上游文件副本或许可证文件；本说明仅记录主题参考关系，并保留未来审计所需的来源链接。`content/` 根目录与各类资源目录都有封闭文件白名单，来源说明统一放在 `docs/`。

若以后改为复制、翻译或实质改编上游内容，必须在引入前重新审核 Apache-2.0 义务，提供相应许可文本、版权/归属与修改声明；不得继续把该内容描述为纯主题参考。

## 主题对应关系

| learn-c.org 主题 | 首版内容中的参考位置 |
|---|---|
| Hello, World! | 第一个 C 程序：完整骨架、输出与编译运行 |
| Variables and Types | 变量与常量：基本类型、初始化和常量 |
| Conditions | 分支：关系判断、逻辑组合与多分支 |
| For loops / While loops | 循环：累加、计数、终止条件和循环控制 |
| Arrays | 一维数组：下标、遍历、最值与统计 |
| Functions | 函数：声明、定义、参数、返回值和作用域 |
| Strings | 字符数组与字符串：结尾符、输入宽度、遍历和字符串库 |
| Pointers | 指针入门：地址、解引用和指针读写 |
| Function arguments by reference | 指针参数与简单交换 |
| Structures | 结构体定义、成员访问和简单结构体数组 |

网站的练习形式启发了固定输出、数组统计、循环累加、函数封装判断、指针修改变量和结构体记录等本地练习。每道 Clearner 练习另行定义输入输出、公开/隐藏用例和中文解析，不使用网站在线执行服务。

## 未纳入的网站主题

多维数组、Static、Dynamic allocation、Arrays and Pointers、Recursion、Linked lists、Binary trees、Unions、Pointer Arithmetics、Function Pointers 和 Bitmasks 不在本次独立扩题范围内。首版范围以 SRS §8.2 和 `docs/content-outline.md` 为准；后续如需加入，应先调整大纲并重新评估难度和判题约束。

## 离线与审核

教程不依赖外部网页、在线图片、在线字体或在线判题服务才能理解。上述链接只用于来源审计，不是学习正文的必要依赖。自动 lint 与真实 GCC 回归不能替代内容准确性和原创边界的人工审核；人工审核由 SRS TBD-06a 跟踪（首版已于 2026-12-29 由用户终审通过）。
