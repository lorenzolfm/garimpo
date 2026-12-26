const WAIT_MAX: std::time::Duration = std::time::Duration::from_secs(30);

const CONNECTIONS_MAX: std::num::NonZeroU16 = std::num::NonZeroU16::new(9).unwrap();

const CLOCK_SLACK: std::time::Duration = std::time::Duration::from_millis(20);

const SHIM: &str = "
    CREATE SCHEMA shim;
    CREATE SEQUENCE shim.attempts;
    CREATE TABLE shim.wakes (
      transaction xid8 NOT NULL,
      job_id bigint NOT NULL,
      at timestamptz NOT NULL
    );
    CREATE FUNCTION shim.pg_notify(channel text, payload text) RETURNS void LANGUAGE plpgsql AS $$
    BEGIN
      IF starts_with(payload, 'job-logs ') AND pg_trigger_depth() = 0 THEN
        PERFORM nextval('shim.attempts');
        INSERT INTO shim.wakes VALUES (
          pg_current_xact_id(), split_part(payload, ' ', 2)::bigint, clock_timestamp()
        );
        {action}
      END IF;
      PERFORM pg_catalog.pg_notify(channel, payload);
    END $$;
    DO $$ BEGIN
      EXECUTE format(
        'ALTER DATABASE %I SET search_path = shim, public, pg_catalog', current_database()
      );
    END $$;";

const JOBS: u32 = 24;

const NOTIFY: &str = "";
const LOSE: &str = "RETURN;";
const FAIL: &str = "RAISE EXCEPTION 'no notification';";
const HANG: &str = "PERFORM pg_sleep(4);";

const UNTIL_OPENED: &str = "WHILE NOT pg_try_advisory_xact_lock_shared(779) LOOP
    PERFORM pg_sleep(0.01);
END LOOP;";

const COMMITTING: &str = "SELECT count(*) FROM pg_locks JOIN pg_database ON oid = database
    WHERE datname = current_database() AND locktype = 'advisory' AND objid = 778 AND granted";

struct Wake {
    transaction: String,
    job_id: i64,
    at: std::time::Duration,
}

async fn start(action: &str, jobs_max: u32) -> Result<super::Server, Box<dyn std::error::Error>> {
    let base = crate::testing::Base {
        sql: &SHIM.replace("{action}", action),
        connections_max: CONNECTIONS_MAX,
        idle_max: WAIT_MAX,
    };
    super::Server::on(crate::testing::Served::start_on(base).await?, jobs_max).await
}

fn took(wakes: &[Wake]) -> std::time::Duration {
    wakes[wakes.len() - 1].at.checked_sub(wakes[0].at).unwrap() + CLOCK_SLACK
}

type Followed = tonic::Streaming<crate::proto::StreamJobLogsResponse>;

async fn next(stream: &mut Followed) -> Result<Option<String>, Box<dyn std::error::Error>> {
    let Some(message) = tokio::time::timeout(WAIT_MAX, stream.message()).await?? else {
        return Ok(None);
    };
    Ok(Some(String::from_utf8(message.chunk.ok_or("no chunk")?.data)?))
}

impl super::Server {
    async fn follow(&mut self, lease: &super::Lease) -> Result<Followed, tonic::Status> {
        let request = crate::proto::StreamJobLogsRequest {
            job_id: lease.job_id,
            after_seq: None,
            follow: true,
        };
        self.control
            .stream_job_logs(super::bearer_request(request, &self.admin_bearer))
            .await
            .map(tonic::Response::into_inner)
    }

    async fn wakes(&self) -> Result<Vec<Wake>, tokio_postgres::Error> {
        let rows = self
            .look
            .query(
                "SELECT transaction::text, job_id, extract(epoch FROM at)::double precision
                   FROM shim.wakes ORDER BY at",
                &[],
            )
            .await?;
        let wake = |row: tokio_postgres::Row| Wake {
            transaction: row.get(0),
            job_id: row.get(1),
            at: std::time::Duration::from_secs_f64(row.get(2)),
        };
        Ok(rows.into_iter().map(wake).collect())
    }

    async fn wakes_of(&self, lease: &super::Lease) -> Result<usize, tokio_postgres::Error> {
        let wakes = self.wakes().await?;
        Ok(wakes.iter().filter(|wake| wake.job_id == lease.job_id).count())
    }

    async fn until_woken(&self, lease: &super::Lease) -> Result<(), Box<dyn std::error::Error>> {
        tokio::time::timeout(WAIT_MAX, async {
            while self.wakes_of(lease).await? == 0 {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            Ok(())
        })
        .await?
    }

    async fn until_attempted(&self, attempts: i64) -> Result<(), Box<dyn std::error::Error>> {
        let query = "SELECT CASE WHEN is_called THEN last_value ELSE 0 END FROM shim.attempts";
        tokio::time::timeout(WAIT_MAX, async {
            while self.look.query_one(query, &[]).await?.get::<_, i64>(0) < attempts {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            Ok(())
        })
        .await?
    }

    async fn hold_commits(&self, by: &str) -> Result<(), tokio_postgres::Error> {
        let sql = format!(
            "CREATE TABLE shim.commits (at_once bigint NOT NULL);
             CREATE FUNCTION shim.hold_commit() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN
               PERFORM pg_advisory_xact_lock_shared(778);
               INSERT INTO shim.commits {COMMITTING};
               {by}
               RETURN NULL;
             END $$;
             CREATE CONSTRAINT TRIGGER hold_commit AFTER INSERT ON job_log_chunks
               DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION shim.hold_commit();"
        );
        self.look.batch_execute(&sql).await
    }

    async fn until_committing(&self, uploads: usize) -> Result<(), Box<dyn std::error::Error>> {
        tokio::time::timeout(WAIT_MAX, async {
            while self.count(COMMITTING).await? < uploads {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            Ok(())
        })
        .await?
    }

    async fn commits_at_once_most(&self) -> Result<usize, Box<dyn std::error::Error>> {
        self.count("SELECT max(at_once) FROM shim.commits").await
    }

    async fn count(&self, query: &str) -> Result<usize, Box<dyn std::error::Error>> {
        Ok(usize::try_from(self.look.query_one(query, &[]).await?.get::<_, i64>(0))?)
    }
}

#[tokio::test]
async fn a_stream_gets_the_first_chunk_after_a_quiet_time_at_once_and_the_next_within_a_second()
-> Result<(), Box<dyn std::error::Error>> {
    let mut server = start(NOTIFY, 1).await?;
    let lease = server.lease().await?;
    let mut stream = server.follow(&lease).await?;

    server.store(lease.chunk("a", 0, 0)).await?;
    let stored = tokio::time::Instant::now();
    assert_eq!(next(&mut stream).await?.as_deref(), Some("a"));
    let waited = stored.elapsed();
    assert!(waited < features::job_logs::REST, "{waited:?}");

    server.store(lease.chunk("b", 1, 0)).await?;
    let stored = tokio::time::Instant::now();
    assert_eq!(next(&mut stream).await?.as_deref(), Some("b"));
    let waited = stored.elapsed();
    assert!(waited < features::job_logs::REST * 2, "{waited:?}");
    let wakes = server.wakes().await?;
    assert_eq!(wakes.len(), 2);
    assert!(took(&wakes) >= features::job_logs::REST);

    tokio::time::sleep(features::job_logs::REST).await;
    server.store(lease.chunk("c", 2, 0)).await?;
    let stored = tokio::time::Instant::now();
    assert_eq!(next(&mut stream).await?.as_deref(), Some("c"));
    let waited = stored.elapsed();
    assert!(waited < features::job_logs::REST, "{waited:?}");
    Ok(())
}

#[tokio::test]
async fn many_uploads_of_a_job_wake_its_watchers_once_a_second_and_they_get_every_chunk_in_order()
-> Result<(), Box<dyn std::error::Error>> {
    let mut server = start(NOTIFY, 1).await?;
    let lease = server.lease().await?;
    let mut stream = server.follow(&lease).await?;
    let written: Vec<String> = (10..40).map(|line| line.to_string()).collect();
    let started = tokio::time::Instant::now();
    for (line, offset) in written.iter().zip((0..).step_by(2)) {
        server.store(lease.chunk(line, offset, 0)).await?;
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let uploaded = started.elapsed();

    let mut followed = Vec::new();
    while followed.len() < written.len() {
        followed.push(next(&mut stream).await?.ok_or("the stream ended")?);
    }
    assert_eq!(followed, written);
    tokio::time::sleep(features::job_logs::REST).await;
    let wakes = server.wakes().await?;
    let most = 2 + usize::try_from(uploaded.as_secs())?;
    assert!((1..=most).contains(&wakes.len()), "{} wake-ups in {uploaded:?}", wakes.len());

    server.complete(&lease).await?;
    assert_eq!(next(&mut stream).await?, None);
    Ok(())
}

async fn upload_at_once(
    server: &mut super::Server,
) -> Result<Vec<super::Lease>, Box<dyn std::error::Error>> {
    let mut leases = Vec::new();
    for _ in 0..JOBS {
        leases.push(server.lease().await?);
    }
    let mut uploads = tokio::task::JoinSet::new();
    for lease in &leases {
        let requests = [0, 4, 8, 12, 16]
            .map(|offset| server.authorized(tokio_stream::iter(lease.chunk("line", offset, 0))));
        let mut worker = server.worker.clone();
        uploads.spawn(async move {
            let mut tick = tokio::time::interval(garimpo_worker::upload::FLUSH_EVERY);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            for request in requests {
                tick.tick().await;
                worker.stream_logs(request).await?;
            }
            Ok::<_, tonic::Status>(())
        });
    }
    while let Some(uploaded) = uploads.join_next().await {
        uploaded??;
    }
    Ok(leases)
}

#[tokio::test]
async fn many_jobs_that_upload_at_once_share_their_wake_ups()
-> Result<(), Box<dyn std::error::Error>> {
    let mut server = start(NOTIFY, JOBS).await?;
    for lease in &upload_at_once(&mut server).await? {
        server.until_woken(lease).await?;
    }

    let wakes = server.wakes().await?;
    let transactions: std::collections::BTreeSet<_> =
        wakes.iter().map(|wake| wake.transaction.as_str()).collect();
    let took = took(&wakes);
    let most = 1 + took.as_millis() / features::job_logs::PAUSE.as_millis();
    assert!(u128::try_from(transactions.len())? <= most, "{} in {took:?}", transactions.len());
    assert!(transactions.len() < wakes.len(), "{} of {}", transactions.len(), wakes.len());
    Ok(())
}

#[tokio::test]
async fn two_uploads_at_most_are_saved_at_the_same_time() -> Result<(), Box<dyn std::error::Error>>
{
    let mut server = start(NOTIFY, JOBS).await?;
    server.hold_commits("PERFORM pg_sleep(0.01);").await?;
    upload_at_once(&mut server).await?;
    assert_eq!(server.commits_at_once_most().await?, features::job_logs::APPENDS_MAX);
    Ok(())
}

#[tokio::test]
async fn an_upload_that_is_cut_off_in_its_commit_keeps_its_turn_and_wakes_the_watchers()
-> Result<(), Box<dyn std::error::Error>> {
    let mut server = start(NOTIFY, 3).await?;
    let (first, second) = (server.lease().await?, server.lease().await?);
    let last = server.lease().await?;
    let mut streams = [server.follow(&first).await?, server.follow(&second).await?];
    server.hold_commits(UNTIL_OPENED).await?;
    server.look.batch_execute("SELECT pg_advisory_lock(779)").await?;

    let mut uploads = tokio::task::JoinSet::new();
    for lease in [&first, &second] {
        let request = server.authorized(tokio_stream::iter(lease.chunk("a", 0, 0)));
        let mut worker = server.worker.clone();
        uploads.spawn(async move { worker.stream_logs(request).await });
    }
    server.until_committing(features::job_logs::APPENDS_MAX).await?;
    uploads.shutdown().await;

    let opened = async {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        let committing = server.count(COMMITTING).await?;
        server.look.batch_execute("SELECT pg_advisory_unlock(779)").await?;
        Ok::<_, Box<dyn std::error::Error>>(committing)
    };
    let (stored, committing) = tokio::join!(server.store(last.chunk("b", 0, 0)), opened);
    stored?;
    assert_eq!(committing?, features::job_logs::APPENDS_MAX);
    for stream in &mut streams {
        assert_eq!(next(stream).await?.as_deref(), Some("a"));
    }
    Ok(())
}

#[tokio::test]
async fn a_wake_up_that_is_lost_or_fails_leaves_the_upload_and_the_ended_jobs_stream_whole()
-> Result<(), Box<dyn std::error::Error>> {
    for (action, attempts) in [(LOSE, 1), (FAIL, 2)] {
        let mut server = start(action, 1).await?;
        let lease = server.lease().await?;
        let mut stream = server.follow(&lease).await?;
        server.store(lease.chunk("a", 0, 0)).await?;
        server.store(lease.chunk("b", 1, 0)).await?;
        server.until_attempted(attempts).await?;
        let quiet = std::time::Duration::from_millis(100);
        assert!(tokio::time::timeout(quiet, stream.message()).await.is_err(), "{action}");

        server.complete(&lease).await?;
        assert_eq!(next(&mut stream).await?.as_deref(), Some("a"), "{action}");
        assert_eq!(next(&mut stream).await?.as_deref(), Some("b"), "{action}");
        assert_eq!(next(&mut stream).await?, None, "{action}");
    }
    Ok(())
}

#[tokio::test]
async fn an_upload_that_repeats_stored_chunks_or_is_refused_wakes_nobody()
-> Result<(), Box<dyn std::error::Error>> {
    let mut server = start(NOTIFY, 2).await?;
    let (lease, other) = (server.lease().await?, server.lease().await?);
    server.store(lease.chunk("stored", 0, 0)).await?;
    server.until_woken(&lease).await?;
    tokio::time::sleep(features::job_logs::REST + features::job_logs::PAUSE).await;

    server.store(lease.chunk("stored", 0, 0)).await?;
    for refused in [lease.chunk("gap", 7, 0), lease.chunk("differs", 0, 0)] {
        server.store(refused).await.unwrap_err();
    }
    server.complete(&lease).await?;
    let stale = server.store(lease.chunk("stale", 6, 0)).await.unwrap_err();
    assert_eq!(stale.code(), tonic::Code::FailedPrecondition);

    server.store(other.chunk("new", 0, 0)).await?;
    server.until_woken(&other).await?;
    assert_eq!(server.wakes_of(&lease).await?, 1);
    Ok(())
}

#[tokio::test]
async fn an_upload_whose_commit_may_have_been_made_wakes_the_watchers()
-> Result<(), Box<dyn std::error::Error>> {
    let mut server = start(NOTIFY, 1).await?;
    let lease = server.lease().await?;
    server
        .look
        .batch_execute(
            "CREATE FUNCTION cancel_commit() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN
               RAISE EXCEPTION 'canceling statement' USING ERRCODE = 'query_canceled';
             END $$;
             CREATE CONSTRAINT TRIGGER cancel_commit AFTER INSERT ON job_log_chunks
               DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION cancel_commit();",
        )
        .await?;
    server.store(lease.chunk("a", 0, 0)).await.unwrap_err();
    server.until_woken(&lease).await
}

#[tokio::test]
async fn the_stop_does_not_wait_for_a_wake_up_that_hangs() -> Result<(), Box<dyn std::error::Error>>
{
    let mut server = start(HANG, 1).await?;
    let lease = server.lease().await?;
    server.store(lease.chunk("a", 0, 0)).await?;
    server.until_attempted(1).await?;

    let crate::testing::Served { test_database: _test_database, drain, tasks, .. } = server.served;
    drop(drain);
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
    tasks.stop().wait(deadline).await.unwrap();
    Ok(())
}
