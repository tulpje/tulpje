SELECT
  uuid,
  job_uuid,
  success,
  created_at AS "created_at: jiff_sqlx::DateTime",
  duration,
  additional_info
FROM
  job_results
WHERE
  job_uuid = $1
