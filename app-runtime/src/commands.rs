//! Distinct admission, durable commit and exclusive publication contracts.
//! Stream names must include the application and tenant. A key is unique
//! within its event stream. Never recycle the key for another request.
use crate::command_policy::{acquired, decide, matched_one, valid_expected, Decision};
use chrono_kameo_es::{
    messaging::RedisStream, Aggregate, CommandError, Entity, Journal, StoreResult,
};
use mongodb::{
    bson::{doc, oid::ObjectId, DateTime, Document},
    options::{Acknowledgment, CollectionOptions, ReturnDocument, WriteConcern},
    Collection, Database,
};
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;

/// The key, expected version and effect are stored together in one event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request<K, T> {
    pub key: K,
    pub expected_revision: i64,
    pub input: T,
}

/// A Redis receipt locates the queued message. It cannot serve as a read version.
#[derive(Debug)]
pub struct Accepted<K> {
    pub key: K,
    pub message_id: String,
}

/// Only durable submissions issue this receipt. A retry recovers the original revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Committed<K> {
    pub key: K,
    pub revision: i64,
}

/// ```compile_fail,E0061
/// use app_runtime::commands::*;
/// async fn rejected(stream: &chrono_kameo_es::messaging::RedisStream<Request<u32,u8>>, request: &Request<u32,u8>) {
///     let _ = QueuedCommand::enqueue(stream, request).await;
/// }
/// ```
///
/// ```compile_fail,E0308
/// use app_runtime::commands::*;
/// async fn rejected(stream: &chrono_kameo_es::messaging::RedisStream<Request<u32,u8>>, request: &Request<u32,u8>) {
///     let _ = QueuedCommand::enqueue(true, stream, request).await;
/// }
/// ```
pub enum QueuedCommand {
    AcceptRedeliveryAndDelayedVisibility,
}

impl QueuedCommand {
    /// A transport error leaves admission unknown. Reconcile using the original key.
    // verus-boundary d273201fc4319964c4b8639554ee076d6dd7884e4398a17baece8249b3de16c4 Forward valid_expected to RedisStream and bind the XADD ID only after local WAITAOF.
    pub async fn enqueue<K: Serialize + Clone, T: Serialize>(
        self,
        stream: &RedisStream<Request<K, T>>,
        request: &Request<K, T>,
    ) -> StoreResult<Accepted<K>> {
        let Self::AcceptRedeliveryAndDelayedVisibility = self;
        if !valid_expected(request.expected_revision) {
            return Err("invalid expected revision".into());
        }
        let message_id = stream.publish(request).await?;
        Ok(Accepted {
            key: request.key.clone(),
            message_id,
        })
    }
}

/// ```compile_fail,E0061
/// use app_runtime::commands::*;
/// fn rejected<A: chrono_kameo_es::Aggregate + Send + Sync + 'static>(journal: chrono_kameo_es::Journal) where A::Event: Send {
///     let _ = DurableCommand::open::<A>(journal);
/// }
/// ```
///
/// ```compile_fail,E0308
/// use app_runtime::commands::*;
/// fn rejected<A: chrono_kameo_es::Aggregate + Send + Sync + 'static>(journal: chrono_kameo_es::Journal) where A::Event: Send {
///     let _ = DurableCommand::open::<A>(true, journal);
/// }
/// ```
pub enum DurableCommand {
    WaitForCommitOrReportUnknown,
}

/// Register once per aggregate, normally in a Kameo actor. The private entity
/// cannot be replaced by a memory-only or write-behind handle.
pub struct DurableWriter<A>(Entity<A>);

impl DurableCommand {
    // verus-boundary 31326142016cbbb60f9f43cbc1e098d848e0b1f4f896df436d27d8d666c87074 Start the durable chrono-kameo-es entity and its Tokio checkpoint worker.
    pub fn open<A: Aggregate + Send + Sync + 'static>(self, journal: Journal) -> DurableWriter<A>
    where
        A::Event: Send,
    {
        let Self::WaitForCommitOrReportUnknown = self;
        DurableWriter(Entity::open(journal, false))
    }
}

/// Evidence from the aggregate's deterministic fold. Keep enough history
/// to cover the promised retry window and never forget the head revision.
pub struct History {
    pub head: i64,
    /// Original revision and payload equality, or None for an unseen key.
    pub previous: Option<(i64, bool)>,
}

impl<A: Aggregate + Send + Sync + 'static> DurableWriter<A> {
    /// The store may repeat `observe` after a race. It must never perform I/O.
    /// `Unavailable` means the caller cannot assume either success or failure.
    // verus-boundary ebeab4132438917c4c9c8b6f912fb4520da607bb20e770fb457802cade85465f Bind the application fold and verified append and replay decisions to Entity journal confirmation.
    pub async fn commit<K: Clone, T: Clone>(
        &mut self,
        request: &Request<K, T>,
        observe: impl Fn(&A, &Request<K, T>) -> History,
    ) -> Result<Committed<K>, CommandError<Decision>>
    where
        A: Aggregate<Event = Request<K, T>>,
        A::Event: Send,
    {
        let result = self
            .0
            .execute::<Decision>(|state| {
                let History { head, previous } = observe(state, request);
                decide(head, request.expected_revision, previous).append()?;
                Ok(request.clone())
            })
            .await;
        let revision = match result {
            Ok(revision) => revision,
            Err(CommandError::Rejected(reason)) => {
                reason.replay().map_err(CommandError::Rejected)?
            }
            Err(error) => return Err(error),
        };
        Ok(Committed {
            key: request.key.clone(),
            revision,
        })
    }
}

/// One job document per scoped operation. The result and the fencing check
/// share a single MongoDB write. This cannot fence an unrelated external API.
/// ```compile_fail,E0061
/// use app_runtime::commands::*;
/// async fn rejected(db: &mongodb::Database) {
///     let _ = ExclusiveJob::acquire(db, "jobs", "item").await;
/// }
/// ```
///
/// ```compile_fail,E0308
/// use app_runtime::commands::*;
/// async fn rejected(db: &mongodb::Database) {
///     let _ = ExclusiveJob::acquire(true, db, "jobs", "item").await;
/// }
/// ```
pub enum ExclusiveJob {
    PauseWritesOnLostOwnership { lease_ms: NonZeroU32 },
}

pub struct Lease {
    rows: Collection<Document>,
    key: String,
    owner: ObjectId,
    generation: i64,
    lease_ms: i64,
}

impl ExclusiveJob {
    /// Use a dedicated collection. Retain completed jobs for as long as a
    /// retry can arrive. None means busy, already committed or not claimable.
    // verus-boundary 1e0f2a41c07dbd2939528b631666f5e728e119fa253df9966d002428c73df576 Atomic MongoDB upsert uses server time and passes the returned generation and token comparison to acquired.
    pub async fn acquire(
        self,
        db: &Database,
        collection: &str,
        key: &str,
    ) -> StoreResult<Option<Lease>> {
        let Self::PauseWritesOnLostOwnership { lease_ms } = self;
        let lease_ms = i64::from(lease_ms.get());
        let rows: Collection<Document> = db.collection_with_options(
            collection,
            CollectionOptions::builder()
                .write_concern(
                    WriteConcern::builder()
                        .w(Acknowledgment::Majority)
                        .journal(true)
                        .build(),
                )
                .build(),
        );
        let owner = ObjectId::new();
        let available = doc! {"$and":[
            {"$eq":[{"$type":"$result"}, "missing"]},
            {"$lte":[{"$ifNull":["$expires", DateTime::MIN]}, "$$NOW"]},
            {"$lt":[{"$ifNull":["$generation", 0_i64]}, i64::MAX]}
        ]};
        let next = doc! {
            "owner": owner, "expires": {"$add":["$$NOW", lease_ms]},
            "generation": {"$add":[{"$ifNull":["$generation", 0_i64]}, 1_i64]}
        };
        let claim = doc! {"$replaceWith":{"$cond":[available, {"$mergeObjects":["$$ROOT", next]}, "$$ROOT"]}};
        let row = rows
            .find_one_and_update(doc! {"_id": key}, vec![claim])
            .upsert(true)
            .return_document(ReturnDocument::After)
            .await?
            .ok_or("missing claim result")?;
        let ours = row.get_object_id("owner").ok() == Some(owner);
        Ok(
            acquired(ours, row.get_i64("generation").ok()).map(|generation| Lease {
                rows,
                key: key.to_owned(),
                owner,
                generation,
                lease_ms,
            }),
        )
    }
}

impl Lease {
    /// A zero match is loss of ownership. An I/O error leaves the write unknown.
    // verus-boundary eda873a0e8c1e800f804052cd8fd57ad14aa9b2ce64ccfac1552b77bf0af4f51 Submit the MongoDB token, generation and deadline predicate with the mutation and decode matched_one.
    async fn update(&self, fields: Document) -> StoreResult<bool> {
        let filter = doc! {
            "_id": &self.key, "owner": self.owner, "generation": self.generation,
            "result": {"$exists":false}, "$expr":{"$gt":["$expires","$$NOW"]}
        };
        let result = self
            .rows
            .update_one(filter, vec![doc! {"$set":fields}])
            .await?;
        Ok(matched_one(result.matched_count))
    }

    // verus-boundary 72ca67870739bc4e89713ec406b18f71ed554a3e48c6a33fd141a66c94aa92f8 Forward MongoDB server-time renewal to the fenced update.
    pub async fn renew(&self) -> StoreResult<bool> {
        self.update(doc! {"expires":{"$add":["$$NOW",self.lease_ms]}})
            .await
    }

    // verus-boundary ed93597127900a6cd5f9737288657ad5a132b3b0c07db14affaef3cb037aa104 Forward owner removal and server-time expiry to the fenced update.
    pub async fn release(&self) -> StoreResult<bool> {
        self.update(doc! {"expires":"$$NOW", "owner":"$$REMOVE"})
            .await
    }

    /// Even the first publication must match the current, unexpired holder.
    // verus-boundary 287c5b2b800806101d4a8b072a8855310defc77898c6a5ec03de318b52e90f42 Bind a literal BSON publication and owner removal to the same fenced update.
    pub async fn publish(&self, result: Document) -> StoreResult<bool> {
        self.update(doc! {"result":{"$literal":result}, "owner":"$$REMOVE"})
            .await
    }
}
