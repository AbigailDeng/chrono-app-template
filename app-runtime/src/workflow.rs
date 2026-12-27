//! Ordered, externally visible effects. Keep a durable reference to immutable inputs
//! (including the plan version). Never reuse a scope or key for another operation.
//! A queue may wake a worker. Only MongoDB decides which step it may attempt.
pub use crate::workflow_policy::Phase;
use crate::workflow_policy::{admit, replay_window, resolve, Admission, Proof, Resolution};
use mongodb::{
    bson::{doc, DateTime, Document},
    options::{
        Acknowledgment, CollectionOptions, ReadConcern, ReadPreference, ReturnDocument,
        SelectionCriteria, WriteConcern,
    },
    Collection, Cursor, Database, IndexModel,
};
use serde::Deserialize;
use std::{
    num::{NonZeroU16, NonZeroU32},
    time::Duration,
};
use tokio::time::timeout;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// ```compile_fail,E0061
/// use app_runtime::workflow::RecoverableWorkflow;
/// async fn rejected(db: &mongodb::Database) {
///     let _ = RecoverableWorkflow::new(db, "scope").await;
/// }
/// ```
///
/// ```compile_fail,E0308
/// use app_runtime::workflow::RecoverableWorkflow;
/// async fn rejected(db: &mongodb::Database) {
///     let _ = RecoverableWorkflow::new(db, "scope", true).await;
/// }
/// ```
pub enum WorkflowTradeoff {
    /// Includes the cost of probing and the possibility of remaining unresolved.
    PauseUntilReconciled {
        timeout_ms: NonZeroU32,
        max_retries: u16,
    },
}

#[derive(Deserialize, PartialEq, Eq)]
pub struct Operation {
    pub scope: String,
    pub key: String,
}

#[derive(Deserialize)]
pub struct Receipt {
    pub reference: String,
    pub attempt: u32,
}

#[derive(Deserialize)]
pub struct Progress {
    #[serde(rename = "_id")]
    pub operation: Operation,
    pub input_ref: String,
    pub steps: u16,
    pub phase: Phase,
    pub timeout_ms: u32,
    pub max_retries: u16,
    /// Every integer from 1 to this high-water mark identifies a reserved send.
    /// Each receipt closes the contiguous interval for one step.
    pub attempt: u32,
    pub receipts: Vec<Receipt>,
    pub due: DateTime,
    pub revision: i64,
}

pub enum Effect {
    /// An immutable receipt reference for this exact step, at most 128 bytes.
    Applied(String),
    /// Requires definitive evidence that no old request can still take effect.
    StoppedWithoutEffect {
        retry_at: DateTime,
    },
    Unknown,
}

pub enum Evidence {
    /// A missing or eventually consistent record alone is Unknown.
    Observed(Effect),
    /// The provider atomically deduplicates the original (scope, key, step).
    /// The deadline must already subtract clock skew and transport margins.
    IdempotentUntil {
        operation: Operation,
        step: usize,
        input_ref: String,
        expires_at: DateTime,
    },
}

pub struct RecoverableWorkflow {
    records: Collection<Progress>,
    quotas: Collection<Document>,
    scope: String,
    timeout_ms: u32,
    max_retries: u16,
}

impl RecoverableWorkflow {
    /// Use a stable application, tenant and provider quota scope.
    // verus-boundary 3a5e3eb49dd6821d7bca9db1fc90a98047423ce90603251c1fd2119da23af553 Configures primary majority reads and journaled writes, installs the due-work index only when a host explicitly opens a scope.
    pub async fn new(db: &Database, scope: &str, tradeoff: WorkflowTradeoff) -> Result<Self> {
        let WorkflowTradeoff::PauseUntilReconciled {
            timeout_ms,
            max_retries,
        } = tradeoff;
        if scope.trim().is_empty() || scope.len() > 256 {
            return Err("invalid workflow scope".into());
        }
        let options = CollectionOptions::builder()
            .write_concern(
                WriteConcern::builder()
                    .w(Acknowledgment::Majority)
                    .journal(true)
                    .build(),
            )
            .read_concern(ReadConcern::majority())
            .selection_criteria(SelectionCriteria::ReadPreference(ReadPreference::Primary))
            .build();
        let records = db.collection_with_options("workflow_v1", options.clone());
        records
            .create_index(
                IndexModel::builder()
                    .keys(doc! {"_id.scope":1,"phase":1,"due":1})
                    .build(),
            )
            .await?;
        Ok(Self {
            records,
            quotas: db.collection_with_options("workflow_quota_v1", options),
            scope: scope.into(),
            timeout_ms: timeout_ms.get(),
            max_retries,
        })
    }

    // verus-boundary b0159fac31734d971cf761d550b59ce86c7d34dbac1ff44e062bf1541fdb9d14 Encodes the immutable scope and operation key into the BSON primary key.
    fn identity(&self, key: &str) -> Document {
        doc! {"_id":{"scope":&self.scope, "key":key}}
    }

    /// Insert once. Repeat registration never overwrites a plan, policy or receipt.
    // verus-boundary f254dd6837b48114350cab262d96b6832517fc3471a8f949509d0c4edc5c1e08 Validates opaque references at the BSON boundary and returns the insert-only document or a conflicting binding error.
    pub async fn register(
        &self,
        key: &str,
        input_ref: &str,
        steps: NonZeroU16,
    ) -> Result<Progress> {
        if key.trim().is_empty()
            || key.len() > 256
            || input_ref.trim().is_empty()
            || input_ref.len() > 256
        {
            return Err("invalid workflow key or immutable input reference".into());
        }
        let insert = doc! { "$setOnInsert": {
            "input_ref": input_ref, "steps": i32::from(steps.get()), "phase": "Ready",
            "timeout_ms": i64::from(self.timeout_ms), "max_retries": i32::from(self.max_retries),
            "attempt": 0, "receipts": [], "due": DateTime::from_millis(0), "revision": 0_i64
        }};
        let record = self
            .records
            .find_one_and_update(self.identity(key), insert)
            .upsert(true)
            .return_document(ReturnDocument::After)
            .await?
            .ok_or("workflow registration not acknowledged")?;
        if record.input_ref != input_ref
            || record.steps != steps.get()
            || record.timeout_ms != self.timeout_ms
            || record.max_retries != self.max_retries
        {
            return Err("workflow key already bound to a different input, plan or budget".into());
        }
        Ok(record)
    }

    // verus-boundary 990afa7dd442f22f60353ce10372fbea70b60fe6af38102c27f6fd4aeb95557b Retrieves the authoritative record by primary key and rejects missing keys.
    pub async fn progress(&self, key: &str) -> Result<Progress> {
        self.records
            .find_one(self.identity(key))
            .await?
            .ok_or_else(|| "unregistered workflow key".into())
    }

    /// Allow the host to schedule independent due operations concurrently with bounded capacity.
    /// The scan is advisory. The write predicate below rechecks eligibility on the primary.
    // verus-boundary f77e24ffd0e981501a6acbddea4cd3cb20e17cd2bbad4fb06b8409701bc37c5a Streams nonterminal rows due by MongoDB server time, ordered by earliest deadline.
    pub async fn due(&self) -> Result<Cursor<Progress>> {
        let filter = doc! {
            "_id.scope": &self.scope, "phase": {"$in": ["Ready", "Unknown"]},
            "$expr": {"$lte": ["$due", "$$NOW"]}
        };
        Ok(self.records.find(filter).sort(doc! {"due":1}).await?)
    }

    /// A provider retry deadline applies to future admissions in this scope.
    // verus-boundary a084ef29c4a8a9740ab0484a0cdd52f4463bcd3a1782b5d38fc43372024a8ea5 Uses the server atomic maximum to persist a shared quota deadline without shortening it.
    pub async fn defer_scope(&self, until: DateTime) -> Result<()> {
        self.quotas
            .update_one(doc! {"_id":&self.scope}, doc! {"$max":{"until":until}})
            .upsert(true)
            .await?;
        Ok(())
    }

    // verus-boundary 18c3d293b6d6e403fa99f173e47ba2e5e5b55ac1e7f76485ad280a592d348b4e Checks the registered scope deadline against the MongoDB server clock.
    async fn deferred(&self) -> Result<bool> {
        Ok(self
            .quotas
            .find_one(doc! {"_id":&self.scope,"$expr":{"$gt":["$until","$$NOW"]}})
            .await?
            .is_some())
    }

    // Reserve the next action before any external call. A probe only increments the
    // revision. A protected replay needs another reservation under the same step.
    // verus-boundary 07e22e6451421cb354c05a9cbba6cfa0e51994adcf02e54efccaaab5903c9c59 Reserves a revision with a primary-side deadline and version predicate before any callback, incrementing only reserved sends.
    async fn reserve(
        &self,
        p: &Progress,
        replay_until: Option<DateTime>,
    ) -> Result<Option<Progress>> {
        let mut filter = self.identity(&p.operation.key);
        filter.insert("revision", p.revision);
        match replay_until {
            Some(deadline) => filter.extend(doc! {
                "phase": "Unknown", "$expr": {"$lt": [{"$add": ["$$NOW","$timeout_ms"]}, deadline]}
            }),
            None => filter.extend(doc! {
                "phase": {"$in": ["Ready", "Unknown"]}, "$expr": {"$lte": ["$due", "$$NOW"]}
            }),
        }
        let mut fields = doc! {
            "phase": "Unknown", "revision": {"$add": ["$revision", 1]},
            "due": {"$add": ["$$NOW", "$timeout_ms"]}
        };
        if p.phase == Phase::Ready || replay_until.is_some() {
            fields.insert("attempt", doc! {"$add":["$attempt",1]});
        }
        Ok(self
            .records
            .find_one_and_update(filter, vec![doc! {"$set":fields}])
            .return_document(ReturnDocument::After)
            .await?)
    }

    /// Issue at most one send. The provider key must include the zero-based step
    /// (receipts.len()), never the attempt. The probe is read-only. Cancellation,
    /// timeouts and a dropped reply leave an unknown result for reconciliation.
    // verus-boundary a1c1167a96ecc4a4014060735c035325efa8e4a557b08f2170d4fcd8db9b0766 Runs timed provider callbacks only after a MongoDB reservation, using admit, resolve and replay_window for dispatch decisions.
    pub async fn drive(
        &self,
        key: &str,
        send: impl AsyncFnOnce(&Progress) -> Effect,
        probe: impl AsyncFnOnce(&Progress) -> Evidence,
    ) -> Result<Progress> {
        let prior = self.progress(key).await?;
        let action = admit(&prior.phase, self.deferred().await?);
        if action == Admission::Pause {
            return Ok(prior);
        }
        let Some(mut p) = self.reserve(&prior, None).await? else {
            return self.progress(key).await;
        };
        let wait = Duration::from_millis(p.timeout_ms.into());
        if action == Admission::Probe {
            match timeout(wait, probe(&p)).await {
                Err(_) => return Ok(p),
                Ok(Evidence::Observed(effect)) => return self.record(p, effect).await,
                Ok(Evidence::IdempotentUntil {
                    operation,
                    step,
                    input_ref,
                    expires_at,
                }) => {
                    let valid = operation == p.operation
                        && step == p.receipts.len()
                        && input_ref == p.input_ref;
                    let deadline = expires_at.timestamp_millis();
                    if resolve(
                        Proof::Protected,
                        p.receipts.len(),
                        p.steps,
                        p.attempt,
                        p.max_retries,
                    ) != Resolution::Replay
                        || !replay_window(
                            valid,
                            DateTime::now().timestamp_millis(),
                            deadline,
                            p.timeout_ms,
                        )
                        || self.deferred().await?
                    {
                        return Ok(p);
                    }
                    let Some(replay) = self.reserve(&p, Some(expires_at)).await? else {
                        return self.progress(key).await;
                    };
                    p = replay;
                    if !replay_window(
                        valid,
                        DateTime::now().timestamp_millis(),
                        deadline,
                        p.timeout_ms,
                    ) {
                        return Ok(p);
                    }
                }
            }
        }
        let effect = timeout(wait, send(&p)).await.unwrap_or(Effect::Unknown);
        self.record(p, effect).await
    }

    // verus-boundary 1500e219fba00e09bdd3afd3006a1e88302329b7e3b69d5519830c74262e06fd Converts the external effect into proof input and writes the transition selected by resolve only for the reserved revision.
    async fn record(&self, p: Progress, effect: Effect) -> Result<Progress> {
        let (fact, due, receipt) = match effect {
            Effect::Applied(reference)
                if !reference.trim().is_empty() && reference.len() <= 128 =>
            {
                (Proof::Receipt, DateTime::from_millis(0), reference)
            }
            Effect::StoppedWithoutEffect { retry_at } => (Proof::Stopped, retry_at, String::new()),
            Effect::Unknown | Effect::Applied(_) => (Proof::Unknown, p.due, String::new()),
        };
        let resolution = resolve(fact, p.receipts.len(), p.steps, p.attempt, p.max_retries);
        let phase = match resolution {
            Resolution::Pause | Resolution::Replay => return Ok(p),
            Resolution::Retry | Resolution::Advance => "Ready",
            Resolution::Finish => "Completed",
            Resolution::Exhausted => "Exhausted",
        };
        let mut update = doc! {"$set":{"phase":phase,"due":due},"$inc":{"revision":1}};
        if matches!(resolution, Resolution::Advance | Resolution::Finish) {
            update.insert(
                "$push",
                doc! {"receipts":{"reference":receipt,"attempt":i64::from(p.attempt)}},
            );
        }
        let key = &p.operation.key;
        let mut filter = self.identity(key);
        filter.extend(doc! {"revision":p.revision,"phase":"Unknown"});
        match self
            .records
            .find_one_and_update(filter, update)
            .return_document(ReturnDocument::After)
            .await?
        {
            Some(next) => Ok(next),
            None => self.progress(key).await,
        }
    }
}
