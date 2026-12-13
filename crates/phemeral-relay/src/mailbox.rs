//! One bounded, serialized SQLite writer. Only authenticated Registration supplies route/role.
use phemeral_session::{hash, mail::*};
use tokio_rusqlite::{Connection, OptionalExtension, params};

pub(super) struct Mailbox(Connection);
impl Mailbox {
    pub async fn open(path: std::path::PathBuf) -> tokio_rusqlite::Result<Self> {
        let db = Connection::open(path).await?;
        db.call(|c| {
            c.execute_batch(
                "PRAGMA journal_mode=DELETE;
                 PRAGMA synchronous=FULL;
                 PRAGMA secure_delete=ON;
                 PRAGMA max_page_count=16384;
                 CREATE TABLE IF NOT EXISTS mail(
                    route BLOB NOT NULL, sender INTEGER NOT NULL, id BLOB NOT NULL,
                    digest BLOB NOT NULL, body BLOB, expires INTEGER NOT NULL,
                    PRIMARY KEY(route,sender,id));
                 CREATE INDEX IF NOT EXISTS expiration ON mail(expires);
                 DELETE FROM mail WHERE expires<=unixepoch();",
            )?;
            Ok(())
        })
        .await?;
        Ok(Self(db))
    }
    pub async fn purge(&self) -> tokio_rusqlite::Result<()> {
        self.0
            .call(|c| {
                c.execute("DELETE FROM mail WHERE expires<=unixepoch()", [])?;
                Ok(())
            })
            .await
    }
    pub async fn handle(&self, route: [u8; 32], role: u8, request: Vec<u8>) -> Result<Vec<u8>, ()> {
        self.0
            .call(move |c| {
                const INSERT: &str = "INSERT INTO mail SELECT ?1,?2,?3,?4,?5,unixepoch()+86400
    WHERE (SELECT count(*) FROM mail)<50000
    AND NOT EXISTS(SELECT 1 FROM mail WHERE route=?1 AND sender=2)
    AND (SELECT count(*) FROM mail WHERE route=?1 AND sender=?2 AND body IS NOT NULL)<100";
                const FREEZE_ROUTE: &str =
                    "INSERT OR REPLACE INTO mail SELECT ?1,2,X'',X'',NULL,unixepoch()+86400
    WHERE (SELECT count(*) FROM mail)<50000
    AND NOT EXISTS(SELECT 1 FROM mail WHERE route=?1 AND body IS NOT NULL)";
                let tx = c.transaction()?;
                tx.execute("DELETE FROM mail WHERE expires<=unixepoch()", [])?;
                let mut out = vec![BLOCKED];
                match request.as_slice() {
                    [PUT, body @ ..] if body.len() == SIZE => {
                        let id = &body[..ID];
                        let digest = hash(body);
                        let query = "SELECT digest FROM mail WHERE route=? AND sender=? AND id=?";
                        let prior: Option<Vec<u8>> = tx
                            .query_row(query, params![route, role, id], |row| row.get(0))
                            .optional()?;
                        let accepted = if let Some(old) = prior {
                            old == digest
                        } else {
                            tx.execute(INSERT, params![route, role, id, digest, body])? == 1
                        };
                        if accepted {
                            out = vec![STORED];
                            out.extend(id);
                        }
                    }
                    [FETCH] | [ACK_NEXT, ..] => {
                        let ids = &request[1..];
                        if ids.len() > ID * BATCH
                            || !ids.len().is_multiple_of(ID)
                            || (request[0] == ACK_NEXT && ids.is_empty())
                        {
                            return Ok(None);
                        }
                        let clear = "UPDATE mail SET body=NULL WHERE route=? AND sender=? AND id=?";
                        for id in ids.chunks_exact(ID) {
                            tx.execute(clear, params![route, 1 - role, id])?;
                        }
                        out = vec![PAGE];
                        let mut stmt = tx.prepare(
                            "SELECT body FROM mail WHERE route=? AND sender=?
 AND body IS NOT NULL ORDER BY rowid LIMIT ?",
                        )?;
                        for row in stmt.query_map(params![route, 1 - role, BATCH], |r| {
                            r.get::<_, Vec<u8>>(0)
                        })? {
                            out.extend(row?);
                        }
                    }
                    // A short-lived barrier serializes an in-person top-up against concurrent deposits.
                    [FREEZE] if role == 0 => {
                        if tx.execute(FREEZE_ROUTE, [route])? == 1 {
                            out = vec![FROZEN];
                        }
                    }
                    _ => return Ok(None),
                }
                tx.commit()?;
                Ok(Some(out))
            })
            .await
            .map_err(|_| ())?
            .ok_or(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn bounded_dedup_expiry_and_rotation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("queue");
        let db = Mailbox::open(path.clone()).await.unwrap();
        let route = [5; 32];
        let put = |n| {
            let mut bytes = vec![n; SIZE + 1];
            bytes[0] = PUT;
            bytes
        };
        for i in 0..100 {
            assert_eq!(db.handle(route, 0, put(i)).await.unwrap()[0], STORED);
        }
        assert_eq!(db.handle(route, 0, put(100)).await.unwrap(), [BLOCKED]);
        assert_eq!(db.handle(route, 0, put(0)).await.unwrap()[0], STORED);
        let mut conflict = put(0);
        conflict[SIZE] = 1;
        assert_eq!(db.handle(route, 0, conflict).await.unwrap(), [BLOCKED]);
        assert_eq!(db.handle(route, 0, vec![FREEZE]).await.unwrap(), [BLOCKED]);
        assert_eq!(db.handle(route, 0, vec![FETCH]).await.unwrap(), [PAGE]);
        drop(db);
        let db = Mailbox::open(path).await.unwrap();
        let page = db.handle(route, 1, vec![FETCH]).await.unwrap();
        assert_eq!(page.len(), 1 + SIZE * BATCH);
        assert!(page == db.handle(route, 1, vec![FETCH]).await.unwrap());
        let mut ack = vec![ACK_NEXT];
        ack.extend([0; ID]);
        let next = db.handle(route, 1, ack.clone()).await.unwrap();
        assert!(next == db.handle(route, 1, ack).await.unwrap());
        assert_eq!(next[1], 1);
        db.0.call(|c| {
            c.execute("UPDATE mail SET expires=unixepoch()", [])?;
            Ok(())
        })
        .await
        .unwrap();
        db.purge().await.unwrap();
        assert_eq!(db.handle(route, 1, vec![FETCH]).await.unwrap(), [PAGE]);
        assert_eq!(db.handle(route, 0, vec![FREEZE]).await.unwrap(), [FROZEN]);
        assert_eq!(db.handle(route, 1, put(1)).await.unwrap(), [BLOCKED]);
    }
}
