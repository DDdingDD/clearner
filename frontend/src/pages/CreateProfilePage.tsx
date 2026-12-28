/** 首次启动的建档页（USR-001、INS-002）。 */

import { CreateProfileForm } from "../components/user/CreateProfileForm";
import { useBootStore } from "../stores/bootStore";

export function CreateProfilePage() {
  const createUser = useBootStore((state) => state.createUser);

  const handleSubmit = async (displayName: string) => {
    await createUser(displayName);
  };

  return (
    <main className="profile-page">
      <section className="profile-card">
        <h1>欢迎使用 Clearner</h1>
        <p className="muted">先创建你的档案：代码、进度和成绩都保存在本机。</p>
        <CreateProfileForm onSubmit={handleSubmit} />
      </section>
    </main>
  );
}
