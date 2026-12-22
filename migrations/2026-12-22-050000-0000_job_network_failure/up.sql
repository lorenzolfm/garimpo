ALTER TABLE jobs
  ADD COLUMN network_failure tautology,
  ADD CONSTRAINT jobs_network_failure CHECK (
    network_failure IS NULL OR (
      state = 'worker_lost'
      AND lost_lease_terminal IS NULL
      AND summary_markdown IS NOT NULL
    )
  );
