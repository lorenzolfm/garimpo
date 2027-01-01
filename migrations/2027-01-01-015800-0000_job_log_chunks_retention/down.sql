DROP FUNCTION prune_expired_log_chunks(positive_integer);

DROP TRIGGER job_log_chunks_expired_tail ON job_log_chunks;

CREATE OR REPLACE TRIGGER job_log_chunks_append_only BEFORE UPDATE OR DELETE ON job_log_chunks
  FOR EACH ROW EXECUTE FUNCTION job_log_chunks_append_only();

DROP FUNCTION job_log_chunks_expired_tail();
DROP FUNCTION job_log_cutoff();
DROP INDEX job_log_chunks_by_created_at;
