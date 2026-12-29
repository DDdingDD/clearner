/**
 * 应用外框：顶栏（品牌 / 学习路径 / 练习 / 设置 / 当前用户 / 工具链状态）+ 路由出口。
 * 顶栏类名沿用 `.workspace-header`：冒烟脚本通过 `.workspace-header .display-name` 找当前用户。
 */

import { NavLink, Outlet } from "react-router";

import { ROUTES } from "../../lib/routes";
import { useBootStore } from "../../stores/bootStore";

const TOOLCHAIN_LABEL = { checking: "检测编译器…", ready: "编译器就绪", missing: "编译器缺失" } as const;

const NAV_ITEMS: Array<{ to: string; label: string; end?: boolean }> = [
  { to: ROUTES.home, label: "学习路径", end: true },
  { to: ROUTES.problems, label: "练习" },
  { to: ROUTES.settings, label: "设置" },
];

export function AppLayout() {
  const context = useBootStore((state) => state.context);
  const toolchain = useBootStore((state) => state.toolchain);

  return (
    <div className="app-shell">
      <header className="workspace-header">
        <span className="brand">Clearner</span>
        {NAV_ITEMS.map((item) => (
          <NavLink
            key={item.to}
            to={item.to}
            end={item.end === true}
            className={({ isActive }) => `nav-link${isActive ? " active" : ""}`}
          >
            {item.label}
          </NavLink>
        ))}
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
