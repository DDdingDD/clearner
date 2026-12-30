//! 进程内会话 ID 与应用级协调区（架构 §7.3、§9.3；SRS USR-005、DAT-003）。
//!
//! 「会话」没有独立的表：就是本进程内存里的一个随机 ID（[`SessionRing`]）。前端每个请求原样带回，
//! 后端与当前值比对；切换用户 / 清空学习进度成功后轮换，旧页面排队的请求一律 `SESSION_EXPIRED`。
//!
//! [`Coordination`] 是所有写路径共用的应用级读写锁：写命令取读锁、彼此互不阻塞；切换用户 /
//! 清空进度取写锁——持锁期间没有任何写在进行，之后开始的写都得先过新会话。
//! 锁顺序固定：关闸 `gate` → `coordination` → 会话 → 各服务内部锁；读锁不跨任务持有。

use std::sync::{Arc, RwLock};

/// 应用级协调区；`()` 只是锁的载体，不承载数据。
pub type Coordination = Arc<tokio::sync::RwLock<()>>;

pub fn new_coordination() -> Coordination {
    Arc::new(tokio::sync::RwLock::new(()))
}

/// 可轮换的进程会话 ID。用 std 锁：`get` 克隆后立刻放锁，锁内不 await。
#[derive(Debug, Clone)]
pub struct SessionRing {
    current: Arc<RwLock<String>>,
}

impl SessionRing {
    pub fn new() -> Self {
        Self {
            current: Arc::new(RwLock::new(fresh_session_id())),
        }
    }

    /// 当前会话 ID 的副本。
    pub fn get(&self) -> String {
        self.current.read().expect("session 锁被毒化").clone()
    }

    pub fn is_current(&self, session_id: &str) -> bool {
        *self.current.read().expect("session 锁被毒化") == session_id
    }

    /// 轮换会话并返回新 ID；此前发出的所有 `UserContext` 立即失效。
    pub fn rotate(&self) -> String {
        let next = fresh_session_id();
        self.current
            .write()
            .expect("session 锁被毒化")
            .clone_from(&next);
        next
    }
}

impl Default for SessionRing {
    fn default() -> Self {
        Self::new()
    }
}

fn fresh_session_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotate_invalidates_previous_id_only() {
        let ring = SessionRing::new();
        let first = ring.get();
        assert_eq!(first.len(), 32);
        assert!(ring.is_current(&first));

        let second = ring.rotate();
        assert_ne!(first, second);
        assert!(!ring.is_current(&first));
        assert!(ring.is_current(&second));
        assert_eq!(ring.get(), second, "克隆共享同一份当前值");
    }
}
