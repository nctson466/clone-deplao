use std::path::Path;

use deplao_core::{ChatMessage, DeliveryStatus, ThreadSummary};
use rusqlite::{Connection, OptionalExtension, params};

/// Kho lưu trữ cục bộ SQLite siêu nhẹ (giới hạn bộ nhớ đệm trang SQLite tối đa 2 MB).
/// Hỗ trợ phân trang theo thời gian để tầng GUI chỉ cần giữ tối đa 60 tin nhắn trên RAM.
pub struct ChatStore {
    conn: Connection,
}

impl ChatStore {
    pub fn open_file(path: &Path) -> Result<Self, rusqlite::Error> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        let store = Self { conn };
        store.init_schema()?;
        Ok(store)
    }

    pub fn open_in_memory() -> Result<Self, rusqlite::Error> {
        let conn = Connection::open_in_memory()?;
        let store = Self { conn };
        store.init_schema()?;
        Ok(store)
    }

    fn init_schema(&self) -> Result<(), rusqlite::Error> {
        self.conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA cache_size = -2048;

            CREATE TABLE IF NOT EXISTS threads (
                id          TEXT PRIMARY KEY,
                is_pinned   INTEGER NOT NULL DEFAULT 0,
                last_ts     INTEGER NOT NULL DEFAULT 0,
                json_data   TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS messages (
                id          TEXT PRIMARY KEY,
                thread_id   TEXT NOT NULL,
                ts          INTEGER NOT NULL,
                json_data   TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_messages_thread_ts
                ON messages (thread_id, ts DESC);

            CREATE TABLE IF NOT EXISTS msg_meta (
                msg_id      TEXT PRIMARY KEY,
                cli_msg_id  TEXT NOT NULL,
                ts          INTEGER NOT NULL
            );
            ",
        )?;
        Ok(())
    }

    pub fn upsert_thread(&self, thread: &ThreadSummary) -> Result<(), rusqlite::Error> {
        if let Ok(json) = serde_json::to_string(thread) {
            self.conn.execute(
                "INSERT INTO threads (id, is_pinned, last_ts, json_data)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(id) DO UPDATE SET
                    is_pinned = excluded.is_pinned,
                    last_ts = excluded.last_ts,
                    json_data = excluded.json_data",
                params![
                    thread.id,
                    i32::from(thread.is_pinned),
                    thread.last_timestamp_ms,
                    json
                ],
            )?;
        }
        Ok(())
    }

    pub fn load_threads(&self) -> Result<Vec<ThreadSummary>, rusqlite::Error> {
        let mut stmt = self.conn.prepare(
            "SELECT json_data FROM threads
             ORDER BY is_pinned DESC, last_ts DESC",
        )?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut out = Vec::new();
        for item in rows.flatten() {
            if let Ok(thread) = serde_json::from_str::<ThreadSummary>(&item) {
                out.push(thread);
            }
        }
        Ok(out)
    }

    pub fn upsert_message(&self, msg: &ChatMessage) -> Result<(), rusqlite::Error> {
        if let Ok(json) = serde_json::to_string(msg) {
            self.conn.execute(
                "INSERT INTO messages (id, thread_id, ts, json_data)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(id) DO UPDATE SET
                    ts = excluded.ts,
                    json_data = excluded.json_data",
                params![msg.id, msg.thread_id, msg.timestamp_ms, json],
            )?;
        }
        Ok(())
    }

    pub fn get_message(&self, msg_id: &str) -> Result<Option<ChatMessage>, rusqlite::Error> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT json_data FROM messages WHERE id = ?1",
                params![msg_id],
                |row| row.get(0),
            )
            .optional()?;

        Ok(raw.and_then(|s| serde_json::from_str(&s).ok()))
    }

    pub fn delete_message(&self, msg_id: &str) -> Result<(), rusqlite::Error> {
        self.conn
            .execute("DELETE FROM messages WHERE id = ?1", params![msg_id])?;
        Ok(())
    }

    pub fn upsert_msg_meta(&self, msg_id: &str, cli_msg_id: &str, ts: i64) {
        if msg_id.is_empty() || cli_msg_id.is_empty() {
            return;
        }
        let _ = self.conn.execute(
            "INSERT INTO msg_meta (msg_id, cli_msg_id, ts)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(msg_id) DO UPDATE SET
                cli_msg_id = excluded.cli_msg_id,
                ts = excluded.ts",
            params![msg_id, cli_msg_id, ts],
        );
    }

    pub fn get_msg_meta(&self, msg_id: &str) -> Option<(String, i64)> {
        self.conn
            .query_row(
                "SELECT cli_msg_id, ts FROM msg_meta WHERE msg_id = ?1",
                params![msg_id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
            )
            .optional()
            .ok()
            .flatten()
    }

    /// Nâng cấp một tin nhắn tạm (`local-msg-*` / `stk-*` / `img-*` / `file-*`) sang `msgId` thật của Zalo.
    pub fn upgrade_optimistic_message_id(
        &self,
        temp_msg_id: &str,
        real_msg_id: &str,
        cli_msg_id: &str,
        status: DeliveryStatus,
    ) -> Option<ChatMessage> {
        let mut msg = self.get_message(temp_msg_id).ok()??;
        let _ = self.delete_message(temp_msg_id);
        msg.id = real_msg_id.to_string();
        msg.status = status;
        let _ = self.upsert_message(&msg);
        self.upsert_msg_meta(real_msg_id, cli_msg_id, msg.timestamp_ms);
        Some(msg)
    }

    /// Tìm và xóa tin nhắn tạm (`local-msg-*` / `stk-*` / `img-*` / `file-*`) vừa gửi trong vòng 25 giây
    /// để tránh nhân đôi khi WebSocket Zalo dội ngược (echo) tin nhắn thật có `msgId` chuẩn từ máy chủ.
    pub fn remove_matching_optimistic_message(
        &self,
        thread_id: &str,
        real_msg: &ChatMessage,
    ) -> Option<String> {
        if !real_msg.is_self {
            return None;
        }
        let (recent, _) = self.load_recent_messages(thread_id, 20).ok()?;
        let target_summary = real_msg.content.summary_text();
        for candidate in recent.into_iter().rev() {
            let is_temp = candidate.id.starts_with("local-msg-")
                || candidate.id.starts_with("stk-")
                || candidate.id.starts_with("img-")
                || candidate.id.starts_with("file-");
            let close_in_time = (real_msg.timestamp_ms - candidate.timestamp_ms).abs() <= 30_000;
            if is_temp
                && candidate.is_self
                && close_in_time
                && candidate.content.summary_text() == target_summary
            {
                let _ = self.delete_message(&candidate.id);
                return Some(candidate.id);
            }
        }
        None
    }

    /// Tải `limit` tin nhắn mới nhất của một hội thoại theo thứ tự thời gian tăng dần,
    /// kèm cờ `has_older` báo hiệu còn tin nhắn cũ hơn trong SQLite hay không.
    pub fn load_recent_messages(
        &self,
        thread_id: &str,
        limit: usize,
    ) -> Result<(Vec<ChatMessage>, bool), rusqlite::Error> {
        let query_limit = (limit + 1) as i64;
        let mut stmt = self.conn.prepare(
            "SELECT json_data FROM messages
             WHERE thread_id = ?1
             ORDER BY ts DESC, id DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![thread_id, query_limit], |row| {
            row.get::<_, String>(0)
        })?;

        let mut fetched: Vec<ChatMessage> = rows
            .flatten()
            .filter_map(|raw| serde_json::from_str::<ChatMessage>(&raw).ok())
            .collect();

        let has_older = fetched.len() > limit;
        if has_older {
            fetched.truncate(limit);
        }
        fetched.reverse();
        Ok((fetched, has_older))
    }

    /// Phân trang: tải thêm `limit` tin nhắn cũ hơn mốc `before_ts`.
    pub fn load_older_messages(
        &self,
        thread_id: &str,
        before_ts: i64,
        limit: usize,
    ) -> Result<(Vec<ChatMessage>, bool), rusqlite::Error> {
        let query_limit = (limit + 1) as i64;
        let mut stmt = self.conn.prepare(
            "SELECT json_data FROM messages
             WHERE thread_id = ?1 AND ts < ?2
             ORDER BY ts DESC, id DESC
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![thread_id, before_ts, query_limit], |row| {
            row.get::<_, String>(0)
        })?;

        let mut fetched: Vec<ChatMessage> = rows
            .flatten()
            .filter_map(|raw| serde_json::from_str::<ChatMessage>(&raw).ok())
            .collect();

        let has_older = fetched.len() > limit;
        if has_older {
            fetched.truncate(limit);
        }
        fetched.reverse();
        Ok((fetched, has_older))
    }

    pub fn count_total_messages(&self) -> Result<usize, rusqlite::Error> {
        let count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM messages", [], |row| row.get(0))?;
        Ok(count.max(0) as usize)
    }

    pub fn clear_all(&self) -> Result<(), rusqlite::Error> {
        self.conn
            .execute_batch("DELETE FROM messages; DELETE FROM threads;")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deplao_core::{DeliveryStatus, MessageContent};

    #[test]
    fn sqlite_pagination_loads_recent_and_older_windows() {
        let store = ChatStore::open_in_memory().expect("Mở SQLite in-memory thành công");
        for idx in 1..=10 {
            let msg = ChatMessage {
                id: format!("m-{idx:02}"),
                thread_id: "t-1".into(),
                sender_id: "u-1".into(),
                sender_name: "An".into(),
                sender_avatar_color: 0x2563EB,
                is_self: idx % 2 == 0,
                timestamp_ms: idx * 1000,
                time_label: format!("09:{idx:02}"),
                content: MessageContent::Text {
                    text: format!("Tin nhắn số {idx}"),
                    mentions: Vec::new(),
                },
                quote: None,
                reactions: Vec::new(),
                status: DeliveryStatus::Seen,
            };
            store.upsert_message(&msg).unwrap();
        }

        assert_eq!(store.count_total_messages().unwrap(), 10);

        let (recent, has_older) = store.load_recent_messages("t-1", 4).unwrap();
        assert!(has_older);
        assert_eq!(recent.len(), 4);
        assert_eq!(recent[0].timestamp_ms, 7000);
        assert_eq!(recent[3].timestamp_ms, 10000);

        let (older, still_has_older) = store
            .load_older_messages("t-1", recent[0].timestamp_ms, 4)
            .unwrap();
        assert!(still_has_older);
        assert_eq!(older.len(), 4);
        assert_eq!(older[0].timestamp_ms, 3000);
        assert_eq!(older[3].timestamp_ms, 6000);
    }
}
