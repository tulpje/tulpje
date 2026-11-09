UPDATE jobs
SET
  -- NOTE: need to cast to avoid error about inconsistent type
	status = CAST($2 AS job_status),
  finished_at = CASE
    WHEN $2 IN ('processed', 'dead') THEN NOW()
    ELSE NULL
  END
WHERE
	uuid = $1;
