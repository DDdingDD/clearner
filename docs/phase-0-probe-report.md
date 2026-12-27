# 阶段 0 TBD 探针报告

## 工具链

- `gcc --version`：gcc.exe (Rev9, Built by MSYS2 project) 16.2.0
- 目标三元组：x86_64-w64-mingw32
- `-std=c17` 下 `__USE_MINGW_ANSI_STDIO`：未定义（默认使用 UCRT 的 printf/scanf）
- 默认编译参数：`-std=c17 -O0 -Wall -Wextra -static-libgcc -static -D__USE_MINGW_ANSI_STDIO=1 -fmessage-length=0 -fdiagnostics-color=never`

## TBD-02 格式符矩阵

| 格式符 | 期望 | -std=c17 | -std=gnu17 | -std=c17 + __USE_MINGW_ANSI_STDIO=1 |
|---|---|---|---|---|
| `%lld` | `-1234567890123` | ✓ | ✓ | ✓ |
| `%zu` | `123456789` | ✓ | ✓ | ✓ |
| `%llu` | `18446744073709551615` | ✓ | ✓ | ✓ |
| `%hd` | `-12345` | ✓ | ✓ | ✓ |
| `%hhd` | `-5` | ✓ | ✓ | ✓ |
| `%Lf` | `1.500000` | ✗ | ✗ | ✓ |
| `%.2Lf` | `1.50` | ✗ | ✗ | ✓ |
| `%e` | `1.234568e+04` | ✓ | ✓ | ✓ |
| `%g` | `0.0001` | ✓ | ✓ | ✓ |
| `%5.1f` | `  3.1` | ✓ | ✓ | ✓ |
| `scanf %Lf` | `1.50` | ✗ | ✗ | ✓ |
| `scanf %zu` | `42` | ✓ | ✓ | ✓ |
各参数下不正确的格式符：
- -std=c17：`%Lf`、`%.2Lf`、`scanf %Lf`
- -std=gnu17：`%Lf`、`%.2Lf`、`scanf %Lf`
- -std=c17 + __USE_MINGW_ANSI_STDIO=1：无

冻结参数（含 `-D__USE_MINGW_ANSI_STDIO=1`）下全部正确。

## TBD-11 学生 exe 的 DLL 依赖

用冻结参数编译学生程序后 `objdump -p` 列出的导入 DLL：
- `KERNEL32.dll`
- `api-ms-win-crt-convert-l1-1-0.dll`
- `api-ms-win-crt-environment-l1-1-0.dll`
- `api-ms-win-crt-filesystem-l1-1-0.dll`
- `api-ms-win-crt-heap-l1-1-0.dll`
- `api-ms-win-crt-locale-l1-1-0.dll`
- `api-ms-win-crt-math-l1-1-0.dll`
- `api-ms-win-crt-private-l1-1-0.dll`
- `api-ms-win-crt-runtime-l1-1-0.dll`
- `api-ms-win-crt-stdio-l1-1-0.dll`
- `api-ms-win-crt-string-l1-1-0.dll`

非系统 DLL：无

结论：学生 exe 只依赖 Windows 自带的 UCRT（`api-ms-win-crt-*` → `ucrtbase.dll`，Win10+ 内置），运行时不需要工具链目录，也不需要 PATH（TBD-11 关闭）。

## TBD-02 模板在 -Wall -Wextra 下的警告

初学者模板（中文提示语、`scanf`、`int sum = a + b;`）在冻结参数下：退出码 0，警告 0 条。

## TBD-17 诊断语言

### 判题环境 `LC_ALL=C` / `LANG=C`

退出码 1；诊断头行 1 条，全部为英文：**true**

```text
C:\Users\a\AppData\Local\Temp\.tmpY7bNH9\diag\main.c: In function 'main':
C:\Users\a\AppData\Local\Temp\.tmpY7bNH9\diag\main.c:4:22: error: expected ';' before 'return'
    4 |     printf("%d\n", a)
      |                      ^
      |                      ;
    5 |     return 0;
      |     ~~~~~~```

### 对照 `LC_ALL=zh_CN.UTF-8` / `LANG=zh_CN.UTF-8`

退出码 1；诊断头行 1 条，全部为英文：**true**

```text
C:\Users\a\AppData\Local\Temp\.tmpY7bNH9\diag\main.c: In function 'main':
C:\Users\a\AppData\Local\Temp\.tmpY7bNH9\diag\main.c:4:22: error: expected ';' before 'return'
    4 |     printf("%d\n", a)
      |                      ^
      |                      ;
    5 |     return 0;
      |     ~~~~~~```

### 对照 不设任何 locale 变量

退出码 1；诊断头行 1 条，全部为英文：**true**

```text
C:\Users\a\AppData\Local\Temp\.tmpY7bNH9\diag\main.c: In function 'main':
C:\Users\a\AppData\Local\Temp\.tmpY7bNH9\diag\main.c:4:22: error: expected ';' before 'return'
    4 |     printf("%d\n", a)
      |                      ^
      |                      ;
    5 |     return 0;
      |     ~~~~~~```

结论：ucrt64 的 GCC 不带本地化消息目录（`share/locale` 已裁剪，且 MinGW 构建默认无 NLS），三组环境下诊断都只有英文；`LC_ALL=C` 继续保留在 `compile_env` 里作为双保险。

## TBD-12 非 ASCII 路径

目录 `C:\Users\a\AppData\Local\Temp\.tmpY7bNH9\含 空格 的目录`：

- 编译退出码 0（源码、exe、cwd 都含中文与空格）；
- 以**无 PATH** 环境运行：退出码 0，输出 `hello 5`。

结论：TBD-12 —— 全链路使用 `CreateProcessW` 宽字符 API 与 MS CRT 引号规则，非 ASCII 路径可用。

## TBD-16 冷/热编译耗时

热编译 5 次：最小 157 ms，平均 166 ms（本机，杀软已扫过）。

冷编译（TBD-16）：工具链复制到新目录 `C:\git\clearner\target\cold-toolchain\ucrt64`（2235 ms）后**首次**编译 384 ms（退出码 0）；随后两次 162 / 168 ms。若首次明显慢于随后两次，差额就是杀软/SmartScreen 对新文件的首次扫描代价，需要计入编译超时或在安装后预热。

## TBD-03 内存上限实验

执行器把 `memoryLimitBytes` 映射到 Job 的 `JOB_OBJECT_LIMIT_PROCESS_MEMORY` + `JOB_OBJECT_LIMIT_JOB_MEMORY`（按**提交内存**计）：越限的分配直接失败（`malloc` 返回 NULL，触碰与否都一样），内核同时向 Job 的完成端口投递 `JOB_OBJECT_MSG_*_MEMORY_LIMIT`；执行器每 50 ms 收一次，进程退出后再补收一次，收到即 MLE。

同一程序（循环 malloc 直到失败 → 打印峰值 → 以 0 退出），上限 64 MiB：

| 分配方式 | 开启上限 | 关闭上限 | 进程自己看到的峰值提交 |
|---|---|---|---|
| 64 KiB 块，触碰 | MLE @53 ms | WA @0 ms | `limit=67108864 peakProcess=65998848 peakJob=67162112` |
| 1 MiB 块，触碰 | MLE @36 ms | WA @0 ms | `limit=67108864 peakProcess=66973696 peakJob=68145152` |
| 1 MiB 块，只 malloc 不触碰 | MLE @19 ms | WA @0 ms | `limit=67108864 peakProcess=65957888 peakJob=67137536` |
| 4 MiB 块，触碰 | MLE @40 ms | WA @0 ms | `limit=67108864 peakProcess=63627264 peakJob=64811008` |
| 16 MiB 块，触碰 | MLE @31 ms | WA @0 ms | `limit=67108864 peakProcess=50950144 peakJob=52125696` |
| 单次 100 MiB（超过上限） | MLE @25 ms | WA @0 ms | `limit=67108864 peakProcess=1179648 peakJob=1683456` |

结论：所有分配粒度都判为 MLE（包括单次超大分配这种「峰值只有 ~1 MiB」的情况 —— 按峰值比较是判不出来的，所以不用峰值阈值）；关闭上限时分配一直成功（程序累计到 1 GiB 后自行停止、正常退出，表中显示 WA 只是因为期望输出为空）。MLE 的 `limitEventAtMs` 是收到消息/进程退出的时刻，与真实超限时刻相差 ≤ 50 ms。


