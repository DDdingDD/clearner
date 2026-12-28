// 发布构建隐藏控制台窗口；判题子进程由 judge-windows 用 CREATE_NO_WINDOW 单独创建，不受此影响。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    clearner_desktop::run();
}
