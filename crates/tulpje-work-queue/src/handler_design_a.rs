use crate::job;

#[async_trait::async_trait]
trait JobRunner<T> {
    async fn run(&self, data: T) -> Result<String, tulpje_framework::Error>;
}

#[derive(serde::Deserialize)]
struct JobA;

struct JobARunner;
impl JobARunner {
    async fn run(&self, data: JobA) -> Result<String, tulpje_framework::Error> {
        Ok(String::from("success"))
    }
}

#[derive(serde::Deserialize)]
struct JobB;
struct JobBRunner;

#[derive(serde::Deserialize)]
#[serde(tag = "type")]
enum Job {
    A(JobA),
    B(JobB),
}

impl JobBRunner {
    async fn run(&self, data: JobB) -> Result<String, tulpje_framework::Error> {
        Ok(String::from("success"))
    }
}

async fn run_job(db: sqlx::PgPool) -> Result<String, tulpje_framework::Error> {
    let job_a_runner = JobARunner;
    let job_b_runner = JobBRunner;

    let Some(job) = job::fetch_and_lock(&db, "foo").await? else {
        return Err("no job".into());
    };

    match job.data {
        Job::A(job) => job_a_runner.run(job).await,
        Job::B(job) => job_b_runner.run(job).await,
        _ => Err("unknown job type".into()),
    }
}
