/**
 * 档案页（USR-001、INS-002）：首次启动的建档（阻塞式必经页）。
 * 用户切换在阶段 1c 加入，届时这里同时列出已有档案供选择。
 */

import { CreateProfileForm } from "../components/user/CreateProfileForm";
import { useBootStore } from "../stores/bootStore";

export function ProfilePage() {
  const createUser = useBootStore((state) => state.createUser);

  const handleSubmit = async (displayName: string) => {
    await createUser(displayName);
  };

  return (
    <main className="profile-page" data-route="profile">
      <section className="profile-card">
        <h1>欢迎使用 Clearner</h1>
        <p className="muted">先创建你的档案：代码、进度和成绩都保存在本机。</p>
        <CreateProfileForm onSubmit={handleSubmit} />
      </section>
    </main>
  );
}
