/* 夹具：启动子进程、孙进程并全部挂起 —— TLE 后整棵进程树必须被 Job 清理。
 *
 * 用法：main.exe parent            —— 父进程：从 stdin 读 PID 文件路径，启动 child，然后空转
 *       main.exe child  <pid 文件> —— 子进程：启动 grandchild，然后空转
 *       main.exe grandchild <pid 文件> —— 孙进程：空转
 * 每个进程把自己的角色和 PID 追加到 PID 文件，判题结束后测试据此检查进程是否全部消失。 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void record(const wchar_t *path, const char *role) {
    FILE *f = _wfopen(path, L"a");
    if (f) {
        fprintf(f, "%s %lu\n", role, (unsigned long)GetCurrentProcessId());
        fclose(f);
    }
}

static void spawn_self(const wchar_t *pid_path, const wchar_t *role) {
    wchar_t exe[MAX_PATH];
    GetModuleFileNameW(NULL, exe, MAX_PATH);
    wchar_t cmd[MAX_PATH * 2 + 32];
    swprintf(cmd, (sizeof cmd / sizeof cmd[0]), L"\"%ls\" %ls \"%ls\"", exe, role, pid_path);
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    ZeroMemory(&si, sizeof si);
    ZeroMemory(&pi, sizeof pi);
    si.cb = sizeof si;
    /* bInheritHandles = TRUE：子进程继承 stdio，与我们持有的管道写端一起被 Job 终止后 EOF 才会到 */
    if (CreateProcessW(NULL, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
}

int main(int argc, char **argv) {
    char role[32];
    strncpy(role, argc > 1 ? argv[1] : "parent", sizeof role - 1);
    role[sizeof role - 1] = '\0';

    wchar_t path[MAX_PATH];
    if (argc > 2) {
        /* 参数是 ANSI 编码（测试保证 PID 文件路径为纯 ASCII 时走这里） */
        MultiByteToWideChar(CP_ACP, 0, argv[2], -1, path, MAX_PATH);
    } else {
        /* stdin 里的路径是 UTF-8 字节（判题输入原样写入） */
        char utf8[MAX_PATH * 3];
        if (!fgets(utf8, sizeof utf8, stdin)) {
            return 1;
        }
        utf8[strcspn(utf8, "\r\n")] = '\0';
        MultiByteToWideChar(CP_UTF8, 0, utf8, -1, path, MAX_PATH);
    }

    record(path, role);
    if (strcmp(role, "parent") == 0) {
        spawn_self(path, L"child");
        printf("started\n");
        fflush(stdout);
    } else if (strcmp(role, "child") == 0) {
        spawn_self(path, L"grandchild");
    }
    for (;;) {
        Sleep(1000);
    }
}
