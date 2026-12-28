/**
 * 应用外框：顶栏（品牌 / 练习入口 / 当前用户 / 工具链状态）+ 路由出口。
 * 顶栏类名沿用 `.workspace-header`：冒烟脚本通过 `.workspace-header .display-name` 找当前用户。
 */

import { NavLink, Outlet } from "react-router";

import { useBootStore } from "../../stores/bootStore";

const TOOLCHAIN_LABEL = { checking: "检测编译器…", ready: "编译器就绪", missing: "编译器缺失" } as const;

export function AppLayout() {
  const context = useBootStore((state) => state.context);
  const toolchain = useBootStore((state) => state.toolchain);

  return (
    <div className="app-shell">
      <header className="workspace-header">
        <span className="brand">Clearner</span>
        <NavLink to="/problems" className={({ isActive }) => `nav-link${isActive ? " active" : ""}`}>
          练习
        </NavLink>
        {context?.user ? <span className="muted display-name">{context.user.displayName}</span> : null}
        <span className="spacer" />
        <span className={`toolchain toolchain-${toolchain.state}`} title={toolchain.summary}>
          {TOOLCHAIN_LABEL[toolchain.state]}
        </span>
      </header>
      {context?.lastShutdownClean === false ? (
        <div className="notice" role="status">上次未正常退出；未保存的修改可能已丢失。</div>
      ) : null}
      <div className="app-body">
        <Outlet />
      </div>
    </div>
  );
}
